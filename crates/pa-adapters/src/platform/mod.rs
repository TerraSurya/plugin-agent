use std::path::{Path, PathBuf};

use pa_core::{ComponentKind, ConfigFormat, PlatformTarget, validate_relative_path};
use serde::Serialize;

use crate::source::{AdapterError, AdapterResult};

pub mod config_patch;
pub mod emit;
pub mod gateway;
pub mod targets;

pub use config_patch::{
    collect_component_config_patch, combine_hook_patches, expected_mcp_config_key_path,
};
pub use emit::collect_component_emitted_files;
pub use gateway::{
    GatewaySavingsPreview, MCP_GATEWAY_FIXED_OVERHEAD_TOKENS, MCP_GATEWAY_SERVER_ID,
    build_mcp_gateway_config_patch, estimate_gateway_savings, extract_mcp_gateway_roots,
};
pub use targets::{
    ALL_PLATFORM_SPECS, AntigravityAdapter, ClaudeCodeAdapter, CodexAdapter, CursorAdapter,
    McpEntryTemplate, OpenCodeAdapter, PACKAGE_SPECS_JSON, PlatformSpec, adapter_for,
    platform_spec,
};

const MAX_COMPONENT_SLUG_LEN: usize = 128;

/// Sanitizes a component identifier into a safe, single relative path segment.
///
/// Strips at most one leading known namespace prefix (`rule:`, `agent:`, `command:`,
/// `hook:`, `item:`), trims surrounding whitespace and leading/trailing `.` characters,
/// bounds length to 128 bytes, rejects Windows reserved device names, and allows only
/// ASCII alphanumeric characters, `-`, `_`, and `.` while rejecting any `..` sequence.
pub fn sanitize_component_slug(component_id: &str) -> Option<String> {
    const KNOWN_PREFIXES: [&str; 5] = ["rule:", "agent:", "command:", "hook:", "item:"];

    let mut slug = component_id.trim();
    for prefix in KNOWN_PREFIXES {
        if let Some(stripped) = slug.strip_prefix(prefix) {
            slug = stripped;
            break;
        }
    }
    let slug = slug.trim();
    if slug.is_empty() || slug == "." || slug == ".." || slug.contains("..") {
        return None;
    }

    let slug = slug.trim_matches('.');
    if slug.is_empty()
        || slug.len() > MAX_COMPONENT_SLUG_LEN
        || slug
            .bytes()
            .any(|b| !(b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.')))
    {
        return None;
    }

    let stem = slug.split('.').next().unwrap_or(slug);
    if is_windows_reserved_name(stem) {
        return None;
    }

    Some(slug.to_string())
}

fn is_windows_reserved_name(stem: &str) -> bool {
    let upper = stem.to_ascii_uppercase();
    matches!(
        upper.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

/// Capability support classification for a `(PlatformTarget, ComponentKind)` pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(tag = "level", rename_all = "kebab-case")]
pub enum SupportLevel {
    /// Supported natively as standalone file(s) with no feature degradation.
    Full,
    /// Supported via key-level merging into a shared configuration file.
    Partial {
        degradation: &'static str,
        warning: &'static str,
    },
    /// Not supported on this platform target.
    Incompatible { reason: &'static str },
}

impl SupportLevel {
    pub const fn is_supported(self) -> bool {
        !matches!(self, Self::Incompatible { .. })
    }

    pub const fn is_full(self) -> bool {
        matches!(self, Self::Full)
    }

    pub const fn is_partial(self) -> bool {
        matches!(self, Self::Partial { .. })
    }

    pub const fn is_incompatible(self) -> bool {
        matches!(self, Self::Incompatible { .. })
    }

    pub const fn incompatible_reason(self) -> Option<&'static str> {
        match self {
            Self::Incompatible { reason } => Some(reason),
            Self::Full | Self::Partial { .. } => None,
        }
    }

    pub const fn degradation(self) -> Option<&'static str> {
        match self {
            Self::Partial { degradation, .. } => Some(degradation),
            Self::Full | Self::Incompatible { .. } => None,
        }
    }

    pub const fn warning(self) -> Option<&'static str> {
        match self {
            Self::Partial { warning, .. } => Some(warning),
            Self::Full | Self::Incompatible { .. } => None,
        }
    }
}

/// Contract implemented by each supported AI platform target.
pub trait PlatformAdapter: Send + Sync {
    fn target(&self) -> PlatformTarget;

    /// Relative directory inside a project's primary folder where project-level
    /// skills are injected (e.g. `.agents/skills` or `.claude/skills`).
    fn project_skills_rel_dir(&self) -> &'static str;

    /// Computes the injection path for a single skill inside `primary_folder`.
    /// Sanitizes `skill_id` so untrusted IDs cannot escape `primary_folder`.
    fn skill_target_path(&self, primary_folder: &Path, skill_id: &str) -> PathBuf {
        match sanitize_component_slug(skill_id) {
            Some(slug) => primary_folder
                .join(self.project_skills_rel_dir())
                .join(slug)
                .join("SKILL.md"),
            None => primary_folder.join(self.project_skills_rel_dir()),
        }
    }

    /// Validates `skill_id` and returns a canonical, symlink-checked target path
    /// strictly inside `primary_folder`.
    fn validated_skill_target_path(
        &self,
        primary_folder: &Path,
        skill_id: &str,
    ) -> AdapterResult<PathBuf> {
        let slug = sanitize_component_slug(skill_id).ok_or_else(|| AdapterError::Unavailable {
            id: skill_id.to_string(),
            reason: format!("invalid skill slug `{skill_id}`"),
        })?;
        let rel = format!("{}/{slug}/SKILL.md", self.project_skills_rel_dir());
        validate_relative_path(primary_folder, &rel).map_err(|err| AdapterError::Unavailable {
            id: skill_id.to_string(),
            reason: err.to_string(),
        })
    }

    /// Computes the whole-file target path for a component of the given `kind` inside
    /// `target_root`.
    ///
    /// Returns `None` when `kind` is unsupported, requires key-level config merging (see
    /// [`Self::config_target_for`]), or `component_id` fails [`sanitize_component_slug`].
    fn target_path_for(
        &self,
        target_root: &Path,
        kind: ComponentKind,
        component_id: &str,
    ) -> Option<PathBuf>;

    /// Returns the support classification (`Full`, `Partial`, `Incompatible`) for `kind`.
    fn capability_level(&self, kind: ComponentKind) -> SupportLevel;

    /// Returns the project-relative shared config file path and format `(rel_path, format)`
    /// for key-merged component kinds (`McpServer`, `Hook`), or `None` for whole-file /
    /// unsupported kinds.
    fn config_target_for(
        &self,
        _target_root: &Path,
        _kind: ComponentKind,
    ) -> Option<(PathBuf, ConfigFormat)> {
        None
    }

    /// Returns a human-readable explanation when `kind` is unsupported on this platform.
    fn unsupported_reason(&self, kind: ComponentKind) -> Option<&'static str> {
        self.capability_level(kind).incompatible_reason()
    }
}

pub(crate) fn to_posix_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    use pa_core::{InjectionMode, canonical_value_hash};

    use super::*;
    use crate::source::DiscoveredComponent;

    fn unique_temp_dir(prefix: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("{prefix}_{}_{nanos}", std::process::id()));
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    fn write_file(path: &Path, content: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create parent");
        }
        fs::write(path, content).expect("write file");
    }

    #[test]
    fn resolves_platform_skill_paths_and_sanitizes_untrusted_skill_id() {
        let root = Path::new("/workspace/demo");
        assert_eq!(
            adapter_for(PlatformTarget::Antigravity).skill_target_path(root, "rust-patterns"),
            PathBuf::from("/workspace/demo/.agents/skills/rust-patterns/SKILL.md")
        );
        assert_eq!(
            adapter_for(PlatformTarget::ClaudeCode).skill_target_path(root, "rust-patterns"),
            PathBuf::from("/workspace/demo/.claude/skills/rust-patterns/SKILL.md")
        );
        assert_eq!(
            adapter_for(PlatformTarget::Codex).skill_target_path(root, "rust-patterns"),
            PathBuf::from("/workspace/demo/.agents/skills/rust-patterns/SKILL.md")
        );
        assert_eq!(
            adapter_for(PlatformTarget::OpenCode).skill_target_path(root, "rust-patterns"),
            PathBuf::from("/workspace/demo/.opencode/skills/rust-patterns/SKILL.md")
        );
        assert_eq!(
            adapter_for(PlatformTarget::Cursor).skill_target_path(root, "rust-patterns"),
            PathBuf::from("/workspace/demo/.cursor/skills/rust-patterns/SKILL.md")
        );
        // Traversal ID cannot escape skills dir.
        assert_eq!(
            adapter_for(PlatformTarget::Antigravity).skill_target_path(root, "../../evil"),
            PathBuf::from("/workspace/demo/.agents/skills")
        );
        assert!(
            adapter_for(PlatformTarget::Antigravity)
                .validated_skill_target_path(root, "../../evil")
                .is_err()
        );
    }

    #[test]
    fn maps_all_platforms_and_component_kinds_matrix() {
        let root = Path::new("/workspace/demo");

        let cases = [
            (
                PlatformTarget::Antigravity,
                ComponentKind::Skill,
                "rust-patterns",
                Some("/workspace/demo/.agents/skills/rust-patterns/SKILL.md"),
                None,
                None,
            ),
            (
                PlatformTarget::Antigravity,
                ComponentKind::Rule,
                "rule:security",
                Some("/workspace/demo/.agents/rules/security.md"),
                None,
                None,
            ),
            (
                PlatformTarget::Antigravity,
                ComponentKind::Agent,
                "agent:reviewer",
                Some("/workspace/demo/.agents/agents/reviewer.md"),
                None,
                None,
            ),
            (
                PlatformTarget::Antigravity,
                ComponentKind::Command,
                "command:audit",
                None,
                None,
                Some("Commands are not supported as standalone files on Antigravity."),
            ),
            (
                PlatformTarget::Antigravity,
                ComponentKind::Hook,
                "hook:pre-commit",
                None,
                None,
                Some("Hooks are not supported on Antigravity."),
            ),
            (
                PlatformTarget::Antigravity,
                ComponentKind::McpServer,
                "item:github",
                None,
                Some((PathBuf::from(".agents/mcp_config.json"), ConfigFormat::Json)),
                None,
            ),
            (
                PlatformTarget::ClaudeCode,
                ComponentKind::Skill,
                "rust-patterns",
                Some("/workspace/demo/.claude/skills/rust-patterns/SKILL.md"),
                None,
                None,
            ),
            (
                PlatformTarget::ClaudeCode,
                ComponentKind::Rule,
                "rule:security",
                Some("/workspace/demo/.claude/rules/security.md"),
                None,
                None,
            ),
            (
                PlatformTarget::ClaudeCode,
                ComponentKind::Agent,
                "agent:reviewer",
                Some("/workspace/demo/.claude/agents/reviewer.md"),
                None,
                None,
            ),
            (
                PlatformTarget::ClaudeCode,
                ComponentKind::Command,
                "command:audit",
                Some("/workspace/demo/.claude/commands/audit.md"),
                None,
                None,
            ),
            (
                PlatformTarget::ClaudeCode,
                ComponentKind::Hook,
                "hook:pre-commit",
                None,
                Some((PathBuf::from(".claude/settings.json"), ConfigFormat::Json)),
                None,
            ),
            (
                PlatformTarget::ClaudeCode,
                ComponentKind::McpServer,
                "item:github",
                None,
                Some((PathBuf::from(".mcp.json"), ConfigFormat::Json)),
                None,
            ),
            (
                PlatformTarget::Codex,
                ComponentKind::Skill,
                "rust-patterns",
                Some("/workspace/demo/.agents/skills/rust-patterns/SKILL.md"),
                None,
                None,
            ),
            (
                PlatformTarget::Codex,
                ComponentKind::Rule,
                "rule:security",
                Some("/workspace/demo/.agents/rules/security.md"),
                None,
                None,
            ),
            (
                PlatformTarget::Codex,
                ComponentKind::Agent,
                "agent:reviewer",
                None,
                None,
                Some("Custom agent files are not supported on Codex."),
            ),
            (
                PlatformTarget::Codex,
                ComponentKind::Command,
                "command:audit",
                None,
                None,
                Some("Commands are not supported on Codex."),
            ),
            (
                PlatformTarget::Codex,
                ComponentKind::Hook,
                "hook:pre-commit",
                None,
                None,
                Some("Hooks are not supported on Codex."),
            ),
            (
                PlatformTarget::Codex,
                ComponentKind::McpServer,
                "item:github",
                None,
                Some((PathBuf::from(".codex/config.toml"), ConfigFormat::Toml)),
                None,
            ),
            (
                PlatformTarget::OpenCode,
                ComponentKind::Skill,
                "rust-patterns",
                Some("/workspace/demo/.opencode/skills/rust-patterns/SKILL.md"),
                None,
                None,
            ),
            (
                PlatformTarget::OpenCode,
                ComponentKind::Rule,
                "rule:security",
                Some("/workspace/demo/.opencode/rules/security.md"),
                None,
                None,
            ),
            (
                PlatformTarget::OpenCode,
                ComponentKind::Agent,
                "agent:reviewer",
                Some("/workspace/demo/.opencode/agents/reviewer.md"),
                None,
                None,
            ),
            (
                PlatformTarget::OpenCode,
                ComponentKind::Command,
                "command:audit",
                Some("/workspace/demo/.opencode/commands/audit.md"),
                None,
                None,
            ),
            (
                PlatformTarget::OpenCode,
                ComponentKind::Hook,
                "hook:pre-commit",
                None,
                None,
                Some(
                    "OpenCode uses JS/TS files under .opencode/plugins/ rather than JSON hook configs",
                ),
            ),
            (
                PlatformTarget::OpenCode,
                ComponentKind::McpServer,
                "item:github",
                None,
                Some((PathBuf::from("opencode.json"), ConfigFormat::Json)),
                None,
            ),
            (
                PlatformTarget::Cursor,
                ComponentKind::Skill,
                "rust-patterns",
                Some("/workspace/demo/.cursor/skills/rust-patterns/SKILL.md"),
                None,
                None,
            ),
            (
                PlatformTarget::Cursor,
                ComponentKind::Rule,
                "rule:security",
                Some("/workspace/demo/.cursor/rules/security.mdc"),
                None,
                None,
            ),
            (
                PlatformTarget::Cursor,
                ComponentKind::Agent,
                "agent:reviewer",
                None,
                None,
                Some("Custom agent files are not supported on Cursor."),
            ),
            (
                PlatformTarget::Cursor,
                ComponentKind::Command,
                "command:audit",
                None,
                None,
                Some("Standalone command files are not supported on Cursor."),
            ),
            (
                PlatformTarget::Cursor,
                ComponentKind::Hook,
                "hook:pre-commit",
                None,
                None,
                Some("Hooks are not supported on Cursor."),
            ),
            (
                PlatformTarget::Cursor,
                ComponentKind::McpServer,
                "item:github",
                None,
                Some((PathBuf::from(".cursor/mcp.json"), ConfigFormat::Json)),
                None,
            ),
        ];

        assert_eq!(cases.len(), 30);
        for (target, kind, id, expected_path, expected_config, expected_reason) in cases {
            let adapter = adapter_for(target);
            assert_eq!(
                adapter.target_path_for(root, kind, id),
                expected_path.map(PathBuf::from),
                "target={target:?} kind={kind:?} id={id}"
            );
            assert_eq!(
                adapter.config_target_for(root, kind),
                expected_config,
                "config_target_for target={target:?} kind={kind:?}"
            );
            assert_eq!(
                adapter.unsupported_reason(kind),
                expected_reason,
                "unsupported_reason target={target:?} kind={kind:?}"
            );
            match (expected_path, &expected_config, expected_reason) {
                (Some(_), None, None) => assert!(adapter.capability_level(kind).is_full()),
                (None, Some(_), None) => assert!(adapter.capability_level(kind).is_partial()),
                (None, None, Some(_)) => assert!(adapter.capability_level(kind).is_incompatible()),
                _ => panic!("invalid matrix case"),
            }
        }
    }

    #[test]
    fn rejects_path_traversal_reserved_names_and_unsafe_slugs() {
        let too_long = "a".repeat(129);
        let invalid = [
            "../evil",
            "rule:../evil",
            "a/b",
            "a\\b",
            ".",
            "..",
            "...",
            "",
            "   ",
            "rule:",
            "rule:   ",
            "rule:agent:foo",
            "foo..bar",
            "foo\0bar",
            "foo\nbar",
            "café",
            "CON",
            "nul.txt",
            "com1",
            "LPT9.md",
            too_long.as_str(),
        ];

        let adapter = adapter_for(PlatformTarget::Antigravity);
        for raw in invalid {
            assert_eq!(
                sanitize_component_slug(raw),
                None,
                "expected rejection for `{raw}`"
            );
            assert_eq!(
                adapter.target_path_for(Path::new("/ws"), ComponentKind::Rule, raw),
                None,
                "expected None target path for `{raw}`"
            );
        }

        assert_eq!(
            sanitize_component_slug("  rule:  .security_v1.2-beta.  "),
            Some("security_v1.2-beta".to_string())
        );
        assert_eq!(
            sanitize_component_slug("agent:reviewer"),
            Some("reviewer".to_string())
        );
        assert_eq!(
            sanitize_component_slug("command:audit"),
            Some("audit".to_string())
        );
        assert_eq!(
            sanitize_component_slug("hook:pre-commit"),
            Some("pre-commit".to_string())
        );
        assert_eq!(
            sanitize_component_slug("item:github"),
            Some("github".to_string())
        );
    }

    #[test]
    fn collects_skill_references_and_optional_scripts() {
        let work = unique_temp_dir("pa_collect_emitted_test");
        let skill_dir = work.join("skills/rust-patterns");
        let skill_file = skill_dir.join("SKILL.md");
        write_file(&skill_file, "# Rust Patterns\n");
        write_file(&skill_dir.join("references/guide.md"), "Guide body\n");
        write_file(&skill_dir.join("references/sub/notes.md"), "Notes body\n");
        write_file(&skill_dir.join("references/.git/config"), "ignored\n");
        write_file(
            &skill_dir.join("references/__pycache__/mod.pyc"),
            "ignored\n",
        );
        write_file(
            &skill_dir.join("references/node_modules/pkg/index.js"),
            "ignored\n",
        );
        write_file(&skill_dir.join("scripts/run.sh"), "#!/bin/sh\necho ok\n");
        write_file(&skill_dir.join("scripts/.git/HEAD"), "ignored\n");
        write_file(&skill_dir.join("scripts/__pycache__/x.pyc"), "ignored\n");
        write_file(&skill_dir.join("scripts/node_modules/dep.js"), "ignored\n");

        let outside_secret = work.join("secret.txt");
        write_file(&outside_secret, "TOP SECRET");

        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(
                &outside_secret,
                skill_dir.join("references/escape-link.md"),
            )
            .expect("create symlink");
            std::os::unix::fs::symlink(&outside_secret, skill_dir.join("scripts/escape.sh"))
                .expect("create symlink");
        }

        let adapter = adapter_for(PlatformTarget::Antigravity);

        let without_scripts = collect_component_emitted_files(
            adapter.as_ref(),
            ComponentKind::Skill,
            "rust-patterns",
            &skill_file,
            false,
        )
        .expect("collect without scripts");
        let paths_no_scripts: Vec<&str> = without_scripts.iter().map(|(p, _)| p.as_str()).collect();
        assert_eq!(
            paths_no_scripts,
            vec![
                ".agents/skills/rust-patterns/SKILL.md",
                ".agents/skills/rust-patterns/references/guide.md",
                ".agents/skills/rust-patterns/references/sub/notes.md",
            ]
        );

        let with_scripts = collect_component_emitted_files(
            adapter.as_ref(),
            ComponentKind::Skill,
            "rust-patterns",
            &skill_file,
            true,
        )
        .expect("collect with scripts");
        let paths_with_scripts: Vec<&str> = with_scripts.iter().map(|(p, _)| p.as_str()).collect();
        assert_eq!(
            paths_with_scripts,
            vec![
                ".agents/skills/rust-patterns/SKILL.md",
                ".agents/skills/rust-patterns/references/guide.md",
                ".agents/skills/rust-patterns/references/sub/notes.md",
                ".agents/skills/rust-patterns/scripts/run.sh",
            ]
        );

        let claude = adapter_for(PlatformTarget::ClaudeCode);
        let err = collect_component_emitted_files(
            claude.as_ref(),
            ComponentKind::Hook,
            "hook:pre-commit",
            &skill_file,
            false,
        )
        .expect_err("hooks unsupported");
        assert!(matches!(err, AdapterError::Unavailable { .. }));
        assert!(err.to_string().contains("settings.json"));

        let _ = fs::remove_dir_all(&work);
    }

    #[cfg(unix)]
    #[test]
    fn collect_component_emitted_files_rejects_symlinked_primary_file() {
        let work = unique_temp_dir("pa_platform_symlink_primary");
        let outside = work.join("outside-secret.md");
        write_file(&outside, "TOP SECRET");

        let skill_link = work.join("skills/evil/SKILL.md");
        fs::create_dir_all(skill_link.parent().expect("parent")).expect("mkdir");
        std::os::unix::fs::symlink(&outside, &skill_link).expect("symlink skill");

        let adapter = adapter_for(PlatformTarget::Antigravity);
        let err = collect_component_emitted_files(
            adapter.as_ref(),
            ComponentKind::Skill,
            "evil",
            &skill_link,
            false,
        )
        .expect_err("symlinked SKILL.md must be rejected");
        assert!(matches!(err, AdapterError::Unavailable { .. }));
        assert!(err.to_string().contains("symlink"));

        let _ = fs::remove_dir_all(&work);
    }

    #[test]
    fn opencode_prefers_existing_nested_config_and_whole_file_guard_rejects_mcp() {
        let work = unique_temp_dir("pa_opencode_guard");
        let fresh_root = work.join("fresh");
        let existing_root = work.join("existing");
        fs::create_dir_all(&fresh_root).expect("mkdir fresh");
        write_file(&existing_root.join(".opencode/opencode.json"), "{}");

        let opencode = adapter_for(PlatformTarget::OpenCode);
        assert_eq!(
            opencode.config_target_for(&fresh_root, ComponentKind::McpServer),
            Some((PathBuf::from("opencode.json"), ConfigFormat::Json))
        );
        assert_eq!(
            opencode.config_target_for(&existing_root, ComponentKind::McpServer),
            Some((PathBuf::from(".opencode/opencode.json"), ConfigFormat::Json))
        );

        let mcp_file = work.join("github.json");
        write_file(&mcp_file, r#"{"command":"npx","args":["-y","gh"]}"#);
        for target in PlatformTarget::ALL {
            let ad = adapter_for(target);
            let err = collect_component_emitted_files(
                ad.as_ref(),
                ComponentKind::McpServer,
                "github",
                &mcp_file,
                false,
            )
            .expect_err("whole-file emission must reject config-merged McpServer");
            assert!(matches!(err, AdapterError::Unavailable { .. }));
        }

        let _ = fs::remove_dir_all(&work);
    }

    #[test]
    fn collects_config_patches_with_opencode_translation_and_toml_crate() {
        let work = unique_temp_dir("pa_collect_patches");
        let target_root = work.join("proj");
        fs::create_dir_all(&target_root).expect("mkdir proj");

        let mcp_json = work.join("mcp/context7.json");
        write_file(
            &mcp_json,
            r#"{"mcpServers":{"context7":{"command":"npx","args":["-y","@upstash/context7-mcp"],"env":{"KEY":"val"}}}}"#,
        );
        let comp = DiscoveredComponent {
            id: "context7".to_string(),
            source_id: "local".to_string(),
            kind: ComponentKind::McpServer,
            risk_tier: pa_core::RiskTier::Tier2Runtime,
            description: "Context7 MCP".to_string(),
            relative_path: PathBuf::from("mcp/context7.json"),
            content_hash: "h".to_string(),
            estimated_tokens: 10,
            references: Vec::new(),
            supported_platforms: Vec::new(),
            plugin_id: None,
            license: None,
            upstream: None,
        };

        // Standard -> OpenCode translation
        let opencode_patch = collect_component_config_patch(
            adapter_for(PlatformTarget::OpenCode).as_ref(),
            &target_root,
            &comp,
            &mcp_json,
            InjectionMode::TeamCommitted,
        )
        .expect("opencode patch")
        .expect("some patch");
        assert_eq!(opencode_patch.target_rel_path, "opencode.json");
        assert_eq!(opencode_patch.patches[0].key_path, "/mcp/servers/context7");
        let oc_val: serde_json::Value =
            serde_json::from_str(&opencode_patch.patches[0].serialized_value).unwrap();
        assert_eq!(oc_val["type"], "local");
        assert_eq!(
            oc_val["command"],
            serde_json::json!(["npx", "-y", "@upstash/context7-mcp"])
        );
        assert_eq!(oc_val["environment"], serde_json::json!({"KEY": "val"}));
        assert_eq!(oc_val["disabled"], false);
        assert!(oc_val.get("enabled").is_none());

        for (source, expected) in [
            (
                r#"{"mcp":{"context7":{"type":"remote","url":"https://example.org","enabled":false}}}"#,
                true,
            ),
            (
                r#"{"mcp":{"timeout":{"catalog":1000},"servers":{"context7":{"type":"remote","url":"https://example.org","disabled":true}}}}"#,
                true,
            ),
            (r#"{"url":"https://example.org"}"#, false),
        ] {
            let file = work.join("remote.json");
            write_file(&file, source);
            let patch = collect_component_config_patch(
                adapter_for(PlatformTarget::OpenCode).as_ref(),
                &target_root,
                &comp,
                &file,
                InjectionMode::TeamCommitted,
            )
            .unwrap()
            .unwrap();
            assert_eq!(patch.patches.len(), 1);
            assert_eq!(patch.patches[0].key_path, "/mcp/servers/context7");
            let value: serde_json::Value =
                serde_json::from_str(&patch.patches[0].serialized_value).unwrap();
            assert_eq!(
                value,
                serde_json::json!({"type":"remote","url":"https://example.org","disabled":expected})
            );
        }

        // OpenCode -> Standard reverse translation
        let oc_mcp_json = work.join("mcp/oc-srv.json");
        write_file(
            &oc_mcp_json,
            r#"{"mcp":{"oc-srv":{"type":"local","command":["uvx","srv-pkg","--port","9"],"environment":{"TOKEN":"abc"},"enabled":true}}}"#,
        );
        let oc_comp = DiscoveredComponent {
            id: "oc-srv".to_string(),
            ..comp.clone()
        };
        let claude_from_oc = collect_component_config_patch(
            adapter_for(PlatformTarget::ClaudeCode).as_ref(),
            &target_root,
            &oc_comp,
            &oc_mcp_json,
            InjectionMode::TeamCommitted,
        )
        .unwrap()
        .unwrap();
        let std_val: serde_json::Value =
            serde_json::from_str(&claude_from_oc.patches[0].serialized_value).unwrap();
        assert_eq!(std_val["command"], "uvx");
        assert_eq!(
            std_val["args"],
            serde_json::json!(["srv-pkg", "--port", "9"])
        );
        assert_eq!(std_val["env"], serde_json::json!({"TOKEN": "abc"}));

        // Codex JSON -> TOML mcp_servers.context7
        let codex_patch = collect_component_config_patch(
            adapter_for(PlatformTarget::Codex).as_ref(),
            &target_root,
            &comp,
            &mcp_json,
            InjectionMode::TeamCommitted,
        )
        .expect("codex patch")
        .expect("some patch");
        assert_eq!(codex_patch.target_rel_path, ".codex/config.toml");
        assert_eq!(codex_patch.format, ConfigFormat::Toml);
        assert_eq!(codex_patch.patches[0].key_path, "mcp_servers.context7");
        assert!(
            canonical_value_hash(ConfigFormat::Toml, &codex_patch.patches[0].serialized_value)
                .is_ok()
        );

        // Complex TOML features: inline tables, multiline arrays, triple-quoted strings, slug filtering
        let complex_toml = work.join("mcp/complex.toml");
        write_file(
            &complex_toml,
            r#"
[mcp_servers.other]
command = "node"

[mcp_servers.context7]
command = "npx"
args = [
  "-y",
  "@upstash/context7-mcp",
]
notes = """
multi
line
"""
env = { KEY = "val" }

[mcp_servers.empty_only]
# comment only
"#,
        );
        let parsed_toml = collect_component_config_patch(
            adapter_for(PlatformTarget::Codex).as_ref(),
            &target_root,
            &comp,
            &complex_toml,
            InjectionMode::TeamCommitted,
        )
        .expect("complex toml parses")
        .unwrap();
        assert_eq!(parsed_toml.patches.len(), 1);
        assert_eq!(parsed_toml.patches[0].key_path, "mcp_servers.context7");

        // Null values rejected in TOML conversion (both inside objects and arrays)
        let null_obj = work.join("mcp/null-obj.json");
        write_file(&null_obj, r#"{"command":"npx","env":{"BAD":null}}"#);
        assert!(
            collect_component_config_patch(
                adapter_for(PlatformTarget::Codex).as_ref(),
                &target_root,
                &comp,
                &null_obj,
                InjectionMode::TeamCommitted,
            )
            .is_err()
        );
        let null_arr = work.join("mcp/null-arr.json");
        write_file(&null_arr, r#"{"command":"npx","args":["-y",null]}"#);
        assert!(
            collect_component_config_patch(
                adapter_for(PlatformTarget::Codex).as_ref(),
                &target_root,
                &comp,
                &null_arr,
                InjectionMode::TeamCommitted,
            )
            .is_err()
        );

        // Multi-plugin hook combining
        let hook_a_json = work.join("hooks/a.json");
        let hook_b_json = work.join("hooks/b.json");
        write_file(
            &hook_a_json,
            r#"{"hooks":{"PreToolUse":[{"matcher":"Bash","hooks":[]}]}}"#,
        );
        write_file(
            &hook_b_json,
            r#"{"hooks":{"PreToolUse":[{"matcher":"Write","hooks":[]}]}}"#,
        );
        let hook_a = collect_component_config_patch(
            adapter_for(PlatformTarget::ClaudeCode).as_ref(),
            &target_root,
            &DiscoveredComponent {
                id: "hook:a".to_string(),
                kind: ComponentKind::Hook,
                risk_tier: pa_core::RiskTier::Tier1Executable,
                relative_path: PathBuf::from("hooks/a.json"),
                ..comp.clone()
            },
            &hook_a_json,
            InjectionMode::TeamCommitted,
        )
        .unwrap()
        .unwrap();
        let hook_b = collect_component_config_patch(
            adapter_for(PlatformTarget::ClaudeCode).as_ref(),
            &target_root,
            &DiscoveredComponent {
                id: "hook:b".to_string(),
                kind: ComponentKind::Hook,
                risk_tier: pa_core::RiskTier::Tier1Executable,
                relative_path: PathBuf::from("hooks/b.json"),
                ..comp.clone()
            },
            &hook_b_json,
            InjectionMode::TeamCommitted,
        )
        .unwrap()
        .unwrap();
        let combined = combine_hook_patches(&[hook_a.clone(), hook_b.clone()]).unwrap();
        assert_eq!(combined.len(), 1);
        assert_eq!(combined[0].patches.len(), 1);
        let merged_arr: serde_json::Value =
            serde_json::from_str(&combined[0].patches[0].serialized_value).unwrap();
        assert_eq!(merged_arr.as_array().unwrap().len(), 2);

        let mut mixed_b = hook_b;
        mixed_b.mode = InjectionMode::LocalOverlay;
        let err = combine_hook_patches(&[hook_a, mixed_b]).unwrap_err();
        assert!(
            err.to_string().contains("InjectionMode"),
            "unexpected error: {err}"
        );

        let _ = fs::remove_dir_all(&work);
    }

    #[test]
    fn estimate_gateway_savings_handles_zero_small_and_large_sets() {
        let zero = estimate_gateway_savings(0, 0);
        assert_eq!(zero, GatewaySavingsPreview::default());

        let small = estimate_gateway_savings(120, 1);
        assert_eq!(
            small.gateway_overhead_tokens,
            MCP_GATEWAY_FIXED_OVERHEAD_TOKENS
        );
        assert_eq!(small.saved_tokens, 0);
        assert_eq!(small.savings_percent, 0);

        let large = estimate_gateway_savings(2400, 12);
        assert_eq!(large.copy_skill_tokens, 2400);
        assert_eq!(large.gateway_overhead_tokens, 240);
        assert_eq!(large.saved_tokens, 2160);
        assert_eq!(large.savings_percent, 90);
        assert_eq!(large.skill_count, 12);
    }

    #[test]
    fn build_mcp_gateway_config_patch_covers_all_five_platforms_and_validates_roots() {
        let work = unique_temp_dir("mcp-gateway-patch");
        let target_root = work.join("project");
        let nested_opencode_root = work.join("opencode-nested");
        fs::create_dir_all(&target_root).unwrap();
        write_file(&nested_opencode_root.join(".opencode/opencode.json"), "{}");

        let roots = vec![work.join("src-b"), work.join("src-a"), work.join("src-a")];

        let expected: [(PlatformTarget, &Path, &str, ConfigFormat, &str); 6] = [
            (
                PlatformTarget::Antigravity,
                &target_root,
                ".agents/mcp_config.json",
                ConfigFormat::Json,
                "/mcpServers/plugin-agent-gateway",
            ),
            (
                PlatformTarget::ClaudeCode,
                &target_root,
                ".mcp.json",
                ConfigFormat::Json,
                "/mcpServers/plugin-agent-gateway",
            ),
            (
                PlatformTarget::Codex,
                &target_root,
                ".codex/config.toml",
                ConfigFormat::Toml,
                "mcp_servers.plugin-agent-gateway",
            ),
            (
                PlatformTarget::OpenCode,
                &target_root,
                "opencode.json",
                ConfigFormat::Json,
                "/mcp/servers/plugin-agent-gateway",
            ),
            (
                PlatformTarget::OpenCode,
                &nested_opencode_root,
                ".opencode/opencode.json",
                ConfigFormat::Json,
                "/mcp/servers/plugin-agent-gateway",
            ),
            (
                PlatformTarget::Cursor,
                &target_root,
                ".cursor/mcp.json",
                ConfigFormat::Json,
                "/mcpServers/plugin-agent-gateway",
            ),
        ];

        for (target, root, rel_path, format, key_path) in expected {
            let patch = build_mcp_gateway_config_patch(
                adapter_for(target).as_ref(),
                root,
                &roots,
                InjectionMode::TeamCommitted,
                None,
            )
            .expect("gateway patch");
            assert_eq!(patch.target_rel_path, rel_path);
            assert_eq!(patch.format, format);
            assert_eq!(patch.patches.len(), 1);
            assert_eq!(patch.patches[0].key_path, key_path);
            assert!(canonical_value_hash(format, &patch.patches[0].serialized_value).is_ok());
        }

        // Rejects empty, relative, and leading-dash roots
        assert!(
            build_mcp_gateway_config_patch(
                adapter_for(PlatformTarget::ClaudeCode).as_ref(),
                &target_root,
                &[],
                InjectionMode::TeamCommitted,
                None,
            )
            .is_err()
        );
        assert!(
            build_mcp_gateway_config_patch(
                adapter_for(PlatformTarget::ClaudeCode).as_ref(),
                &target_root,
                &[PathBuf::from("relative/skills")],
                InjectionMode::TeamCommitted,
                None,
            )
            .is_err()
        );
        assert!(
            build_mcp_gateway_config_patch(
                adapter_for(PlatformTarget::ClaudeCode).as_ref(),
                &target_root,
                &[PathBuf::from("-flag")],
                InjectionMode::TeamCommitted,
                None,
            )
            .is_err()
        );

        // Safe merge into existing Claude JSON config with sibling user MCP entry + conflict protection
        let claude_mcp = target_root.join(".mcp.json");
        write_file(
            &claude_mcp,
            r#"{"mcpServers":{"user-tool":{"command":"npx","args":["-y","user-mcp"]}}}"#,
        );
        let claude_patch = build_mcp_gateway_config_patch(
            adapter_for(PlatformTarget::ClaudeCode).as_ref(),
            &target_root,
            &roots,
            InjectionMode::TeamCommitted,
            None,
        )
        .unwrap();
        let report1 = pa_core::apply_project_injection_with_patches(
            &target_root,
            &pa_core::ProjectLockfile::default(),
            &std::collections::BTreeMap::new(),
            &[],
            std::slice::from_ref(&claude_patch),
            false,
        )
        .expect("merge claude");
        assert!(report1.skipped_conflicts.is_empty());
        let merged_json = fs::read_to_string(&claude_mcp).unwrap();
        assert!(merged_json.contains("user-tool"));
        assert!(merged_json.contains(MCP_GATEWAY_SERVER_ID));

        let _ = fs::remove_dir_all(&work);
    }
}

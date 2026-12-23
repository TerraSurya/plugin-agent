use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use pa_core::{ComponentKind, PlatformTarget};

use crate::source::{AdapterError, AdapterResult};

/// Sanitizes a component identifier into a safe, single relative path segment.
///
/// Strips at most one leading known namespace prefix (`rule:`, `agent:`, `command:`,
/// `hook:`, `item:`), trims surrounding whitespace, and allows only ASCII alphanumeric
/// characters, `-`, `_`, and `.` while rejecting empty values, `.`, `..`, and any `..`
/// sequence.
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

    if slug.is_empty()
        || slug == "."
        || slug == ".."
        || slug.contains("..")
        || slug
            .bytes()
            .any(|b| !(b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.')))
    {
        return None;
    }

    Some(slug.to_string())
}

/// Contract implemented by each supported AI platform target.
pub trait PlatformAdapter: Send + Sync {
    fn target(&self) -> PlatformTarget;

    /// Relative directory inside a project's primary folder where project-level
    /// skills are injected (e.g. `.agents/skills` or `.claude/skills`).
    fn project_skills_rel_dir(&self) -> &'static str;

    /// Computes the injection path for a single skill inside `primary_folder`.
    fn skill_target_path(&self, primary_folder: &Path, skill_id: &str) -> PathBuf {
        primary_folder
            .join(self.project_skills_rel_dir())
            .join(skill_id)
            .join("SKILL.md")
    }

    /// Computes the target path for a component of the given `kind` inside `target_root`.
    ///
    /// Returns `None` when `kind` is unsupported on this platform or `component_id` fails
    /// [`sanitize_component_slug`].
    fn target_path_for(
        &self,
        target_root: &Path,
        kind: ComponentKind,
        component_id: &str,
    ) -> Option<PathBuf>;

    /// Returns a human-readable explanation when `kind` is unsupported on this platform.
    fn unsupported_reason(&self, kind: ComponentKind) -> Option<&'static str>;
}

#[derive(Debug, Default, Clone, Copy)]
pub struct AntigravityAdapter;

impl PlatformAdapter for AntigravityAdapter {
    fn target(&self) -> PlatformTarget {
        PlatformTarget::Antigravity
    }

    fn project_skills_rel_dir(&self) -> &'static str {
        ".agents/skills"
    }

    fn target_path_for(
        &self,
        target_root: &Path,
        kind: ComponentKind,
        component_id: &str,
    ) -> Option<PathBuf> {
        let slug = sanitize_component_slug(component_id)?;
        match kind {
            ComponentKind::Skill => Some(
                target_root
                    .join(".agents/skills")
                    .join(slug)
                    .join("SKILL.md"),
            ),
            ComponentKind::Rule => {
                Some(target_root.join(".agents/rules").join(format!("{slug}.md")))
            }
            ComponentKind::Agent => Some(
                target_root
                    .join(".agents/agents")
                    .join(format!("{slug}.md")),
            ),
            ComponentKind::Command | ComponentKind::Hook | ComponentKind::McpServer => None,
        }
    }

    fn unsupported_reason(&self, kind: ComponentKind) -> Option<&'static str> {
        match kind {
            ComponentKind::Skill | ComponentKind::Rule | ComponentKind::Agent => None,
            ComponentKind::Command => {
                Some("Commands are not supported as standalone files on Antigravity.")
            }
            ComponentKind::Hook => {
                Some("Hooks require config merging and are deferred beyond v0.1.1.")
            }
            ComponentKind::McpServer => Some("MCP server sync is managed in v0.2.0/v0.3.0."),
        }
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct ClaudeCodeAdapter;

impl PlatformAdapter for ClaudeCodeAdapter {
    fn target(&self) -> PlatformTarget {
        PlatformTarget::ClaudeCode
    }

    fn project_skills_rel_dir(&self) -> &'static str {
        ".claude/skills"
    }

    fn target_path_for(
        &self,
        target_root: &Path,
        kind: ComponentKind,
        component_id: &str,
    ) -> Option<PathBuf> {
        let slug = sanitize_component_slug(component_id)?;
        match kind {
            ComponentKind::Skill => Some(
                target_root
                    .join(".claude/skills")
                    .join(slug)
                    .join("SKILL.md"),
            ),
            ComponentKind::Rule => {
                Some(target_root.join(".claude/rules").join(format!("{slug}.md")))
            }
            ComponentKind::Agent => Some(
                target_root
                    .join(".claude/agents")
                    .join(format!("{slug}.md")),
            ),
            ComponentKind::Command => Some(
                target_root
                    .join(".claude/commands")
                    .join(format!("{slug}.md")),
            ),
            ComponentKind::Hook | ComponentKind::McpServer => None,
        }
    }

    fn unsupported_reason(&self, kind: ComponentKind) -> Option<&'static str> {
        match kind {
            ComponentKind::Skill
            | ComponentKind::Rule
            | ComponentKind::Agent
            | ComponentKind::Command => None,
            ComponentKind::Hook => {
                Some("Hooks require settings.json merging and are deferred beyond v0.1.1.")
            }
            ComponentKind::McpServer => Some("MCP server sync is managed in v0.2.0/v0.3.0."),
        }
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct CodexAdapter;

impl PlatformAdapter for CodexAdapter {
    fn target(&self) -> PlatformTarget {
        PlatformTarget::Codex
    }

    fn project_skills_rel_dir(&self) -> &'static str {
        ".agents/skills"
    }

    fn target_path_for(
        &self,
        target_root: &Path,
        kind: ComponentKind,
        component_id: &str,
    ) -> Option<PathBuf> {
        let slug = sanitize_component_slug(component_id)?;
        match kind {
            ComponentKind::Skill => Some(
                target_root
                    .join(".agents/skills")
                    .join(slug)
                    .join("SKILL.md"),
            ),
            ComponentKind::Rule => {
                Some(target_root.join(".agents/rules").join(format!("{slug}.md")))
            }
            ComponentKind::Agent
            | ComponentKind::Command
            | ComponentKind::Hook
            | ComponentKind::McpServer => None,
        }
    }

    fn unsupported_reason(&self, kind: ComponentKind) -> Option<&'static str> {
        match kind {
            ComponentKind::Skill | ComponentKind::Rule => None,
            ComponentKind::Agent => Some("Custom agent files are not supported on Codex."),
            ComponentKind::Command => Some("Commands are not supported on Codex."),
            ComponentKind::Hook => {
                Some("Hooks require config merging and are deferred beyond v0.1.1.")
            }
            ComponentKind::McpServer => Some("MCP server sync is managed in v0.2.0/v0.3.0."),
        }
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct OpenCodeAdapter;

impl PlatformAdapter for OpenCodeAdapter {
    fn target(&self) -> PlatformTarget {
        PlatformTarget::OpenCode
    }

    fn project_skills_rel_dir(&self) -> &'static str {
        ".opencode/skills"
    }

    fn target_path_for(
        &self,
        target_root: &Path,
        kind: ComponentKind,
        component_id: &str,
    ) -> Option<PathBuf> {
        let slug = sanitize_component_slug(component_id)?;
        match kind {
            ComponentKind::Skill => Some(
                target_root
                    .join(".opencode/skills")
                    .join(slug)
                    .join("SKILL.md"),
            ),
            ComponentKind::Rule => Some(
                target_root
                    .join(".opencode/rules")
                    .join(format!("{slug}.md")),
            ),
            ComponentKind::Agent => Some(
                target_root
                    .join(".opencode/agents")
                    .join(format!("{slug}.md")),
            ),
            ComponentKind::Command => Some(
                target_root
                    .join(".opencode/commands")
                    .join(format!("{slug}.md")),
            ),
            ComponentKind::Hook | ComponentKind::McpServer => None,
        }
    }

    fn unsupported_reason(&self, kind: ComponentKind) -> Option<&'static str> {
        match kind {
            ComponentKind::Skill
            | ComponentKind::Rule
            | ComponentKind::Agent
            | ComponentKind::Command => None,
            ComponentKind::Hook => {
                Some("Hooks require config merging and are deferred beyond v0.1.1.")
            }
            ComponentKind::McpServer => Some("MCP server sync is managed in v0.2.0/v0.3.0."),
        }
    }
}

/// Returns the built-in adapter for a given [`PlatformTarget`].
pub fn adapter_for(target: PlatformTarget) -> Box<dyn PlatformAdapter> {
    match target {
        PlatformTarget::Antigravity => Box::new(AntigravityAdapter),
        PlatformTarget::ClaudeCode => Box::new(ClaudeCodeAdapter),
        PlatformTarget::Codex => Box::new(CodexAdapter),
        PlatformTarget::OpenCode => Box::new(OpenCodeAdapter),
    }
}

/// Collects all relative POSIX output paths and file bytes to emit for a component.
///
/// For [`ComponentKind::Skill`], this always includes files under `references/` and
/// includes files under `scripts/` only when `include_scripts` is `true`. Skips `.git`,
/// `__pycache__`, `node_modules`, and symlinks (preventing directory escape), and sorts
/// extra emitted files deterministically by relative path.
pub fn collect_component_emitted_files(
    adapter: &dyn PlatformAdapter,
    kind: ComponentKind,
    component_id: &str,
    src_component_file: &Path,
    include_scripts: bool,
) -> AdapterResult<Vec<(String, Vec<u8>)>> {
    if let Some(reason) = adapter.unsupported_reason(kind) {
        return Err(AdapterError::Unavailable {
            id: component_id.to_string(),
            reason: reason.to_string(),
        });
    }

    let Some(rel_primary) = adapter.target_path_for(Path::new(""), kind, component_id) else {
        return Err(AdapterError::Unavailable {
            id: component_id.to_string(),
            reason: format!("invalid component slug `{component_id}`"),
        });
    };

    let src_meta = fs::symlink_metadata(src_component_file).map_err(|source| AdapterError::Io {
        path: src_component_file.to_path_buf(),
        source,
    })?;
    if src_meta.file_type().is_symlink() || !src_meta.file_type().is_file() {
        return Err(AdapterError::Unavailable {
            id: component_id.to_string(),
            reason: format!(
                "component source `{}` is a symlink or non-regular file",
                src_component_file.display()
            ),
        });
    }

    let primary_bytes = fs::read(src_component_file).map_err(|source| AdapterError::Io {
        path: src_component_file.to_path_buf(),
        source,
    })?;

    let mut emitted = vec![(to_posix_path(&rel_primary), primary_bytes)];

    if kind == ComponentKind::Skill
        && let (Some(skill_dir), Some(dest_skill_dir)) =
            (src_component_file.parent(), rel_primary.parent())
    {
        let mut extras = Vec::new();
        collect_skill_subdir(skill_dir, dest_skill_dir, "references", &mut extras)?;
        if include_scripts {
            collect_skill_subdir(skill_dir, dest_skill_dir, "scripts", &mut extras)?;
        }
        extras.sort_by(|a, b| a.0.cmp(&b.0));
        emitted.extend(extras);
    }

    Ok(emitted)
}

fn collect_skill_subdir(
    skill_dir: &Path,
    dest_skill_dir: &Path,
    subdir_name: &str,
    out: &mut Vec<(String, Vec<u8>)>,
) -> AdapterResult<()> {
    let sub_root = skill_dir.join(subdir_name);
    let meta = match fs::symlink_metadata(&sub_root) {
        Ok(meta) => meta,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(()),
        Err(source) => {
            return Err(AdapterError::Io {
                path: sub_root,
                source,
            });
        }
    };
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Ok(());
    }
    walk_skill_assets(skill_dir, dest_skill_dir, &sub_root, out)
}

fn walk_skill_assets(
    skill_dir: &Path,
    dest_skill_dir: &Path,
    dir: &Path,
    out: &mut Vec<(String, Vec<u8>)>,
) -> AdapterResult<()> {
    let entries = fs::read_dir(dir).map_err(|source| AdapterError::Io {
        path: dir.to_path_buf(),
        source,
    })?;
    let mut paths: Vec<PathBuf> = entries
        .collect::<Result<Vec<_>, _>>()
        .map_err(|source| AdapterError::Io {
            path: dir.to_path_buf(),
            source,
        })?
        .into_iter()
        .map(|entry| entry.path())
        .collect();
    paths.sort();

    for path in paths {
        let meta = fs::symlink_metadata(&path).map_err(|source| AdapterError::Io {
            path: path.clone(),
            source,
        })?;
        let file_type = meta.file_type();
        if file_type.is_symlink() {
            continue;
        }
        if file_type.is_dir() {
            let skip = path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|name| matches!(name, ".git" | "__pycache__" | "node_modules"));
            if !skip {
                walk_skill_assets(skill_dir, dest_skill_dir, &path, out)?;
            }
        } else if file_type.is_file() {
            let rel_from_skill =
                path.strip_prefix(skill_dir)
                    .map_err(|_| AdapterError::Unavailable {
                        id: path.display().to_string(),
                        reason: "asset path escaped skill directory".into(),
                    })?;
            let bytes = fs::read(&path).map_err(|source| AdapterError::Io {
                path: path.clone(),
                source,
            })?;
            out.push((to_posix_path(&dest_skill_dir.join(rel_from_skill)), bytes));
        }
    }

    Ok(())
}

fn to_posix_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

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
    fn resolves_platform_skill_paths() {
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
    }

    #[test]
    fn maps_all_platforms_and_component_kinds_matrix() {
        let root = Path::new("/workspace/demo");

        let cases = [
            // Antigravity
            (
                PlatformTarget::Antigravity,
                ComponentKind::Skill,
                "rust-patterns",
                Some("/workspace/demo/.agents/skills/rust-patterns/SKILL.md"),
                None,
            ),
            (
                PlatformTarget::Antigravity,
                ComponentKind::Rule,
                "rule:security",
                Some("/workspace/demo/.agents/rules/security.md"),
                None,
            ),
            (
                PlatformTarget::Antigravity,
                ComponentKind::Agent,
                "agent:reviewer",
                Some("/workspace/demo/.agents/agents/reviewer.md"),
                None,
            ),
            (
                PlatformTarget::Antigravity,
                ComponentKind::Command,
                "command:audit",
                None,
                Some("Commands are not supported as standalone files on Antigravity."),
            ),
            (
                PlatformTarget::Antigravity,
                ComponentKind::Hook,
                "hook:pre-commit",
                None,
                Some("Hooks require config merging and are deferred beyond v0.1.1."),
            ),
            (
                PlatformTarget::Antigravity,
                ComponentKind::McpServer,
                "item:github",
                None,
                Some("MCP server sync is managed in v0.2.0/v0.3.0."),
            ),
            // ClaudeCode
            (
                PlatformTarget::ClaudeCode,
                ComponentKind::Skill,
                "rust-patterns",
                Some("/workspace/demo/.claude/skills/rust-patterns/SKILL.md"),
                None,
            ),
            (
                PlatformTarget::ClaudeCode,
                ComponentKind::Rule,
                "rule:security",
                Some("/workspace/demo/.claude/rules/security.md"),
                None,
            ),
            (
                PlatformTarget::ClaudeCode,
                ComponentKind::Agent,
                "agent:reviewer",
                Some("/workspace/demo/.claude/agents/reviewer.md"),
                None,
            ),
            (
                PlatformTarget::ClaudeCode,
                ComponentKind::Command,
                "command:audit",
                Some("/workspace/demo/.claude/commands/audit.md"),
                None,
            ),
            (
                PlatformTarget::ClaudeCode,
                ComponentKind::Hook,
                "hook:pre-commit",
                None,
                Some("Hooks require settings.json merging and are deferred beyond v0.1.1."),
            ),
            (
                PlatformTarget::ClaudeCode,
                ComponentKind::McpServer,
                "item:github",
                None,
                Some("MCP server sync is managed in v0.2.0/v0.3.0."),
            ),
            // Codex
            (
                PlatformTarget::Codex,
                ComponentKind::Skill,
                "rust-patterns",
                Some("/workspace/demo/.agents/skills/rust-patterns/SKILL.md"),
                None,
            ),
            (
                PlatformTarget::Codex,
                ComponentKind::Rule,
                "rule:security",
                Some("/workspace/demo/.agents/rules/security.md"),
                None,
            ),
            (
                PlatformTarget::Codex,
                ComponentKind::Agent,
                "agent:reviewer",
                None,
                Some("Custom agent files are not supported on Codex."),
            ),
            (
                PlatformTarget::Codex,
                ComponentKind::Command,
                "command:audit",
                None,
                Some("Commands are not supported on Codex."),
            ),
            (
                PlatformTarget::Codex,
                ComponentKind::Hook,
                "hook:pre-commit",
                None,
                Some("Hooks require config merging and are deferred beyond v0.1.1."),
            ),
            (
                PlatformTarget::Codex,
                ComponentKind::McpServer,
                "item:github",
                None,
                Some("MCP server sync is managed in v0.2.0/v0.3.0."),
            ),
            // OpenCode
            (
                PlatformTarget::OpenCode,
                ComponentKind::Skill,
                "rust-patterns",
                Some("/workspace/demo/.opencode/skills/rust-patterns/SKILL.md"),
                None,
            ),
            (
                PlatformTarget::OpenCode,
                ComponentKind::Rule,
                "rule:security",
                Some("/workspace/demo/.opencode/rules/security.md"),
                None,
            ),
            (
                PlatformTarget::OpenCode,
                ComponentKind::Agent,
                "agent:reviewer",
                Some("/workspace/demo/.opencode/agents/reviewer.md"),
                None,
            ),
            (
                PlatformTarget::OpenCode,
                ComponentKind::Command,
                "command:audit",
                Some("/workspace/demo/.opencode/commands/audit.md"),
                None,
            ),
            (
                PlatformTarget::OpenCode,
                ComponentKind::Hook,
                "hook:pre-commit",
                None,
                Some("Hooks require config merging and are deferred beyond v0.1.1."),
            ),
            (
                PlatformTarget::OpenCode,
                ComponentKind::McpServer,
                "item:github",
                None,
                Some("MCP server sync is managed in v0.2.0/v0.3.0."),
            ),
        ];

        assert_eq!(cases.len(), 24);
        for (target, kind, id, expected_path, expected_reason) in cases {
            let adapter = adapter_for(target);
            assert_eq!(
                adapter.target_path_for(root, kind, id),
                expected_path.map(PathBuf::from),
                "target={target:?} kind={kind:?} id={id}"
            );
            assert_eq!(
                adapter.unsupported_reason(kind),
                expected_reason,
                "unsupported_reason target={target:?} kind={kind:?}"
            );
        }
    }

    #[test]
    fn rejects_path_traversal_and_unsafe_slugs() {
        let invalid = [
            "../evil",
            "rule:../evil",
            "a/b",
            "a\\b",
            ".",
            "..",
            "",
            "   ",
            "rule:",
            "rule:   ",
            "rule:agent:foo",
            "foo..bar",
            "foo\0bar",
            "foo\nbar",
            "café",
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
            sanitize_component_slug("  rule:  security_v1.2-beta  "),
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

        // Unsupported kind returns Unavailable with reason.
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

        // Invalid slug returns Unavailable.
        let err = collect_component_emitted_files(
            adapter.as_ref(),
            ComponentKind::Rule,
            "rule:../evil",
            &skill_file,
            false,
        )
        .expect_err("invalid slug");
        assert!(matches!(err, AdapterError::Unavailable { .. }));
        assert!(err.to_string().contains("invalid component slug"));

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

        let rule_link = work.join("rules/evil.md");
        fs::create_dir_all(rule_link.parent().expect("parent")).expect("mkdir");
        std::os::unix::fs::symlink(&outside, &rule_link).expect("symlink rule");

        let adapter = adapter_for(PlatformTarget::Antigravity);
        let skill_err = collect_component_emitted_files(
            adapter.as_ref(),
            ComponentKind::Skill,
            "evil",
            &skill_link,
            false,
        )
        .expect_err("symlinked SKILL.md must be rejected");
        assert!(matches!(skill_err, AdapterError::Unavailable { .. }));
        assert!(skill_err.to_string().contains("symlink"));

        let rule_err = collect_component_emitted_files(
            adapter.as_ref(),
            ComponentKind::Rule,
            "rule:evil",
            &rule_link,
            false,
        )
        .expect_err("symlinked rule must be rejected");
        assert!(matches!(rule_err, AdapterError::Unavailable { .. }));
        assert!(rule_err.to_string().contains("symlink"));

        let _ = fs::remove_dir_all(&work);
    }
}

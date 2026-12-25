use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use pa_core::{
    ComponentKind, ConfigFormat, ConfigKeyPatch, DesiredConfigPatch, InjectionMode, PlatformTarget,
    RiskTier, canonical_value_hash,
};
use serde::Serialize;

use crate::source::{AdapterError, AdapterResult, DiscoveredComponent};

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
    fn skill_target_path(&self, primary_folder: &Path, skill_id: &str) -> PathBuf {
        primary_folder
            .join(self.project_skills_rel_dir())
            .join(skill_id)
            .join("SKILL.md")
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

    fn capability_level(&self, kind: ComponentKind) -> SupportLevel {
        match kind {
            ComponentKind::Skill | ComponentKind::Rule | ComponentKind::Agent => SupportLevel::Full,
            ComponentKind::McpServer => SupportLevel::Partial {
                degradation: "key-merged into .agents/mcp_config.json",
                warning: "Antigravity MCP servers are merged under /mcpServers/<id> in .agents/mcp_config.json; existing user keys are preserved.",
            },
            ComponentKind::Command => SupportLevel::Incompatible {
                reason: "Commands are not supported as standalone files on Antigravity.",
            },
            ComponentKind::Hook => SupportLevel::Incompatible {
                reason: "Hooks are not supported on Antigravity.",
            },
        }
    }

    fn config_target_for(
        &self,
        _target_root: &Path,
        kind: ComponentKind,
    ) -> Option<(PathBuf, ConfigFormat)> {
        match kind {
            ComponentKind::McpServer => {
                Some((PathBuf::from(".agents/mcp_config.json"), ConfigFormat::Json))
            }
            _ => None,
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

    fn capability_level(&self, kind: ComponentKind) -> SupportLevel {
        match kind {
            ComponentKind::Skill
            | ComponentKind::Rule
            | ComponentKind::Agent
            | ComponentKind::Command => SupportLevel::Full,
            ComponentKind::McpServer => SupportLevel::Partial {
                degradation: "key-merged into .mcp.json",
                warning: "Claude Code MCP servers are merged under /mcpServers/<id> in .mcp.json; existing user keys are preserved.",
            },
            ComponentKind::Hook => SupportLevel::Partial {
                degradation: "key-merged into .claude/settings.json",
                warning: "Claude Code hooks are merged under /hooks/<event> in .claude/settings.json; existing user hooks are preserved.",
            },
        }
    }

    fn config_target_for(
        &self,
        _target_root: &Path,
        kind: ComponentKind,
    ) -> Option<(PathBuf, ConfigFormat)> {
        match kind {
            ComponentKind::McpServer => Some((PathBuf::from(".mcp.json"), ConfigFormat::Json)),
            ComponentKind::Hook => {
                Some((PathBuf::from(".claude/settings.json"), ConfigFormat::Json))
            }
            _ => None,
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

    fn capability_level(&self, kind: ComponentKind) -> SupportLevel {
        match kind {
            ComponentKind::Skill | ComponentKind::Rule => SupportLevel::Full,
            ComponentKind::McpServer => SupportLevel::Partial {
                degradation: "key-merged into .codex/config.toml",
                warning: "Codex MCP servers are merged under mcp_servers.<id> in .codex/config.toml; existing user keys are preserved.",
            },
            ComponentKind::Agent => SupportLevel::Incompatible {
                reason: "Custom agent files are not supported on Codex.",
            },
            ComponentKind::Command => SupportLevel::Incompatible {
                reason: "Commands are not supported on Codex.",
            },
            ComponentKind::Hook => SupportLevel::Incompatible {
                reason: "Hooks are not supported on Codex.",
            },
        }
    }

    fn config_target_for(
        &self,
        _target_root: &Path,
        kind: ComponentKind,
    ) -> Option<(PathBuf, ConfigFormat)> {
        match kind {
            ComponentKind::McpServer => {
                Some((PathBuf::from(".codex/config.toml"), ConfigFormat::Toml))
            }
            _ => None,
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

    fn capability_level(&self, kind: ComponentKind) -> SupportLevel {
        match kind {
            ComponentKind::Skill
            | ComponentKind::Rule
            | ComponentKind::Agent
            | ComponentKind::Command => SupportLevel::Full,
            ComponentKind::McpServer => SupportLevel::Partial {
                degradation: "key-merged into opencode.json",
                warning: "OpenCode MCP servers are merged under /mcp/<id> in opencode.json (or .opencode/opencode.json when already present); existing user keys are preserved.",
            },
            ComponentKind::Hook => SupportLevel::Incompatible {
                reason: "OpenCode uses JS/TS files under .opencode/plugins/ rather than JSON hook configs",
            },
        }
    }

    fn config_target_for(
        &self,
        target_root: &Path,
        kind: ComponentKind,
    ) -> Option<(PathBuf, ConfigFormat)> {
        match kind {
            ComponentKind::McpServer => {
                let nested = PathBuf::from(".opencode/opencode.json");
                if is_safe_non_symlink_rel_file(target_root, ".opencode/opencode.json") {
                    Some((nested, ConfigFormat::Json))
                } else {
                    Some((PathBuf::from("opencode.json"), ConfigFormat::Json))
                }
            }
            _ => None,
        }
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct CursorAdapter;

impl PlatformAdapter for CursorAdapter {
    fn target(&self) -> PlatformTarget {
        PlatformTarget::Cursor
    }

    fn project_skills_rel_dir(&self) -> &'static str {
        ".cursor/skills"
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
                    .join(".cursor/skills")
                    .join(slug)
                    .join("SKILL.md"),
            ),
            ComponentKind::Rule => Some(
                target_root
                    .join(".cursor/rules")
                    .join(format!("{slug}.mdc")),
            ),
            ComponentKind::Agent
            | ComponentKind::Command
            | ComponentKind::Hook
            | ComponentKind::McpServer => None,
        }
    }

    fn capability_level(&self, kind: ComponentKind) -> SupportLevel {
        match kind {
            ComponentKind::Skill | ComponentKind::Rule => SupportLevel::Full,
            ComponentKind::McpServer => SupportLevel::Partial {
                degradation: "key-merged into .cursor/mcp.json",
                warning: "Cursor MCP servers are merged under /mcpServers/<id> in .cursor/mcp.json; existing user keys are preserved.",
            },
            ComponentKind::Agent => SupportLevel::Incompatible {
                reason: "Custom agent files are not supported on Cursor.",
            },
            ComponentKind::Command => SupportLevel::Incompatible {
                reason: "Standalone command files are not supported on Cursor.",
            },
            ComponentKind::Hook => SupportLevel::Incompatible {
                reason: "Hooks are not supported on Cursor.",
            },
        }
    }

    fn config_target_for(
        &self,
        _target_root: &Path,
        kind: ComponentKind,
    ) -> Option<(PathBuf, ConfigFormat)> {
        match kind {
            ComponentKind::McpServer => {
                Some((PathBuf::from(".cursor/mcp.json"), ConfigFormat::Json))
            }
            _ => None,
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
        PlatformTarget::Cursor => Box::new(CursorAdapter),
    }
}

/// Collects all relative POSIX output paths and file bytes to emit for a component.
///
/// Rejects component kinds that require key-level config merging (see
/// [`PlatformAdapter::config_target_for`]) so whole-file emission can never overwrite
/// shared configuration files.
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

    if let Some((config_rel, _)) = adapter.config_target_for(Path::new(""), kind) {
        return Err(AdapterError::Unavailable {
            id: component_id.to_string(),
            reason: format!(
                "component kind `{kind:?}` uses key-level config merging into `{}` and cannot be emitted as a whole file",
                to_posix_path(&config_rel)
            ),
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

fn is_safe_non_symlink_rel_file(root: &Path, rel: &str) -> bool {
    let Ok(root_meta) = fs::symlink_metadata(root) else {
        return false;
    };
    if root_meta.file_type().is_symlink() || !root_meta.is_dir() {
        return false;
    }
    let Ok(canon_root) = fs::canonicalize(root) else {
        return false;
    };
    let mut cur = root.to_path_buf();
    let components: Vec<Component<'_>> = Path::new(rel).components().collect();
    if components.is_empty() {
        return false;
    }
    for (idx, comp) in components.iter().enumerate() {
        let Component::Normal(seg) = comp else {
            return false;
        };
        cur.push(seg);
        let Ok(meta) = fs::symlink_metadata(&cur) else {
            return false;
        };
        if meta.file_type().is_symlink() {
            return false;
        }
        let is_last = idx + 1 == components.len();
        if is_last {
            if !meta.is_file() {
                return false;
            }
        } else if !meta.is_dir() {
            return false;
        }
    }
    fs::canonicalize(&cur).is_ok_and(|c| c.starts_with(&canon_root))
}

/// Reserved MCP server identifier emitted for zero-file `InjectionStrategy::McpGateway`.
pub const MCP_GATEWAY_SERVER_ID: &str = "plugin-agent-gateway";

/// Estimated fixed MCP tool-schema overhead (tokens) for `pa mcp-gateway` (3 small read-only tools).
pub const MCP_GATEWAY_FIXED_OVERHEAD_TOKENS: usize = 240;

/// Copy-vs-Gateway token footprint comparison for a project's selected skills.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GatewaySavingsPreview {
    pub copy_skill_tokens: usize,
    pub gateway_overhead_tokens: usize,
    pub saved_tokens: usize,
    pub savings_percent: u8,
    pub skill_count: usize,
}

/// Estimates token savings from serving `skill_count` skills over `pa mcp-gateway`
/// instead of eagerly copying `copy_skill_tokens` into platform directories.
pub fn estimate_gateway_savings(
    copy_skill_tokens: usize,
    skill_count: usize,
) -> GatewaySavingsPreview {
    if skill_count == 0 {
        return GatewaySavingsPreview::default();
    }
    let gateway_overhead_tokens = MCP_GATEWAY_FIXED_OVERHEAD_TOKENS;
    let saved_tokens = copy_skill_tokens.saturating_sub(gateway_overhead_tokens);
    let savings_percent =
        ((saved_tokens.saturating_mul(100)) / copy_skill_tokens.max(1)).min(100) as u8;
    GatewaySavingsPreview {
        copy_skill_tokens,
        gateway_overhead_tokens,
        saved_tokens,
        savings_percent,
        skill_count,
    }
}

/// Builds a key-level JSON/TOML configuration patch pointing a platform's MCP config
/// at `pa mcp-gateway --root <r1> [--root <r2> ...]` for zero-file dynamic skill loading.
pub fn build_mcp_gateway_config_patch(
    adapter: &dyn PlatformAdapter,
    target_root: &Path,
    roots: &[PathBuf],
    mode: InjectionMode,
    pa_binary: Option<&str>,
) -> AdapterResult<DesiredConfigPatch> {
    if let Some(reason) = adapter.unsupported_reason(ComponentKind::McpServer) {
        return Err(AdapterError::Unavailable {
            id: MCP_GATEWAY_SERVER_ID.to_string(),
            reason: reason.to_string(),
        });
    }

    let Some((rel_path, format)) = adapter.config_target_for(target_root, ComponentKind::McpServer)
    else {
        return Err(AdapterError::Unavailable {
            id: MCP_GATEWAY_SERVER_ID.to_string(),
            reason: format!(
                "target `{}` does not support MCP config merging",
                adapter.target().as_str()
            ),
        });
    };

    let unique_roots: BTreeSet<String> = roots
        .iter()
        .map(|p| p.to_string_lossy().trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if unique_roots.is_empty() {
        return Err(AdapterError::Unavailable {
            id: MCP_GATEWAY_SERVER_ID.to_string(),
            reason: "at least one non-empty root directory is required for MCP gateway".to_string(),
        });
    }

    let command = pa_binary
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("pa");

    let mut args = vec!["mcp-gateway".to_string()];
    for root in &unique_roots {
        args.push("--root".to_string());
        args.push(root.clone());
    }

    let (key_path, serialized_value) = match format {
        ConfigFormat::Json => match adapter.target() {
            PlatformTarget::OpenCode => {
                let mut full_cmd = Vec::with_capacity(args.len() + 1);
                full_cmd.push(command.to_string());
                full_cmd.extend(args);
                let val = serde_json::json!({
                    "type": "local",
                    "command": full_cmd,
                    "enabled": true,
                });
                let serialized =
                    serde_json::to_string(&val).map_err(|err| AdapterError::Unavailable {
                        id: MCP_GATEWAY_SERVER_ID.to_string(),
                        reason: format!("failed serializing OpenCode MCP gateway JSON: {err}"),
                    })?;
                (
                    format!(
                        "/mcp/{}",
                        escape_json_pointer_segment(MCP_GATEWAY_SERVER_ID)
                    ),
                    serialized,
                )
            }
            PlatformTarget::Antigravity
            | PlatformTarget::ClaudeCode
            | PlatformTarget::Cursor
            | PlatformTarget::Codex => {
                let val = serde_json::json!({
                    "command": command,
                    "args": args,
                });
                let serialized =
                    serde_json::to_string(&val).map_err(|err| AdapterError::Unavailable {
                        id: MCP_GATEWAY_SERVER_ID.to_string(),
                        reason: format!("failed serializing MCP gateway JSON: {err}"),
                    })?;
                (
                    format!(
                        "/mcpServers/{}",
                        escape_json_pointer_segment(MCP_GATEWAY_SERVER_ID)
                    ),
                    serialized,
                )
            }
        },
        ConfigFormat::Toml => {
            let val = serde_json::json!({
                "command": command,
                "args": args,
            });
            let serialized = json_value_to_toml_value(&val, MCP_GATEWAY_SERVER_ID)?;
            (
                format!(
                    "mcp_servers.{}",
                    format_toml_key_segment(MCP_GATEWAY_SERVER_ID)
                ),
                serialized,
            )
        }
    };

    Ok(DesiredConfigPatch {
        component_id: MCP_GATEWAY_SERVER_ID.to_string(),
        source_id: "pa-gateway".to_string(),
        source_url: String::new(),
        commit_sha: String::new(),
        risk_tier: RiskTier::Tier2Runtime,
        mode,
        target_rel_path: to_posix_path(&rel_path),
        format,
        patches: vec![ConfigKeyPatch {
            key_path,
            serialized_value,
        }],
    })
}

/// Builds key-level JSON/TOML configuration patches for `McpServer` and `Hook` components
/// when the target platform supports config merging via [`PlatformAdapter::config_target_for`].
///
/// Returns `Ok(None)` for whole-file component kinds (`Skill`, `Rule`, `Agent`, `Command`).
pub fn collect_component_config_patch(
    adapter: &dyn PlatformAdapter,
    target_root: &Path,
    comp: &DiscoveredComponent,
    src_file: &Path,
    mode: InjectionMode,
) -> AdapterResult<Option<DesiredConfigPatch>> {
    if let Some(reason) = adapter.unsupported_reason(comp.kind) {
        return Err(AdapterError::Unavailable {
            id: comp.id.clone(),
            reason: reason.to_string(),
        });
    }

    let Some((rel_path, format)) = adapter.config_target_for(target_root, comp.kind) else {
        return Ok(None);
    };

    let meta = fs::symlink_metadata(src_file).map_err(|source| AdapterError::Io {
        path: src_file.to_path_buf(),
        source,
    })?;
    if meta.file_type().is_symlink() || !meta.file_type().is_file() {
        return Err(AdapterError::Unavailable {
            id: comp.id.clone(),
            reason: format!(
                "config patch source `{}` is a symlink or non-regular file",
                src_file.display()
            ),
        });
    }

    let raw = fs::read_to_string(src_file).map_err(|source| AdapterError::Io {
        path: src_file.to_path_buf(),
        source,
    })?;
    let ext = src_file
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase());

    let patches = match comp.kind {
        ComponentKind::McpServer => collect_mcp_patches(
            adapter.target(),
            format,
            &comp.id,
            src_file,
            ext.as_deref(),
            &raw,
        )?,
        ComponentKind::Hook => {
            collect_hook_patches(format, &comp.id, src_file, ext.as_deref(), &raw)?
        }
        _ => return Ok(None),
    };

    if patches.is_empty() {
        return Err(AdapterError::Unavailable {
            id: comp.id.clone(),
            reason: format!(
                "config source `{}` produced no mergeable key patches",
                src_file.display()
            ),
        });
    }

    Ok(Some(DesiredConfigPatch {
        component_id: comp.id.clone(),
        source_id: comp.source_id.clone(),
        source_url: comp
            .upstream
            .as_ref()
            .map(|u| u.url.clone())
            .unwrap_or_default(),
        commit_sha: String::new(),
        risk_tier: comp.risk_tier,
        mode,
        target_rel_path: to_posix_path(&rel_path),
        format,
        patches,
    }))
}

fn collect_mcp_patches(
    target: PlatformTarget,
    format: ConfigFormat,
    comp_id: &str,
    src_file: &Path,
    ext: Option<&str>,
    raw: &str,
) -> AdapterResult<Vec<ConfigKeyPatch>> {
    let slug = sanitize_component_slug(comp_id).ok_or_else(|| AdapterError::Unavailable {
        id: comp_id.to_string(),
        reason: format!("invalid MCP server slug `{comp_id}`"),
    })?;

    match ext {
        Some("json") | None => {
            let parsed: serde_json::Value =
                serde_json::from_str(raw).map_err(|err| AdapterError::Unavailable {
                    id: comp_id.to_string(),
                    reason: format!("invalid JSON in `{}`: {err}", src_file.display()),
                })?;
            let root_map = parsed
                .as_object()
                .ok_or_else(|| AdapterError::Unavailable {
                    id: comp_id.to_string(),
                    reason: format!("MCP JSON `{}` root must be an object", src_file.display()),
                })?;
            if root_map.is_empty() {
                return Err(AdapterError::Unavailable {
                    id: comp_id.to_string(),
                    reason: format!("MCP JSON `{}` is empty", src_file.display()),
                });
            }

            let servers: Vec<(String, serde_json::Value)> = if let Some(container) =
                ["mcpServers", "mcp", "mcp_servers"]
                    .iter()
                    .find_map(|key| root_map.get(*key))
            {
                let map = container
                    .as_object()
                    .ok_or_else(|| AdapterError::Unavailable {
                        id: comp_id.to_string(),
                        reason: format!(
                            "MCP container in `{}` must be a JSON object",
                            src_file.display()
                        ),
                    })?;
                if map.is_empty() {
                    return Err(AdapterError::Unavailable {
                        id: comp_id.to_string(),
                        reason: format!("MCP container in `{}` is empty", src_file.display()),
                    });
                }
                if let Some(exact) = map.get(&slug) {
                    vec![(slug.clone(), exact.clone())]
                } else {
                    let sorted: BTreeMap<&str, &serde_json::Value> =
                        map.iter().map(|(k, v)| (k.as_str(), v)).collect();
                    sorted
                        .into_iter()
                        .map(|(k, v)| (k.to_string(), v.clone()))
                        .collect()
                }
            } else {
                vec![(slug, parsed)]
            };

            let mut out = Vec::with_capacity(servers.len());
            for (server_id, server_val) in servers {
                let (key_path, serialized_value) = match format {
                    ConfigFormat::Json => {
                        let prefix = match target {
                            PlatformTarget::OpenCode => "/mcp",
                            PlatformTarget::Antigravity
                            | PlatformTarget::ClaudeCode
                            | PlatformTarget::Cursor
                            | PlatformTarget::Codex => "/mcpServers",
                        };
                        let key_path =
                            format!("{prefix}/{}", escape_json_pointer_segment(&server_id));
                        let serialized_value =
                            serde_json::to_string(&server_val).map_err(|err| {
                                AdapterError::Unavailable {
                                    id: comp_id.to_string(),
                                    reason: format!("failed serializing MCP JSON value: {err}"),
                                }
                            })?;
                        (key_path, serialized_value)
                    }
                    ConfigFormat::Toml => {
                        let key_path =
                            format!("mcp_servers.{}", format_toml_key_segment(&server_id));
                        let serialized_value = json_value_to_toml_value(&server_val, comp_id)?;
                        (key_path, serialized_value)
                    }
                };
                out.push(ConfigKeyPatch {
                    key_path,
                    serialized_value,
                });
            }
            Ok(out)
        }
        Some("toml") if format == ConfigFormat::Toml => {
            collect_toml_mcp_patches(&slug, comp_id, src_file, raw)
        }
        Some(other) => Err(AdapterError::Unavailable {
            id: comp_id.to_string(),
            reason: format!(
                "unsupported MCP config file extension `.{other}` for target `{}`",
                target.as_str()
            ),
        }),
    }
}

#[derive(Default)]
struct TomlServerAccumulator {
    root_lines: Vec<String>,
    subtable_lines: Vec<String>,
    inline_assignment: Option<String>,
}

enum TomlScanScope {
    Root,
    McpContainer,
    ServerRoot(String),
    ServerSubtable(String),
}

fn collect_toml_mcp_patches(
    slug: &str,
    comp_id: &str,
    src_file: &Path,
    raw: &str,
) -> AdapterResult<Vec<ConfigKeyPatch>> {
    let mut servers: BTreeMap<String, TomlServerAccumulator> = BTreeMap::new();
    let mut flat_lines: Vec<String> = Vec::new();
    let mut saw_mcp_scope = false;
    let mut scope = TomlScanScope::Root;
    let mut in_multiline_basic = false;
    let mut in_multiline_literal = false;

    for line in raw.lines() {
        let was_multiline = in_multiline_basic || in_multiline_literal;
        update_toml_multiline_state(line, &mut in_multiline_basic, &mut in_multiline_literal);
        if was_multiline {
            push_scoped_line(&scope, line, &mut servers, &mut flat_lines);
            continue;
        }

        let code = strip_toml_line_comment(line);
        let trimmed = code.trim();
        if trimmed.is_empty() {
            push_scoped_line(&scope, line, &mut servers, &mut flat_lines);
            continue;
        }

        let is_array_table = trimmed.starts_with("[[") && trimmed.ends_with("]]");
        let is_table = !is_array_table && trimmed.starts_with('[') && trimmed.ends_with(']');
        if is_array_table || is_table {
            let inner = if is_array_table {
                trimmed[2..trimmed.len() - 2].trim()
            } else {
                trimmed[1..trimmed.len() - 1].trim()
            };
            let Some(segments) = split_toml_key_segments(inner) else {
                return Err(AdapterError::Unavailable {
                    id: comp_id.to_string(),
                    reason: format!(
                        "invalid TOML table header `[{inner}]` in `{}`",
                        src_file.display()
                    ),
                });
            };
            if is_mcp_container_segment(&segments[0]) {
                saw_mcp_scope = true;
                if segments.len() == 1 {
                    if is_array_table {
                        return Err(AdapterError::Unavailable {
                            id: comp_id.to_string(),
                            reason: format!(
                                "invalid array-of-tables header `[[{inner}]]` in `{}`",
                                src_file.display()
                            ),
                        });
                    }
                    scope = TomlScanScope::McpContainer;
                } else if segments.len() == 2 && !is_array_table {
                    let server_id = segments[1].clone();
                    servers.entry(server_id.clone()).or_default();
                    scope = TomlScanScope::ServerRoot(server_id);
                } else {
                    let server_id = segments[1].clone();
                    let sub_path = format_toml_dotted_segments(&segments[2..]);
                    let rewritten = if is_array_table {
                        format!("[[{sub_path}]]")
                    } else {
                        format!("[{sub_path}]")
                    };
                    servers
                        .entry(server_id.clone())
                        .or_default()
                        .subtable_lines
                        .push(rewritten);
                    scope = TomlScanScope::ServerSubtable(server_id);
                }
                continue;
            } else if saw_mcp_scope {
                return Err(AdapterError::Unavailable {
                    id: comp_id.to_string(),
                    reason: format!(
                        "unsupported top-level TOML table `[{inner}]` alongside `[mcp_servers]` in `{}`",
                        src_file.display()
                    ),
                });
            } else {
                flat_lines.push(line.to_string());
                continue;
            }
        }

        match &scope {
            TomlScanScope::ServerRoot(id) => {
                servers
                    .entry(id.clone())
                    .or_default()
                    .root_lines
                    .push(line.to_string());
            }
            TomlScanScope::ServerSubtable(id) => {
                servers
                    .entry(id.clone())
                    .or_default()
                    .subtable_lines
                    .push(line.to_string());
            }
            TomlScanScope::McpContainer => {
                if let Some((lhs, rhs)) = split_toml_assignment(trimmed)
                    && let Some(segments) = split_toml_key_segments(lhs.trim())
                {
                    saw_mcp_scope = true;
                    let server_id = segments[0].clone();
                    let acc = servers.entry(server_id).or_default();
                    if segments.len() == 1 {
                        acc.inline_assignment = Some(rhs.trim().to_string());
                    } else {
                        let rest = format_toml_dotted_segments(&segments[1..]);
                        acc.root_lines.push(format!("{rest} = {}", rhs.trim()));
                    }
                    continue;
                }
                return Err(AdapterError::Unavailable {
                    id: comp_id.to_string(),
                    reason: format!("invalid TOML entry `{trimmed}` in `{}`", src_file.display()),
                });
            }
            TomlScanScope::Root => {
                if let Some((lhs, rhs)) = split_toml_assignment(trimmed)
                    && let Some(segments) = split_toml_key_segments(lhs.trim())
                    && is_mcp_container_segment(&segments[0])
                {
                    saw_mcp_scope = true;
                    if segments.len() == 2 {
                        servers
                            .entry(segments[1].clone())
                            .or_default()
                            .inline_assignment = Some(rhs.trim().to_string());
                        continue;
                    } else if segments.len() > 2 {
                        let rest = format_toml_dotted_segments(&segments[2..]);
                        servers
                            .entry(segments[1].clone())
                            .or_default()
                            .root_lines
                            .push(format!("{rest} = {}", rhs.trim()));
                        continue;
                    }
                }
                flat_lines.push(line.to_string());
            }
        }
    }

    let mut sections: Vec<(String, String)> = Vec::new();
    if saw_mcp_scope {
        for (server_id, acc) in servers {
            let body = if let Some(inline) = acc.inline_assignment
                && acc.root_lines.is_empty()
                && acc.subtable_lines.is_empty()
            {
                inline
            } else {
                let mut combined = acc.root_lines;
                combined.extend(acc.subtable_lines);
                let joined = combined.join("\n");
                if joined.trim().is_empty() {
                    "{}".to_string()
                } else {
                    format!("{joined}\n")
                }
            };
            sections.push((server_id, body));
        }
    } else {
        sections.push((slug.to_string(), raw.to_string()));
    }

    let mut out = Vec::with_capacity(sections.len());
    for (server_id, body) in sections {
        canonical_value_hash(ConfigFormat::Toml, &body).map_err(|err| {
            AdapterError::Unavailable {
                id: comp_id.to_string(),
                reason: format!("invalid TOML in `{}`: {err}", src_file.display()),
            }
        })?;
        out.push(ConfigKeyPatch {
            key_path: format!("mcp_servers.{}", format_toml_key_segment(&server_id)),
            serialized_value: body,
        });
    }
    Ok(out)
}

fn push_scoped_line(
    scope: &TomlScanScope,
    line: &str,
    servers: &mut BTreeMap<String, TomlServerAccumulator>,
    flat_lines: &mut Vec<String>,
) {
    match scope {
        TomlScanScope::ServerRoot(id) => {
            servers
                .entry(id.clone())
                .or_default()
                .root_lines
                .push(line.to_string());
        }
        TomlScanScope::ServerSubtable(id) => {
            servers
                .entry(id.clone())
                .or_default()
                .subtable_lines
                .push(line.to_string());
        }
        TomlScanScope::Root => flat_lines.push(line.to_string()),
        TomlScanScope::McpContainer => {}
    }
}

fn is_mcp_container_segment(seg: &str) -> bool {
    matches!(seg, "mcp_servers" | "mcpServers" | "mcp")
}

fn format_toml_dotted_segments(segments: &[String]) -> String {
    segments
        .iter()
        .map(|s| format_toml_key_segment(s))
        .collect::<Vec<_>>()
        .join(".")
}

fn split_toml_key_segments(raw_key: &str) -> Option<Vec<String>> {
    let trimmed = raw_key.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut segments = Vec::new();
    let mut chars = trimmed.chars().peekable();
    loop {
        while chars.peek().is_some_and(|c| c.is_whitespace()) {
            chars.next();
        }
        let seg = match chars.peek().copied() {
            Some('"') => {
                chars.next();
                let mut out = String::new();
                let mut closed = false;
                while let Some(ch) = chars.next() {
                    match ch {
                        '"' => {
                            closed = true;
                            break;
                        }
                        '\\' => match chars.next() {
                            Some('"') => out.push('"'),
                            Some('\\') => out.push('\\'),
                            Some('n') => out.push('\n'),
                            Some('r') => out.push('\r'),
                            Some('t') => out.push('\t'),
                            _ => return None,
                        },
                        other => out.push(other),
                    }
                }
                if !closed || out.is_empty() {
                    return None;
                }
                out
            }
            Some('\'') => {
                chars.next();
                let mut out = String::new();
                let mut closed = false;
                for ch in chars.by_ref() {
                    if ch == '\'' {
                        closed = true;
                        break;
                    }
                    out.push(ch);
                }
                if !closed || out.is_empty() {
                    return None;
                }
                out
            }
            Some(_) => {
                let mut out = String::new();
                while let Some(&ch) = chars.peek() {
                    if ch == '.' || ch.is_whitespace() {
                        break;
                    }
                    if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
                        out.push(ch);
                        chars.next();
                    } else {
                        return None;
                    }
                }
                if out.is_empty() {
                    return None;
                }
                out
            }
            None => return None,
        };
        segments.push(seg);
        while chars.peek().is_some_and(|c| c.is_whitespace()) {
            chars.next();
        }
        match chars.next() {
            None => break,
            Some('.') => continue,
            Some(_) => return None,
        }
    }
    Some(segments)
}

fn split_toml_assignment(line: &str) -> Option<(&str, &str)> {
    let mut in_double = false;
    let mut in_single = false;
    let mut escaped = false;
    for (idx, ch) in line.char_indices() {
        if in_double {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_double = false;
            }
            continue;
        }
        if in_single {
            if ch == '\'' {
                in_single = false;
            }
            continue;
        }
        match ch {
            '"' => in_double = true,
            '\'' => in_single = true,
            '=' => return Some((&line[..idx], &line[idx + 1..])),
            _ => {}
        }
    }
    None
}

fn strip_toml_line_comment(line: &str) -> &str {
    let mut in_double = false;
    let mut in_single = false;
    let mut escaped = false;
    for (idx, ch) in line.char_indices() {
        if in_double {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_double = false;
            }
            continue;
        }
        if in_single {
            if ch == '\'' {
                in_single = false;
            }
            continue;
        }
        match ch {
            '"' => in_double = true,
            '\'' => in_single = true,
            '#' => return &line[..idx],
            _ => {}
        }
    }
    line
}

fn update_toml_multiline_state(
    line: &str,
    in_multiline_basic: &mut bool,
    in_multiline_literal: &mut bool,
) {
    let bytes = line.as_bytes();
    let mut i = 0;
    let mut in_single_basic = false;
    let mut in_single_literal = false;
    let mut escaped = false;

    while i < bytes.len() {
        if *in_multiline_basic {
            if escaped {
                escaped = false;
                i += 1;
            } else if bytes[i] == b'\\' {
                escaped = true;
                i += 1;
            } else if bytes[i..].starts_with(b"\"\"\"") {
                *in_multiline_basic = false;
                i += 3;
            } else {
                i += 1;
            }
        } else if *in_multiline_literal {
            if bytes[i..].starts_with(b"'''") {
                *in_multiline_literal = false;
                i += 3;
            } else {
                i += 1;
            }
        } else if in_single_basic {
            if escaped {
                escaped = false;
                i += 1;
            } else if bytes[i] == b'\\' {
                escaped = true;
                i += 1;
            } else if bytes[i] == b'"' {
                in_single_basic = false;
                i += 1;
            } else {
                i += 1;
            }
        } else if in_single_literal {
            if bytes[i] == b'\'' {
                in_single_literal = false;
            }
            i += 1;
        } else if bytes[i] == b'#' {
            break;
        } else if bytes[i..].starts_with(b"\"\"\"") {
            *in_multiline_basic = true;
            i += 3;
        } else if bytes[i..].starts_with(b"'''") {
            *in_multiline_literal = true;
            i += 3;
        } else if bytes[i] == b'"' {
            in_single_basic = true;
            i += 1;
        } else if bytes[i] == b'\'' {
            in_single_literal = true;
            i += 1;
        } else {
            i += 1;
        }
    }
}

fn collect_hook_patches(
    format: ConfigFormat,
    comp_id: &str,
    src_file: &Path,
    ext: Option<&str>,
    raw: &str,
) -> AdapterResult<Vec<ConfigKeyPatch>> {
    if format != ConfigFormat::Json || (ext.is_some() && ext != Some("json")) {
        return Err(AdapterError::Unavailable {
            id: comp_id.to_string(),
            reason: format!(
                "hook config `{}` must be a `.json` file for key-level settings merge",
                src_file.display()
            ),
        });
    }

    let parsed: serde_json::Value =
        serde_json::from_str(raw).map_err(|err| AdapterError::Unavailable {
            id: comp_id.to_string(),
            reason: format!("invalid hook JSON in `{}`: {err}", src_file.display()),
        })?;
    let root_map = parsed
        .as_object()
        .ok_or_else(|| AdapterError::Unavailable {
            id: comp_id.to_string(),
            reason: format!("hook JSON `{}` root must be an object", src_file.display()),
        })?;
    if root_map.is_empty() {
        return Err(AdapterError::Unavailable {
            id: comp_id.to_string(),
            reason: format!("hook JSON `{}` is empty", src_file.display()),
        });
    }

    let event_map = if let Some(hooks_val) = root_map.get("hooks") {
        hooks_val
            .as_object()
            .ok_or_else(|| AdapterError::Unavailable {
                id: comp_id.to_string(),
                reason: format!(
                    "`hooks` field in `{}` must be a JSON object",
                    src_file.display()
                ),
            })?
    } else {
        root_map
    };

    if event_map.is_empty() {
        return Err(AdapterError::Unavailable {
            id: comp_id.to_string(),
            reason: format!("hook event map in `{}` is empty", src_file.display()),
        });
    }

    let sorted: BTreeMap<&str, &serde_json::Value> =
        event_map.iter().map(|(k, v)| (k.as_str(), v)).collect();
    let mut out = Vec::with_capacity(sorted.len());
    for (event, val) in sorted {
        let serialized_value =
            serde_json::to_string(val).map_err(|err| AdapterError::Unavailable {
                id: comp_id.to_string(),
                reason: format!("failed serializing hook JSON value: {err}"),
            })?;
        out.push(ConfigKeyPatch {
            key_path: format!("/hooks/{}", escape_json_pointer_segment(event)),
            serialized_value,
        });
    }
    Ok(out)
}

fn escape_json_pointer_segment(seg: &str) -> String {
    seg.replace('~', "~0").replace('/', "~1")
}

fn format_toml_key_segment(seg: &str) -> String {
    if !seg.is_empty()
        && seg
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        seg.to_string()
    } else {
        serde_json::to_string(seg).unwrap_or_else(|_| format!("\"{seg}\""))
    }
}

fn json_value_to_toml_value(val: &serde_json::Value, comp_id: &str) -> AdapterResult<String> {
    match val {
        serde_json::Value::Null => Err(AdapterError::Unavailable {
            id: comp_id.to_string(),
            reason: "TOML config values cannot be null".to_string(),
        }),
        serde_json::Value::Bool(b) => Ok(if *b { "true" } else { "false" }.to_string()),
        serde_json::Value::Number(n) => Ok(n.to_string()),
        serde_json::Value::String(s) => {
            serde_json::to_string(s).map_err(|err| AdapterError::Unavailable {
                id: comp_id.to_string(),
                reason: format!("failed encoding TOML string: {err}"),
            })
        }
        serde_json::Value::Array(items) => {
            let mut parts = Vec::with_capacity(items.len());
            for item in items {
                if item.is_null() {
                    continue;
                }
                parts.push(json_value_to_toml_value(item, comp_id)?);
            }
            Ok(format!("[{}]", parts.join(", ")))
        }
        serde_json::Value::Object(map) => {
            let sorted: BTreeMap<&str, &serde_json::Value> =
                map.iter().map(|(k, v)| (k.as_str(), v)).collect();
            let mut entries = Vec::with_capacity(sorted.len());
            for (k, v) in sorted {
                if v.is_null() {
                    continue;
                }
                let encoded_v = json_value_to_toml_value(v, comp_id)?;
                entries.push(format!("{} = {encoded_v}", format_toml_key_segment(k)));
            }
            Ok(format!("{{ {} }}", entries.join(", ")))
        }
    }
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
        assert_eq!(
            adapter_for(PlatformTarget::Cursor).skill_target_path(root, "rust-patterns"),
            PathBuf::from("/workspace/demo/.cursor/skills/rust-patterns/SKILL.md")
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
            // ClaudeCode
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
            // Codex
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
            // OpenCode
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
            // Cursor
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
    fn collects_config_patches_for_mcp_and_claude_hooks() {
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

        // Cursor JSON -> /mcpServers/context7
        let cursor_patch = collect_component_config_patch(
            adapter_for(PlatformTarget::Cursor).as_ref(),
            &target_root,
            &comp,
            &mcp_json,
            InjectionMode::TeamCommitted,
        )
        .expect("cursor patch")
        .expect("some patch");
        assert_eq!(cursor_patch.target_rel_path, ".cursor/mcp.json");
        assert_eq!(cursor_patch.format, ConfigFormat::Json);
        assert_eq!(cursor_patch.patches.len(), 1);
        assert_eq!(cursor_patch.patches[0].key_path, "/mcpServers/context7");

        // OpenCode JSON -> /mcp/context7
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
        assert_eq!(opencode_patch.patches[0].key_path, "/mcp/context7");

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

        // Claude Code Hook JSON -> /hooks/PreToolUse
        let hook_json = work.join("hooks/guard.json");
        write_file(
            &hook_json,
            r#"{"hooks":{"PreToolUse":[{"matcher":"Bash","hooks":[]}]}}"#,
        );
        let hook_comp = DiscoveredComponent {
            id: "hook:guard".to_string(),
            kind: ComponentKind::Hook,
            risk_tier: pa_core::RiskTier::Tier1Executable,
            relative_path: PathBuf::from("hooks/guard.json"),
            ..comp.clone()
        };
        let hook_patch = collect_component_config_patch(
            adapter_for(PlatformTarget::ClaudeCode).as_ref(),
            &target_root,
            &hook_comp,
            &hook_json,
            InjectionMode::TeamCommitted,
        )
        .expect("claude hook patch")
        .expect("some hook patch");
        assert_eq!(hook_patch.target_rel_path, ".claude/settings.json");
        assert_eq!(hook_patch.patches[0].key_path, "/hooks/PreToolUse");

        // Non-JSON hook rejected cleanly
        let hook_sh = work.join("hooks/guard.sh");
        write_file(&hook_sh, "#!/bin/sh\necho hi\n");
        let sh_err = collect_component_config_patch(
            adapter_for(PlatformTarget::ClaudeCode).as_ref(),
            &target_root,
            &hook_comp,
            &hook_sh,
            InjectionMode::TeamCommitted,
        )
        .expect_err("shell hook cannot merge into settings.json");
        assert!(matches!(sh_err, AdapterError::Unavailable { .. }));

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
    fn build_mcp_gateway_config_patch_covers_all_five_platforms_and_merges_safely() {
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
                "/mcp/plugin-agent-gateway",
            ),
            (
                PlatformTarget::OpenCode,
                &nested_opencode_root,
                ".opencode/opencode.json",
                ConfigFormat::Json,
                "/mcp/plugin-agent-gateway",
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
            assert!(
                canonical_value_hash(format, &patch.patches[0].serialized_value).is_ok(),
                "invalid canonical hash for {target:?}"
            );
        }

        // Empty roots rejected
        let err = build_mcp_gateway_config_patch(
            adapter_for(PlatformTarget::ClaudeCode).as_ref(),
            &target_root,
            &[],
            InjectionMode::TeamCommitted,
            None,
        )
        .unwrap_err();
        assert!(matches!(err, AdapterError::Unavailable { .. }));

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
            &BTreeMap::new(),
            &[],
            std::slice::from_ref(&claude_patch),
            false,
        )
        .expect("merge claude");
        assert!(report1.skipped_conflicts.is_empty());
        let merged_json = fs::read_to_string(&claude_mcp).unwrap();
        assert!(merged_json.contains("user-tool"));
        assert!(merged_json.contains(MCP_GATEWAY_SERVER_ID));
        assert!(merged_json.contains("mcp-gateway"));
        assert!(!target_root.join(".claude/skills").exists());

        // Manual edit to plugin-agent-gateway triggers conflict protection instead of overwrite
        let tampered = merged_json.replace("mcp-gateway", "manual-override");
        fs::write(&claude_mcp, &tampered).unwrap();
        let report2 = pa_core::apply_project_injection_with_patches(
            &target_root,
            &report1.updated_lockfile,
            &BTreeMap::new(),
            &[],
            std::slice::from_ref(&claude_patch),
            false,
        )
        .expect("conflict detection");
        assert!(!report2.skipped_conflicts.is_empty());
        assert!(
            fs::read_to_string(&claude_mcp)
                .unwrap()
                .contains("manual-override")
        );

        // Safe merge into existing Codex TOML config with sibling user MCP entry
        let codex_root = work.join("codex-project");
        let codex_cfg = codex_root.join(".codex/config.toml");
        write_file(
            &codex_cfg,
            "[mcp_servers.user_tool]\ncommand = \"uvx\"\nargs = [\"user-tool\"]\n",
        );
        let codex_patch = build_mcp_gateway_config_patch(
            adapter_for(PlatformTarget::Codex).as_ref(),
            &codex_root,
            &roots,
            InjectionMode::TeamCommitted,
            None,
        )
        .unwrap();
        let codex_report = pa_core::apply_project_injection_with_patches(
            &codex_root,
            &pa_core::ProjectLockfile::default(),
            &BTreeMap::new(),
            &[],
            std::slice::from_ref(&codex_patch),
            false,
        )
        .expect("merge codex");
        assert!(codex_report.skipped_conflicts.is_empty());
        let merged_toml = fs::read_to_string(&codex_cfg).unwrap();
        assert!(merged_toml.contains("user_tool"));
        assert!(merged_toml.contains(MCP_GATEWAY_SERVER_ID));
        assert!(merged_toml.contains("mcp-gateway"));
        assert!(!codex_root.join(".codex/skills").exists());

        let _ = fs::remove_dir_all(&work);
    }
}

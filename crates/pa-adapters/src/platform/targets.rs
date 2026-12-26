use std::fs;
use std::path::{Path, PathBuf};

use pa_core::{ComponentKind, ConfigFormat, PlatformTarget, validate_relative_path};

use super::{PlatformAdapter, SupportLevel, sanitize_component_slug};

/// Single data-driven layout & config specification shared across platform adapters,
/// `scanner.rs`, and `sniffer.rs` so directory and config path drift is impossible.
#[derive(Debug, Clone, Copy)]
pub struct PlatformSpec {
    pub target: PlatformTarget,
    pub skills_dir: &'static str,
    pub extra_scan_skill_dirs: &'static [&'static str],
    pub rules_dir: Option<&'static str>,
    pub rule_ext: &'static str,
    pub extra_scan_rule_dirs: &'static [&'static str],
    pub agents_dir: Option<&'static str>,
    pub commands_dir: Option<&'static str>,
    pub hooks_scan_dirs: &'static [&'static str],
    /// MCP configuration file paths checked in precedence order.
    pub mcp_config_paths: &'static [&'static str],
    /// Default MCP configuration path emitted when no existing file is present.
    pub default_mcp_config: &'static str,
    pub mcp_config_format: ConfigFormat,
    /// JSON pointer prefix (without leading slash), or a TOML table name.
    pub mcp_json_container_key: &'static str,
    /// Hook configuration file paths scanned for non-empty `hooks` objects.
    pub hook_config_paths: &'static [&'static str],
    pub default_hook_config: Option<&'static str>,
}

impl PlatformSpec {
    /// Resolves the MCP config target path `(rel_path, format)`, preferring the first
    /// existing non-symlink regular file in `self.mcp_config_paths` and falling back
    /// to `self.default_mcp_config`.
    pub fn resolve_mcp_config_target(&self, target_root: &Path) -> (PathBuf, ConfigFormat) {
        if !target_root.as_os_str().is_empty()
            && let Ok(root_meta) = fs::symlink_metadata(target_root)
            && !root_meta.file_type().is_symlink()
            && root_meta.is_dir()
        {
            for rel in self.mcp_config_paths {
                if let Ok(full) = validate_relative_path(target_root, rel)
                    && fs::symlink_metadata(&full)
                        .is_ok_and(|m| !m.file_type().is_symlink() && m.is_file())
                {
                    return (PathBuf::from(rel), self.mcp_config_format);
                }
            }
        }
        (
            PathBuf::from(self.default_mcp_config),
            self.mcp_config_format,
        )
    }

    pub fn whole_file_target_path(
        &self,
        target_root: &Path,
        kind: ComponentKind,
        component_id: &str,
    ) -> Option<PathBuf> {
        let slug = sanitize_component_slug(component_id)?;
        match kind {
            ComponentKind::Skill => Some(
                target_root
                    .join(self.skills_dir)
                    .join(slug)
                    .join("SKILL.md"),
            ),
            ComponentKind::Rule => self.rules_dir.map(|dir| {
                target_root
                    .join(dir)
                    .join(format!("{slug}{}", self.rule_ext))
            }),
            ComponentKind::Agent => self
                .agents_dir
                .map(|dir| target_root.join(dir).join(format!("{slug}.md"))),
            ComponentKind::Command => self
                .commands_dir
                .map(|dir| target_root.join(dir).join(format!("{slug}.md"))),
            ComponentKind::Hook | ComponentKind::McpServer => None,
        }
    }

    pub fn capability_level(&self, kind: ComponentKind) -> SupportLevel {
        match (self.target, kind) {
            (_, ComponentKind::Skill) => SupportLevel::Full,
            (_, ComponentKind::Rule) if self.rules_dir.is_some() => SupportLevel::Full,
            (_, ComponentKind::Agent) if self.agents_dir.is_some() => SupportLevel::Full,
            (_, ComponentKind::Command) if self.commands_dir.is_some() => SupportLevel::Full,
            (PlatformTarget::Antigravity, ComponentKind::McpServer) => SupportLevel::Partial {
                degradation: "key-merged into .agents/mcp_config.json",
                warning: "Antigravity MCP servers are merged under /mcpServers/<id> in .agents/mcp_config.json; existing user keys are preserved.",
            },
            (PlatformTarget::ClaudeCode, ComponentKind::McpServer) => SupportLevel::Partial {
                degradation: "key-merged into .mcp.json",
                warning: "Claude Code MCP servers are merged under /mcpServers/<id> in .mcp.json; existing user keys are preserved.",
            },
            (PlatformTarget::ClaudeCode, ComponentKind::Hook) => SupportLevel::Partial {
                degradation: "key-merged into .claude/settings.json",
                warning: "Claude Code hooks are merged under /hooks/<event> in .claude/settings.json; existing user hooks are preserved.",
            },
            (PlatformTarget::Codex, ComponentKind::McpServer) => SupportLevel::Partial {
                degradation: "key-merged into .codex/config.toml",
                warning: "Codex MCP servers are merged under mcp_servers.<id> in .codex/config.toml; existing user keys are preserved.",
            },
            (PlatformTarget::OpenCode, ComponentKind::McpServer) => SupportLevel::Partial {
                degradation: "key-merged into opencode.json",
                warning: "OpenCode MCP servers are merged under /mcp/servers/<id> in opencode.json (or .opencode/opencode.json when already present); existing user keys are preserved.",
            },
            (PlatformTarget::Cursor, ComponentKind::McpServer) => SupportLevel::Partial {
                degradation: "key-merged into .cursor/mcp.json",
                warning: "Cursor MCP servers are merged under /mcpServers/<id> in .cursor/mcp.json; existing user keys are preserved.",
            },
            (PlatformTarget::Antigravity, ComponentKind::Command) => SupportLevel::Incompatible {
                reason: "Commands are not supported as standalone files on Antigravity.",
            },
            (PlatformTarget::Antigravity, ComponentKind::Hook) => SupportLevel::Incompatible {
                reason: "Hooks are not supported on Antigravity.",
            },
            (PlatformTarget::Codex, ComponentKind::Agent) => SupportLevel::Incompatible {
                reason: "Custom agent files are not supported on Codex.",
            },
            (PlatformTarget::Codex, ComponentKind::Command) => SupportLevel::Incompatible {
                reason: "Commands are not supported on Codex.",
            },
            (PlatformTarget::Codex, ComponentKind::Hook) => SupportLevel::Incompatible {
                reason: "Hooks are not supported on Codex.",
            },
            (PlatformTarget::OpenCode, ComponentKind::Hook) => SupportLevel::Incompatible {
                reason: "OpenCode uses JS/TS files under .opencode/plugins/ rather than JSON hook configs",
            },
            (PlatformTarget::Cursor, ComponentKind::Agent) => SupportLevel::Incompatible {
                reason: "Custom agent files are not supported on Cursor.",
            },
            (PlatformTarget::Cursor, ComponentKind::Command) => SupportLevel::Incompatible {
                reason: "Standalone command files are not supported on Cursor.",
            },
            (PlatformTarget::Cursor, ComponentKind::Hook) => SupportLevel::Incompatible {
                reason: "Hooks are not supported on Cursor.",
            },
            _ => SupportLevel::Incompatible {
                reason: "Component kind is not supported on this platform.",
            },
        }
    }
}

pub const ALL_PLATFORM_SPECS: [PlatformSpec; 5] = [
    PlatformSpec {
        target: PlatformTarget::Antigravity,
        skills_dir: ".agents/skills",
        extra_scan_skill_dirs: &[],
        rules_dir: Some(".agents/rules"),
        rule_ext: ".md",
        extra_scan_rule_dirs: &[],
        agents_dir: Some(".agents/agents"),
        commands_dir: None,
        hooks_scan_dirs: &[],
        mcp_config_paths: &[".agents/mcp_config.json"],
        default_mcp_config: ".agents/mcp_config.json",
        mcp_config_format: ConfigFormat::Json,
        mcp_json_container_key: "mcpServers",
        hook_config_paths: &[],
        default_hook_config: None,
    },
    PlatformSpec {
        target: PlatformTarget::ClaudeCode,
        skills_dir: ".claude/skills",
        extra_scan_skill_dirs: &[],
        rules_dir: Some(".claude/rules"),
        rule_ext: ".md",
        extra_scan_rule_dirs: &[],
        agents_dir: Some(".claude/agents"),
        commands_dir: Some(".claude/commands"),
        hooks_scan_dirs: &[".claude/hooks"],
        mcp_config_paths: &[".mcp.json", ".claude/.mcp.json"],
        default_mcp_config: ".mcp.json",
        mcp_config_format: ConfigFormat::Json,
        mcp_json_container_key: "mcpServers",
        hook_config_paths: &[".claude/settings.json", ".claude/settings.local.json"],
        default_hook_config: Some(".claude/settings.json"),
    },
    PlatformSpec {
        target: PlatformTarget::Codex,
        skills_dir: ".agents/skills",
        extra_scan_skill_dirs: &[".codex/skills"],
        rules_dir: Some(".agents/rules"),
        rule_ext: ".md",
        extra_scan_rule_dirs: &[".codex/rules"],
        agents_dir: None,
        commands_dir: None,
        hooks_scan_dirs: &[],
        mcp_config_paths: &[".codex/config.toml"],
        default_mcp_config: ".codex/config.toml",
        mcp_config_format: ConfigFormat::Toml,
        mcp_json_container_key: "mcp_servers",
        hook_config_paths: &[],
        default_hook_config: None,
    },
    PlatformSpec {
        target: PlatformTarget::OpenCode,
        skills_dir: ".opencode/skills",
        extra_scan_skill_dirs: &[],
        rules_dir: Some(".opencode/rules"),
        rule_ext: ".md",
        extra_scan_rule_dirs: &[],
        agents_dir: Some(".opencode/agents"),
        commands_dir: Some(".opencode/commands"),
        hooks_scan_dirs: &[".opencode/plugins"],
        mcp_config_paths: &[".opencode/opencode.json", "opencode.json"],
        default_mcp_config: "opencode.json",
        mcp_config_format: ConfigFormat::Json,
        mcp_json_container_key: "mcp/servers",
        hook_config_paths: &[],
        default_hook_config: None,
    },
    PlatformSpec {
        target: PlatformTarget::Cursor,
        skills_dir: ".cursor/skills",
        extra_scan_skill_dirs: &[],
        rules_dir: Some(".cursor/rules"),
        rule_ext: ".mdc",
        extra_scan_rule_dirs: &[],
        agents_dir: None,
        commands_dir: None,
        hooks_scan_dirs: &[],
        mcp_config_paths: &[".cursor/mcp.json"],
        default_mcp_config: ".cursor/mcp.json",
        mcp_config_format: ConfigFormat::Json,
        mcp_json_container_key: "mcpServers",
        hook_config_paths: &[],
        default_hook_config: None,
    },
];

pub const fn platform_spec(target: PlatformTarget) -> &'static PlatformSpec {
    match target {
        PlatformTarget::Antigravity => &ALL_PLATFORM_SPECS[0],
        PlatformTarget::ClaudeCode => &ALL_PLATFORM_SPECS[1],
        PlatformTarget::Codex => &ALL_PLATFORM_SPECS[2],
        PlatformTarget::OpenCode => &ALL_PLATFORM_SPECS[3],
        PlatformTarget::Cursor => &ALL_PLATFORM_SPECS[4],
    }
}

macro_rules! impl_spec_adapter {
    ($name:ident, $target:expr) => {
        #[derive(Debug, Default, Clone, Copy)]
        pub struct $name;

        impl PlatformAdapter for $name {
            fn target(&self) -> PlatformTarget {
                $target
            }

            fn project_skills_rel_dir(&self) -> &'static str {
                platform_spec($target).skills_dir
            }

            fn target_path_for(
                &self,
                target_root: &Path,
                kind: ComponentKind,
                component_id: &str,
            ) -> Option<PathBuf> {
                platform_spec($target).whole_file_target_path(target_root, kind, component_id)
            }

            fn capability_level(&self, kind: ComponentKind) -> SupportLevel {
                platform_spec($target).capability_level(kind)
            }

            fn config_target_for(
                &self,
                target_root: &Path,
                kind: ComponentKind,
            ) -> Option<(PathBuf, ConfigFormat)> {
                let spec = platform_spec($target);
                match kind {
                    ComponentKind::McpServer => Some(spec.resolve_mcp_config_target(target_root)),
                    ComponentKind::Hook => spec
                        .default_hook_config
                        .map(|p| (PathBuf::from(p), ConfigFormat::Json)),
                    _ => None,
                }
            }
        }
    };
}

impl_spec_adapter!(AntigravityAdapter, PlatformTarget::Antigravity);
impl_spec_adapter!(ClaudeCodeAdapter, PlatformTarget::ClaudeCode);
impl_spec_adapter!(CodexAdapter, PlatformTarget::Codex);
impl_spec_adapter!(OpenCodeAdapter, PlatformTarget::OpenCode);
impl_spec_adapter!(CursorAdapter, PlatformTarget::Cursor);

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

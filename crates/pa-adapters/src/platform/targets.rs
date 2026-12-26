use std::fs;
use std::path::{Path, PathBuf};

use pa_core::{ComponentKind, ConfigFormat, PlatformTarget, validate_relative_path};

use super::{PlatformAdapter, SupportLevel, sanitize_component_slug};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McpEntryTemplate {
    Standard,
    OpenCodeV2,
}

#[derive(Debug, Clone, Copy)]
struct Capabilities {
    skill: SupportLevel,
    rule: SupportLevel,
    agent: SupportLevel,
    command: SupportLevel,
    hook: SupportLevel,
    mcp_server: SupportLevel,
}

/// Single data-driven layout & config specification shared across platform adapters,
/// `scanner.rs`, and `sniffer.rs` so directory and config path drift is impossible.
#[derive(Debug, Clone, Copy)]
pub struct PlatformSpec {
    pub target: PlatformTarget,
    /// Package ID (e.g. codex-local), which may differ from the CLI target.
    pub id: &'static str,
    pub label: &'static str,
    pub hooks_strategy: &'static str,
    pub agent_plugins_schema_version: &'static str,
    pub native_validator: Option<&'static str>,
    pub mcp_entry_template: McpEntryTemplate,
    capabilities: Capabilities,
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
        match kind {
            ComponentKind::Skill => self.capabilities.skill,
            ComponentKind::Rule => self.capabilities.rule,
            ComponentKind::Agent => self.capabilities.agent,
            ComponentKind::Command => self.capabilities.command,
            ComponentKind::Hook => self.capabilities.hook,
            ComponentKind::McpServer => self.capabilities.mcp_server,
        }
    }
}

// Both arrays use the local order in the registry. Package-only profiles are
// still available to authoring tools through PACKAGE_SPECS_JSON.
pub const fn platform_spec(target: PlatformTarget) -> &'static PlatformSpec {
    &ALL_PLATFORM_SPECS[target as usize]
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

macro_rules! declare_adapters {
    ($(($variant:ident, $adapter:ident),)+) => {
        $(impl_spec_adapter!($adapter, PlatformTarget::$variant);)+

        pub fn adapter_for(target: PlatformTarget) -> Box<dyn PlatformAdapter> {
            match target {
                $(PlatformTarget::$variant => Box::new($adapter),)+
            }
        }
    };
}

include!(concat!(env!("OUT_DIR"), "/platforms.rs"));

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
mod tests;

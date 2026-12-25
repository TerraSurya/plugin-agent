//! Persistent XDG desktop configuration for `pa-cockpit`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use pa_core::{ComponentOrigin, InjectionMode, InjectionStrategy, PlatformTarget, ProviderKind};
use serde::{Deserialize, Serialize};

pub const CONFIG_SCHEMA_VERSION: u32 = 1;

/// Expands a leading `~` or `~/` using `$HOME`. Leaves all other paths unchanged.
pub fn expand_tilde(raw: &str) -> PathBuf {
    if raw == "~"
        && let Ok(home) = std::env::var("HOME")
        && !home.is_empty()
    {
        return PathBuf::from(home);
    }
    if let Some(rest) = raw.strip_prefix("~/")
        && let Ok(home) = std::env::var("HOME")
        && !home.is_empty()
    {
        return PathBuf::from(home).join(rest);
    }
    PathBuf::from(raw)
}

/// Resolves `$XDG_CONFIG_HOME/plugin-agent/cockpit.toml`, falling back to
/// `$HOME/.config/plugin-agent/cockpit.toml`.
pub fn default_config_path() -> Option<PathBuf> {
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME")
        && !xdg.trim().is_empty()
    {
        return Some(PathBuf::from(xdg).join("plugin-agent").join("cockpit.toml"));
    }
    if let Ok(home) = std::env::var("HOME")
        && !home.trim().is_empty()
    {
        return Some(
            PathBuf::from(home)
                .join(".config")
                .join("plugin-agent")
                .join("cockpit.toml"),
        );
    }
    None
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceConfig {
    pub id: String,
    pub provider: ProviderKind,
    pub location: String,
    pub git_ref: Option<String>,
    pub enabled: bool,
    pub pinned_sha: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersistedProject {
    pub name: String,
    pub pinned: bool,
    pub primary_folder: String,
    pub member_folders: Vec<String>,
    pub scope_glob: String,
    pub injection_mode: InjectionMode,
    #[serde(default)]
    pub injection_strategy: InjectionStrategy,
    pub target_platform: PlatformTarget,
    pub selected_ids: BTreeSet<String>,
    pub budget_limit: usize,
    #[serde(default)]
    pub overlay_hashes: BTreeMap<String, BTreeMap<String, String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StandaloneSkillRecord {
    pub id: String,
    pub source_id: String,
    pub origin: ComponentOrigin,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_path: Option<String>,
}

fn default_true() -> bool {
    true
}

fn default_platform() -> PlatformTarget {
    PlatformTarget::Antigravity
}

fn default_schema_version() -> u32 {
    CONFIG_SCHEMA_VERSION
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CockpitConfig {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub sources: Vec<SourceConfig>,
    #[serde(default)]
    pub projects: Vec<PersistedProject>,
    #[serde(default)]
    pub active_project_idx: usize,
    #[serde(default)]
    pub sidebar_collapsed: bool,
    #[serde(default = "default_true")]
    pub right_sidebar_open: bool,
    #[serde(default)]
    pub right_sidebar_expanded: bool,
    #[serde(default)]
    pub default_mode: InjectionMode,
    #[serde(default)]
    pub default_strategy: InjectionStrategy,
    #[serde(default = "default_platform")]
    pub default_platform: PlatformTarget,
    #[serde(default = "default_true")]
    pub prompt_tier1: bool,
    #[serde(default)]
    pub include_tier3: bool,
    #[serde(default = "default_true")]
    pub conflict_ask: bool,
    #[serde(default)]
    pub default_budget_limit: usize,
    #[serde(default = "default_true")]
    pub validate_skill_on_save: bool,
    #[serde(default = "default_true")]
    pub allow_sidebar_file_edits: bool,
    #[serde(default)]
    pub standalone_skills: Vec<StandaloneSkillRecord>,
}

/// Loads and parses a `CockpitConfig` from disk.
/// Returns `Ok(None)` when the file does not exist, and `Err` on I/O or TOML parse errors
/// so callers can avoid silently overwriting a corrupted configuration file.
pub fn load_config_checked(path: &Path) -> Result<Option<CockpitConfig>, String> {
    let content = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(format!("{}: {err}", path.display())),
    };
    let parsed = toml::from_str(&content).map_err(|err| format!("{}: {err}", path.display()))?;
    Ok(Some(parsed))
}

/// Loads and parses a `CockpitConfig` from disk, returning `None` if missing or invalid.
#[cfg(test)]
pub fn load_config(path: &Path) -> Option<CockpitConfig> {
    load_config_checked(path).ok().flatten()
}

/// Atomically writes `cfg` as pretty TOML (`<file>.<pid>.tmp` then rename into `path`).
pub fn save_config(path: &Path, cfg: &CockpitConfig) -> io::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }

    let encoded = toml::to_string_pretty(cfg)
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;

    let tmp_name = format!(
        "{}.{}.tmp",
        path.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| String::from("cockpit.toml")),
        std::process::id()
    );
    let tmp_path = path.with_file_name(tmp_name);
    if let Err(err) = fs::write(&tmp_path, encoded) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }
    if let Err(err) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }
    Ok(())
}

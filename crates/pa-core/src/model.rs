use std::collections::BTreeMap;
use std::fmt;
use std::path::PathBuf;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// Supported AI coding platforms targeted by Plugin Agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlatformTarget {
    Antigravity,
    ClaudeCode,
    Codex,
    OpenCode,
    Cursor,
}

impl PlatformTarget {
    pub const ALL: [Self; 5] = [
        Self::Antigravity,
        Self::ClaudeCode,
        Self::Codex,
        Self::OpenCode,
        Self::Cursor,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Antigravity => "antigravity",
            Self::ClaudeCode => "claude-code",
            Self::Codex => "codex",
            Self::OpenCode => "opencode",
            Self::Cursor => "cursor",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Antigravity => "Antigravity",
            Self::ClaudeCode => "Claude Code",
            Self::Codex => "Codex",
            Self::OpenCode => "OpenCode",
            Self::Cursor => "Cursor",
        }
    }
}

impl fmt::Display for PlatformTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for PlatformTarget {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "antigravity" => Ok(Self::Antigravity),
            "claude-code" => Ok(Self::ClaudeCode),
            "codex" => Ok(Self::Codex),
            "opencode" => Ok(Self::OpenCode),
            "cursor" => Ok(Self::Cursor),
            other => Err(format!("unknown platform target `{other}`")),
        }
    }
}

/// Unbundled component categories managed per-project or inside plugins.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ComponentKind {
    Skill,
    Rule,
    Agent,
    Command,
    Hook,
    McpServer,
}

/// Security & execution risk tier (Discussion #37 ADR).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
#[serde(rename_all = "kebab-case")]
pub enum RiskTier {
    /// Declarative text (`SKILL.md`, `rules/*.md`, `agents/*.md`).
    #[default]
    Tier0Declarative,
    /// Executable local scripts, hooks, or commands requiring explicit approval.
    Tier1Executable,
    /// Persistent external runtime / MCP server requiring isolated runtime dir + env allowlist.
    Tier2Runtime,
}

/// Whether injected files are tracked in the project's Git repo or kept local-only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum InjectionMode {
    /// Written to `.plugin-agent/manifest.toml` + `lock.json` and committed for the team.
    #[default]
    TeamCommitted,
    /// Stored in local XDG SQLite state and excluded via `.git/info/exclude`.
    LocalOverlay,
}

/// Physical file emission strategy (Discussion #36 ADR).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum InjectionStrategy {
    /// Compiled copy safe for sandboxes, containers, and CI.
    #[default]
    ManagedCopy,
    /// Opportunistic copy-on-write reflink (Btrfs/XFS/APFS) falling back to `ManagedCopy`.
    Reflink,
    /// Opt-in symlink for live local editing.
    Symlink,
    /// Reserved for v0.3.0 zero-file dynamic MCP gateway loading.
    McpGateway,
}

/// Upstream provider kind (`SourceProvider` implementations live in `pa-adapters`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProviderKind {
    Git,
    Local,
    Npm,
    Pypi,
    Cargo,
    Homebrew,
    ReleaseAsset,
    RemoteHttp,
}

/// Multi-folder project workspace definition (1 Primary Folder + Member Folders).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectWorkspace {
    pub name: String,
    pub primary_folder: PathBuf,
    #[serde(default)]
    pub member_folders: Vec<PathBuf>,
    #[serde(default)]
    pub mode: InjectionMode,
    #[serde(default)]
    pub strategy: InjectionStrategy,
}

/// Upstream source declaration inside `.plugin-agent/manifest.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpstreamSpec {
    pub id: String,
    pub provider: ProviderKind,
    pub url: String,
    /// Branch, tag, or commit ref desired in manifest (exact SHA is pinned in `lock.json`).
    pub git_ref: Option<String>,
    /// Optional invocation runner for package-backed sources (`npx`, `uvx`, `brew`, `cargo`, `pipx`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runner: Option<String>,
    pub risk_tier: RiskTier,
    pub license: Option<String>,
}

/// Origin tracking for cherry-picked or extracted components (Issue #82).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum ComponentOrigin {
    /// Pinned reference to an upstream source/plugin commit (default).
    PinnedUpstream {
        source_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        plugin_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        commit_sha: Option<String>,
    },
    /// Explicitly detached independent local copy forked from an upstream reference.
    DetachedLocal {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        forked_from: Option<String>,
    },
}

/// Returns a UTF-8 char-boundary-safe prefix of `s` containing at most `max_chars` characters.
pub fn truncate_prefix(s: &str, max_chars: usize) -> &str {
    s.char_indices()
        .nth(max_chars)
        .map_or(s, |(idx, _)| &s[..idx])
}

impl ComponentOrigin {
    pub fn is_pinned(&self) -> bool {
        matches!(self, Self::PinnedUpstream { .. })
    }

    pub fn is_detached(&self) -> bool {
        matches!(self, Self::DetachedLocal { .. })
    }

    /// Converts a pinned upstream reference into a detached local copy while
    /// preserving provenance in `forked_from`.
    pub fn detach(&self, component_id: &str) -> Self {
        match self {
            Self::PinnedUpstream {
                source_id,
                plugin_id,
                commit_sha,
            } => {
                let mut label = if let Some(pid) = plugin_id.as_deref() {
                    format!("{source_id}/{pid}:{component_id}")
                } else {
                    format!("{source_id}:{component_id}")
                };
                if let Some(sha) = commit_sha.as_deref() {
                    let short = truncate_prefix(sha, 7);
                    label.push('@');
                    label.push_str(short);
                }
                Self::DetachedLocal {
                    forked_from: Some(label),
                }
            }
            Self::DetachedLocal { .. } => self.clone(),
        }
    }
}

/// Desired component injection entry inside `.plugin-agent/manifest.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComponentSelection {
    pub id: String,
    pub source_id: String,
    pub kind: ComponentKind,
    #[serde(default)]
    pub mode: InjectionMode,
    /// Optional glob scopes restricting when the component activates across member folders.
    #[serde(default)]
    pub paths: Vec<String>,
    /// Optional provenance distinguishing pinned upstream references from detached local copies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<ComponentOrigin>,
}

/// Layer 1 team-committed desired state (`.plugin-agent/manifest.toml`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ProjectManifest {
    pub schema_version: u32,
    #[serde(default)]
    pub token_budget: Option<usize>,
    #[serde(default)]
    pub upstreams: Vec<UpstreamSpec>,
    #[serde(default)]
    pub components: Vec<ComponentSelection>,
}

/// Ownership record for a single key path merged into a shared config file.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct OwnedKeyEntry {
    pub key_path: String,
    pub value_hash: String,
}

/// Resolved & pinned artifact record inside `.plugin-agent/lock.json`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct LockEntry {
    pub component_id: String,
    pub source_id: String,
    pub source_url: String,
    pub commit_sha: Option<String>,
    pub content_hash: String,
    pub risk_tier: RiskTier,
    #[serde(default)]
    pub emitted_files: BTreeMap<String, String>,
    /// Key-level ownership map for merged JSON/TOML config files (`target_rel_path -> owned keys`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub owned_config_keys: BTreeMap<String, Vec<OwnedKeyEntry>>,
    /// Optional provenance distinguishing pinned upstream references from detached local copies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<ComponentOrigin>,
}

/// Layer 2 team-committed lockfile (`.plugin-agent/lock.json`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ProjectLockfile {
    pub schema_version: u32,
    #[serde(default)]
    pub entries: BTreeMap<String, LockEntry>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_toml_roundtrip() {
        let manifest = ProjectManifest {
            schema_version: 1,
            token_budget: Some(4000),
            upstreams: vec![UpstreamSpec {
                id: "ecc".into(),
                provider: ProviderKind::Git,
                url: "https://github.com/affaan-m/everything-claude-code".into(),
                git_ref: Some("main".into()),
                runner: None,
                risk_tier: RiskTier::Tier0Declarative,
                license: Some("MIT".into()),
            }],
            components: vec![ComponentSelection {
                id: "rust-patterns".into(),
                source_id: "ecc".into(),
                kind: ComponentKind::Skill,
                mode: InjectionMode::LocalOverlay,
                paths: vec!["crates/**".into()],
                origin: Some(ComponentOrigin::PinnedUpstream {
                    source_id: "ecc".into(),
                    plugin_id: Some("core-pack".into()),
                    commit_sha: Some("a1b2c3d4e5f6".into()),
                }),
            }],
        };

        let encoded = toml::to_string_pretty(&manifest).expect("serialize manifest");
        let decoded: ProjectManifest = toml::from_str(&encoded).expect("deserialize manifest");
        assert_eq!(decoded, manifest);
    }

    #[test]
    fn lockfile_json_roundtrip() {
        let mut entries = BTreeMap::new();
        entries.insert(
            "rust-patterns".into(),
            LockEntry {
                component_id: "rust-patterns".into(),
                source_id: "ecc".into(),
                source_url: "https://github.com/affaan-m/everything-claude-code".into(),
                commit_sha: Some("a1b2c3d4".into()),
                content_hash: "deadbeef".into(),
                risk_tier: RiskTier::Tier0Declarative,
                emitted_files: BTreeMap::from([(
                    ".agents/skills/rust-patterns/SKILL.md".into(),
                    "deadbeef".into(),
                )]),
                owned_config_keys: BTreeMap::new(),
                origin: Some(ComponentOrigin::DetachedLocal {
                    forked_from: Some("ecc/core-pack:rust-patterns@a1b2c3d".into()),
                }),
            },
        );

        let lock = ProjectLockfile {
            schema_version: 1,
            entries,
        };
        let encoded = serde_json::to_string_pretty(&lock).expect("serialize lockfile");
        let decoded: ProjectLockfile =
            serde_json::from_str(&encoded).expect("deserialize lockfile");
        assert_eq!(decoded, lock);
    }

    #[test]
    fn component_origin_detach_preserves_provenance() {
        let pinned = ComponentOrigin::PinnedUpstream {
            source_id: "ecc".into(),
            plugin_id: Some("big-plugin".into()),
            commit_sha: Some("1234567890abcdef".into()),
        };
        assert!(pinned.is_pinned());
        assert!(!pinned.is_detached());

        let detached = pinned.detach("review-skill");
        assert!(detached.is_detached());
        assert_eq!(
            detached,
            ComponentOrigin::DetachedLocal {
                forked_from: Some("ecc/big-plugin:review-skill@1234567".into()),
            }
        );
        // Detaching again is idempotent
        assert_eq!(detached.detach("review-skill"), detached);
    }

    #[test]
    fn truncate_prefix_and_detach_handle_multibyte_utf8_safely() {
        assert_eq!(truncate_prefix("abcdefghi", 7), "abcdefg");
        assert_eq!(truncate_prefix("café-版本-123456", 7), "café-版本");
        assert_eq!(truncate_prefix("short", 7), "short");

        let pinned = ComponentOrigin::PinnedUpstream {
            source_id: "src".into(),
            plugin_id: None,
            commit_sha: Some("café-版本-123456".into()),
        };
        assert_eq!(
            pinned.detach("my-skill"),
            ComponentOrigin::DetachedLocal {
                forked_from: Some("src:my-skill@café-版本".into()),
            }
        );
    }

    #[test]
    fn homebrew_provider_and_runner_manifest_roundtrip() {
        let manifest = ProjectManifest {
            schema_version: 1,
            token_budget: None,
            upstreams: vec![UpstreamSpec {
                id: "ripgrep-mcp".into(),
                provider: ProviderKind::Homebrew,
                url: "homebrew/core/ripgrep".into(),
                git_ref: Some("14.1.1".into()),
                runner: Some("brew".into()),
                risk_tier: RiskTier::Tier2Runtime,
                license: Some("MIT".into()),
            }],
            components: Vec::new(),
        };
        let encoded = toml::to_string_pretty(&manifest).expect("serialize homebrew manifest");
        assert!(encoded.contains("provider = \"homebrew\""));
        assert!(encoded.contains("runner = \"brew\""));
        let decoded: ProjectManifest =
            toml::from_str(&encoded).expect("deserialize homebrew manifest");
        assert_eq!(decoded, manifest);
    }
}

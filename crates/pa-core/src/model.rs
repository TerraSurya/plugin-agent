use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// Supported AI coding platforms targeted by Plugin Agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlatformTarget {
    Antigravity,
    ClaudeCode,
    Codex,
    OpenCode,
}

impl PlatformTarget {
    pub const ALL: [Self; 4] = [
        Self::Antigravity,
        Self::ClaudeCode,
        Self::Codex,
        Self::OpenCode,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Antigravity => "antigravity",
            Self::ClaudeCode => "claude-code",
            Self::Codex => "codex",
            Self::OpenCode => "opencode",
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RiskTier {
    /// Declarative text (`SKILL.md`, `rules/*.md`, `agents/*.md`).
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
    pub risk_tier: RiskTier,
    pub license: Option<String>,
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

/// Resolved & pinned artifact record inside `.plugin-agent/lock.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LockEntry {
    pub component_id: String,
    pub source_id: String,
    pub source_url: String,
    pub commit_sha: Option<String>,
    pub content_hash: String,
    pub risk_tier: RiskTier,
    #[serde(default)]
    pub emitted_files: BTreeMap<String, String>,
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
                risk_tier: RiskTier::Tier0Declarative,
                license: Some("MIT".into()),
            }],
            components: vec![ComponentSelection {
                id: "rust-patterns".into(),
                source_id: "ecc".into(),
                kind: ComponentKind::Skill,
                mode: InjectionMode::LocalOverlay,
                paths: vec!["crates/**".into()],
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
}

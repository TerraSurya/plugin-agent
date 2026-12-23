//! Platform target adapters (`Antigravity`, `Claude Code`, `Codex`, `OpenCode`)
//! and upstream component source providers (`LocalPlugins`, `EccUpstream`).

pub mod ecc;
pub mod local;
pub mod platform;
pub mod source;

pub use ecc::{DEFAULT_ECC_REPO_URL, EccUpstreamSource};
pub use local::LocalPluginsSource;
pub use platform::{
    AntigravityAdapter, ClaudeCodeAdapter, CodexAdapter, OpenCodeAdapter, PlatformAdapter,
    adapter_for,
};
pub use source::{AdapterError, AdapterResult, DiscoveredComponent, SourceProvider};

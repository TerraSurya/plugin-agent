use std::path::PathBuf;

use pa_core::{ComponentKind, ProviderKind, RiskTier};
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AdapterError {
    #[error("source `{id}` is unavailable: {reason}")]
    Unavailable { id: String, reason: String },

    #[error("invalid source id `{0}` (must match lowercase ASCII, digits, `-`, or `_`)")]
    InvalidSourceId(String),

    #[error("git command failed (`{command}`): {stderr}")]
    GitCommand { command: String, stderr: String },

    #[error("I/O error at `{path}`: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error(transparent)]
    Core(#[from] pa_core::CoreError),
}

pub type AdapterResult<T> = Result<T, AdapterError>;

/// Indexed descriptor for a single component discovered from an upstream source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveredComponent {
    pub id: String,
    pub source_id: String,
    pub kind: ComponentKind,
    pub risk_tier: RiskTier,
    pub description: String,
    pub relative_path: PathBuf,
    pub content_hash: String,
    pub estimated_tokens: usize,
    /// Explicit (`depends_on`) and detected cross-skill references for graph preview.
    #[serde(default)]
    pub references: Vec<String>,
}

/// Trait implemented by upstream component providers (`GitSource`, `LocalPathSource`, etc.).
pub trait SourceProvider: Send + Sync {
    fn source_id(&self) -> &str;
    fn provider_kind(&self) -> ProviderKind;
    fn discover(&self) -> AdapterResult<Vec<DiscoveredComponent>>;
}

use std::path::PathBuf;

use pa_core::ProviderKind;

use crate::local::LocalPluginsSource;
use crate::source::{AdapterError, AdapterResult, DiscoveredComponent, SourceProvider};

pub const DEFAULT_ECC_REPO_URL: &str = "https://github.com/affaan-m/everything-claude-code";

/// Upstream adapter descriptor for Everything Claude Code (ECC).
///
/// Full shallow git fetch & SHA/hash indexing will be implemented in Issue #41.
/// When pointed at an already-cloned local cache directory, `discover()` scans
/// its `SKILL.md` entries via [`LocalPluginsSource`].
#[derive(Debug, Clone)]
pub struct EccUpstreamSource {
    id: String,
    repo_url: String,
    git_ref: String,
    cache_dir: Option<PathBuf>,
}

impl EccUpstreamSource {
    pub fn new(repo_url: impl Into<String>, git_ref: impl Into<String>) -> Self {
        Self {
            id: "ecc".into(),
            repo_url: repo_url.into(),
            git_ref: git_ref.into(),
            cache_dir: None,
        }
    }

    pub fn with_cache_dir(mut self, path: impl Into<PathBuf>) -> Self {
        self.cache_dir = Some(path.into());
        self
    }

    pub fn repo_url(&self) -> &str {
        &self.repo_url
    }

    pub fn git_ref(&self) -> &str {
        &self.git_ref
    }
}

impl Default for EccUpstreamSource {
    fn default() -> Self {
        Self::new(DEFAULT_ECC_REPO_URL, "main")
    }
}

impl SourceProvider for EccUpstreamSource {
    fn source_id(&self) -> &str {
        &self.id
    }

    fn provider_kind(&self) -> ProviderKind {
        ProviderKind::Git
    }

    fn discover(&self) -> AdapterResult<Vec<DiscoveredComponent>> {
        let Some(cache_dir) = &self.cache_dir else {
            return Err(AdapterError::Unavailable {
                id: self.id.clone(),
                reason: "ECC git cache not fetched yet (implemented in Issue #41)".into(),
            });
        };
        LocalPluginsSource::new(self.id.clone(), cache_dir.clone()).discover()
    }
}

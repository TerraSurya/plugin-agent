use std::path::PathBuf;

use pa_core::ProviderKind;

use crate::git::{GitSource, UpstreamIndex, index_upstream_tree, resolve_head_sha};
use crate::source::{AdapterError, AdapterResult, DiscoveredComponent, SourceProvider};

pub const DEFAULT_ECC_REPO_URL: &str = "https://github.com/affaan-m/everything-claude-code";

/// Read-only upstream adapter for Everything Claude Code (ECC).
///
/// Supports shallow Git clone/fetch into `$XDG_CACHE_HOME/plugin-agent/sources/ecc`
/// (zero Node/npm dependency) as well as offline indexing against an explicit `cache_dir`.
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

    /// Performs a shallow clone/fetch into the XDG cache root and returns the resolved commit SHA.
    pub fn fetch_to_xdg_cache(&self) -> AdapterResult<(GitSource, String)> {
        let git = GitSource::from_xdg(&self.id, &self.repo_url, &self.git_ref)?;
        let sha = git.fetch_shallow()?;
        Ok((git, sha))
    }

    /// Indexes all ECC skills, rules, agents, commands, and hooks with exact SHA and hashes.
    pub fn build_index(&self) -> AdapterResult<UpstreamIndex> {
        if let Some(cache_dir) = &self.cache_dir {
            let commit_sha = resolve_head_sha(cache_dir).ok();
            return index_upstream_tree(
                &self.id,
                &self.repo_url,
                &self.git_ref,
                commit_sha,
                cache_dir,
            );
        }
        let git = GitSource::from_xdg(&self.id, &self.repo_url, &self.git_ref)?;
        git.build_and_save_index()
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
        if let Some(cache_dir) = &self.cache_dir {
            if !cache_dir.exists() {
                return Err(AdapterError::Unavailable {
                    id: self.id.clone(),
                    reason: format!("ECC cache `{}` does not exist", cache_dir.display()),
                });
            }
            return Ok(self.build_index()?.components);
        }
        let git = GitSource::from_xdg(&self.id, &self.repo_url, &self.git_ref)?;
        git.discover()
    }
}

use std::fs;
use std::path::{Path, PathBuf};

use pa_core::{
    ComponentKind, ProviderKind, RiskTier, estimate_skill_tokens, parse_skill_markdown, sha256_hex,
};

use crate::source::{AdapterError, AdapterResult, DiscoveredComponent, SourceProvider};

/// Discovers `SKILL.md` components from a local directory tree (e.g. `plugins/`).
#[derive(Debug, Clone)]
pub struct LocalPluginsSource {
    id: String,
    root: PathBuf,
}

impl LocalPluginsSource {
    pub fn new(id: impl Into<String>, root: impl Into<PathBuf>) -> Self {
        Self {
            id: id.into(),
            root: root.into(),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn walk_dir(&self, dir: &Path, out: &mut Vec<DiscoveredComponent>) -> AdapterResult<()> {
        let entries = fs::read_dir(dir).map_err(|source| AdapterError::Io {
            path: dir.to_path_buf(),
            source,
        })?;

        let mut paths: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|entry| entry.path()))
            .collect();
        paths.sort();

        for path in paths {
            if path.is_dir() {
                if path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|name| {
                        name == ".git" || name == "target" || name == "node_modules"
                    })
                {
                    continue;
                }
                self.walk_dir(&path, out)?;
            } else if path.file_name().and_then(|n| n.to_str()) == Some("SKILL.md") {
                let raw = fs::read_to_string(&path).map_err(|source| AdapterError::Io {
                    path: path.clone(),
                    source,
                })?;
                if let Ok(doc) = parse_skill_markdown(&raw) {
                    let tokens = estimate_skill_tokens(&doc);
                    let rel = path.strip_prefix(&self.root).unwrap_or(&path).to_path_buf();
                    let has_scripts = path
                        .parent()
                        .is_some_and(|parent| parent.join("scripts").is_dir());
                    out.push(DiscoveredComponent {
                        id: doc.name,
                        source_id: self.id.clone(),
                        kind: ComponentKind::Skill,
                        risk_tier: if has_scripts {
                            RiskTier::Tier1Executable
                        } else {
                            RiskTier::Tier0Declarative
                        },
                        description: doc.description,
                        relative_path: rel,
                        content_hash: sha256_hex(raw.as_bytes()),
                        estimated_tokens: tokens.total_tokens,
                        references: doc.depends_on,
                    });
                }
            }
        }
        Ok(())
    }
}

impl SourceProvider for LocalPluginsSource {
    fn source_id(&self) -> &str {
        &self.id
    }

    fn provider_kind(&self) -> ProviderKind {
        ProviderKind::Local
    }

    fn discover(&self) -> AdapterResult<Vec<DiscoveredComponent>> {
        if !self.root.exists() {
            return Err(AdapterError::Unavailable {
                id: self.id.clone(),
                reason: format!("local root `{}` does not exist", self.root.display()),
            });
        }
        let mut found = Vec::new();
        self.walk_dir(&self.root, &mut found)?;
        Ok(found)
    }
}

use std::fs;
use std::path::{Path, PathBuf};

use pa_core::{
    ComponentKind, ProviderKind, RiskTier, estimate_skill_tokens, parse_skill_markdown, sha256_hex,
};

use crate::manifest::ParsedPluginMeta;
use crate::source::{AdapterError, AdapterResult, DiscoveredComponent, SourceProvider};

/// Discovers components from a local directory tree (e.g. `plugins/`).
/// Reads `plugin-source.json` when present (emitting declared `components[]` or attaching
/// plugin-level metadata to auto-discovered `SKILL.md` files), and falls back cleanly to
/// plain `SKILL.md` discovery when no `plugin-source.json` exists.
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

    fn walk_dir(
        &self,
        dir: &Path,
        inherited_meta: Option<&ParsedPluginMeta>,
        out: &mut Vec<DiscoveredComponent>,
    ) -> AdapterResult<()> {
        let descriptor = dir.join("plugin-source.json");
        let parsed_here = if fs::symlink_metadata(&descriptor)
            .is_ok_and(|m| !m.file_type().is_symlink() && m.is_file())
        {
            ParsedPluginMeta::load(&descriptor).ok()
        } else {
            None
        };

        if let Some(meta) = parsed_here.as_ref()
            && !meta.declared_components.is_empty()
        {
            let declared = meta.build_declared_components(&self.id, &self.root, dir)?;
            out.extend(declared);
            return Ok(());
        }

        let active_meta = parsed_here.as_ref().or(inherited_meta);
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
                self.walk_dir(&path, active_meta, out)?;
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
                    let mut comp = DiscoveredComponent {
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
                        supported_platforms: Vec::new(),
                        plugin_id: None,
                        license: None,
                        upstream: None,
                    };
                    if let Some(meta) = active_meta {
                        meta.apply_to(&mut comp);
                    }
                    out.push(comp);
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
        self.walk_dir(&self.root, None, &mut found)?;
        Ok(found)
    }
}

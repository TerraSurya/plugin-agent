use std::fs;
use std::path::{Path, PathBuf};

use pa_core::ProviderKind;

use crate::indexer::build_discovered_skill;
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
        let dir_meta = fs::symlink_metadata(dir).map_err(|source| AdapterError::Io {
            path: dir.to_path_buf(),
            source,
        })?;
        if dir_meta.file_type().is_symlink() || !dir_meta.is_dir() {
            return Ok(());
        }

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
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            let ft = meta.file_type();
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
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
            } else if ft.is_file()
                && path.file_name().and_then(|n| n.to_str()) == Some("SKILL.md")
                && let Some((mut comp, _body)) =
                    build_discovered_skill(&self.id, &self.root, &path)?
            {
                if let Some(meta) = active_meta {
                    meta.apply_to(&mut comp);
                }
                out.push(comp);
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
        let root_meta =
            fs::symlink_metadata(&self.root).map_err(|_| AdapterError::Unavailable {
                id: self.id.clone(),
                reason: format!("local root `{}` does not exist", self.root.display()),
            })?;
        if root_meta.file_type().is_symlink() || !root_meta.is_dir() {
            return Err(AdapterError::Unavailable {
                id: self.id.clone(),
                reason: format!(
                    "local root `{}` must be a non-symlink directory",
                    self.root.display()
                ),
            });
        }
        let mut found = Vec::new();
        self.walk_dir(&self.root, None, &mut found)?;
        Ok(found)
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::symlink;
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    #[test]
    fn skips_symlinked_skill_and_rejects_symlinked_root() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let base = std::env::temp_dir().join(format!("pa-local-sym-{nanos}"));
        let root = base.join("root");
        let outside = base.join("outside");
        fs::create_dir_all(root.join("skills/linked")).unwrap();
        fs::create_dir_all(&outside).unwrap();

        let outside_skill = outside.join("SKILL.md");
        fs::write(
            &outside_skill,
            "---\nname: secret\ndescription: Secret\n---\nBody\n",
        )
        .unwrap();
        symlink(&outside_skill, root.join("skills/linked/SKILL.md")).unwrap();

        let src = LocalPluginsSource::new("local", &root);
        assert!(src.discover().unwrap().is_empty());

        let sym_root = base.join("sym-root");
        symlink(&root, &sym_root).unwrap();
        assert!(
            LocalPluginsSource::new("local", &sym_root)
                .discover()
                .is_err()
        );

        let _ = fs::remove_dir_all(&base);
    }
}

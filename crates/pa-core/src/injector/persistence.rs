use serde::{Deserialize, Serialize};

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path, PathBuf};

use crate::error::{CoreError, CoreResult};
use crate::fs_guard::{atomic_write_bytes, normalize_lexical, validate_relative_path};
use crate::model::{ComponentSelection, ProjectLockfile, ProjectManifest, UpstreamSpec};

pub const MANIFEST_REL_PATH: &str = ".plugin-agent/manifest.toml";
pub const LOCKFILE_REL_PATH: &str = ".plugin-agent/lock.json";

/// Option B2 hybrid classification of a member folder relative to `primary_folder`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum MemberFolderKind {
    /// Directory strictly inside `primary_folder`; scoped via `paths:` frontmatter globs.
    MonorepoSubfolder { rel_glob: String },
    /// Sibling or external directory synced as its own independent target.
    ExternalTarget { root: PathBuf, is_git_repo: bool },
}

fn resolve_for_comparison(primary: &Path, member: &Path) -> (PathBuf, PathBuf) {
    if let (Ok(canon_primary), Ok(canon_member)) =
        (fs::canonicalize(primary), fs::canonicalize(member))
    {
        return (canon_primary, canon_member);
    }
    (normalize_lexical(primary), normalize_lexical(member))
}

fn path_to_posix(path: &Path) -> String {
    path.components()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// Classifies member folders as either [`MemberFolderKind::MonorepoSubfolder`] (emitting a
/// POSIX `<rel>/**` scope glob) or [`MemberFolderKind::ExternalTarget`].
///
/// Empty paths, paths resolving to `primary_folder`, and duplicates are skipped while
/// preserving first-seen order. Prefers `fs::canonicalize` when both `primary_folder` and
/// a member exist on disk, falling back to lexical normalization otherwise.
pub fn classify_member_folders(
    primary_folder: &Path,
    member_folders: &[PathBuf],
) -> Vec<(PathBuf, MemberFolderKind)> {
    let mut out = Vec::new();
    let mut seen_resolved = BTreeSet::new();

    for member in member_folders {
        if member.as_os_str().is_empty() {
            continue;
        }
        let (resolved_primary, resolved_member) = resolve_for_comparison(primary_folder, member);
        if resolved_member == resolved_primary {
            continue;
        }
        if !seen_resolved.insert(resolved_member.clone()) {
            continue;
        }

        if let Ok(rel) = resolved_member.strip_prefix(&resolved_primary) {
            let rel_posix = path_to_posix(rel);
            if !rel_posix.is_empty() {
                out.push((
                    member.to_path_buf(),
                    MemberFolderKind::MonorepoSubfolder {
                        rel_glob: format!("{rel_posix}/**"),
                    },
                ));
                continue;
            }
        }

        out.push((
            member.to_path_buf(),
            MemberFolderKind::ExternalTarget {
                root: member.to_path_buf(),
                is_git_repo: member.join(".git").exists(),
            },
        ));
    }

    out
}

/// Builds a schema-v1 [`ProjectManifest`].
pub fn build_project_manifest(
    token_budget: Option<usize>,
    upstreams: Vec<UpstreamSpec>,
    components: Vec<ComponentSelection>,
) -> ProjectManifest {
    ProjectManifest {
        schema_version: 1,
        token_budget,
        upstreams,
        components,
    }
}

pub fn load_manifest(primary_folder: &Path) -> CoreResult<ProjectManifest> {
    let path = validate_relative_path(primary_folder, MANIFEST_REL_PATH)?;
    let raw = fs::read_to_string(&path).map_err(|source| CoreError::Io { path, source })?;
    Ok(toml::from_str(&raw)?)
}

pub fn save_manifest(primary_folder: &Path, manifest: &ProjectManifest) -> CoreResult<PathBuf> {
    let path = validate_relative_path(primary_folder, MANIFEST_REL_PATH)?;
    atomic_write_bytes(&path, &manifest_bytes(manifest)?)?;
    Ok(path)
}

pub(super) fn manifest_bytes(manifest: &ProjectManifest) -> CoreResult<Vec<u8>> {
    toml::to_string_pretty(manifest)
        .map(String::into_bytes)
        .map_err(|e| CoreError::InvalidFrontmatter(format!("failed serializing manifest: {e}")))
}

pub fn load_lockfile(primary_folder: &Path) -> CoreResult<ProjectLockfile> {
    let path = validate_relative_path(primary_folder, LOCKFILE_REL_PATH)?;
    match fs::symlink_metadata(&path) {
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.is_file() {
                return Err(CoreError::PathGuard {
                    path,
                    message: "lockfile must be a regular non-symlink file".to_string(),
                });
            }
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Ok(ProjectLockfile {
                schema_version: 1,
                entries: BTreeMap::new(),
            });
        }
        Err(source) => return Err(CoreError::Io { path, source }),
    }
    let raw = fs::read_to_string(&path).map_err(|source| CoreError::Io { path, source })?;
    Ok(serde_json::from_str(&raw)?)
}

pub fn save_lockfile(primary_folder: &Path, lockfile: &ProjectLockfile) -> CoreResult<PathBuf> {
    let path = validate_relative_path(primary_folder, LOCKFILE_REL_PATH)?;
    let body = serde_json::to_string_pretty(lockfile)?;
    atomic_write_bytes(&path, body.as_bytes())?;
    Ok(path)
}

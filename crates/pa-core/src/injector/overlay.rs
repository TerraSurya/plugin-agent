use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::error::{CoreError, CoreResult};
use crate::fs_guard::atomic_write_bytes;
use crate::merge::parse_toml_path;

pub(super) const EXCLUDE_BEGIN: &str = "# BEGIN plugin-agent local overlay (managed)";
const EXCLUDE_END: &str = "# END plugin-agent local overlay";
const OVERLAY_KEY_SEP: char = '\0';

/// Encodes a `(target_rel_path, key_path)` config-key overlay entry using a NUL
/// delimiter that cannot appear in filesystem paths (eliminates `#` collisions).
pub fn encode_overlay_config_key(rel_path: &str, key_path: &str) -> String {
    format!("{rel_path}{OVERLAY_KEY_SEP}{key_path}")
}

/// Decodes a config-key overlay entry into `(target_rel_path, key_path)`.
/// Supports the canonical `\0` delimiter and falls back to legacy `#` only for
/// syntactically valid `.json#/pointer` or `.toml#dotted.key` entries so file
/// paths containing `#` (e.g. `.agents/skills/c#/SKILL.md`) are never misclassified.
pub fn decode_overlay_config_key(entry: &str) -> Option<(&str, &str)> {
    if let Some(pair) = entry.split_once(OVERLAY_KEY_SEP) {
        return Some(pair);
    }
    if let Some((rel, key_path)) = entry.split_once('#') {
        let lower = rel.to_ascii_lowercase();
        let is_json = lower.ends_with(".json") && key_path.starts_with('/');
        let is_toml = lower.ends_with(".toml") && parse_toml_path(key_path).is_ok();
        if is_json || is_toml {
            return Some((rel, key_path));
        }
    }
    None
}

pub(super) fn read_managed_git_info_excludes(repo_root: &Path) -> BTreeSet<String> {
    let mut managed = BTreeSet::new();
    let Some(exclude_path) = resolve_git_info_exclude_path(repo_root) else {
        return managed;
    };
    let Ok(existing) = crate::fs_guard::read_regular_file_utf8_bounded(
        &exclude_path,
        crate::fs_guard::MAX_SKILL_BYTES,
    ) else {
        return managed;
    };
    let mut in_managed = false;
    let mut pending = Vec::new();
    for line in existing.lines() {
        let t = line.trim();
        if t == EXCLUDE_BEGIN {
            in_managed = true;
            pending.clear();
            continue;
        }
        if t == EXCLUDE_END {
            if in_managed {
                managed.extend(pending.drain(..));
            }
            in_managed = false;
            continue;
        }
        if in_managed && !t.is_empty() {
            pending.push(t.to_string());
        }
    }
    managed
}

fn has_symlink_component(path: &Path) -> bool {
    let mut cursor = PathBuf::new();
    for comp in path.components() {
        cursor.push(comp.as_os_str());
        if !matches!(comp, std::path::Component::Normal(_)) {
            continue;
        }
        #[cfg(target_os = "macos")]
        if matches!(cursor.to_str(), Some("/tmp" | "/var" | "/etc")) {
            continue;
        }
        match fs::symlink_metadata(&cursor) {
            Ok(meta) if meta.file_type().is_symlink() => return true,
            Ok(_) => {}
            Err(_) => break,
        }
    }
    false
}

/// Resolves the common Git directory (`<repo>/.git` for normal repositories, or the
/// target `commondir` for linked Git worktrees), refusing symlinked `.git`, `gitdir:`,
/// `commondir`, and common directory paths.
pub fn resolve_git_common_dir(repo_root: &Path) -> Option<PathBuf> {
    let dot_git = repo_root.join(".git");
    let meta = fs::symlink_metadata(&dot_git).ok()?;
    if meta.file_type().is_symlink() {
        return None;
    }
    if meta.is_dir() {
        return Some(dot_git);
    }
    if meta.is_file() {
        let raw = crate::fs_guard::read_regular_file_utf8_bounded(&dot_git, 4096).ok()?;
        let gitdir_raw = raw.lines().find_map(|line| {
            line.trim()
                .strip_prefix("gitdir:")
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })?;
        if gitdir_raw.contains('\0') {
            return None;
        }
        let gitdir = {
            let p = PathBuf::from(gitdir_raw);
            let joined = if p.is_absolute() {
                p
            } else {
                repo_root.join(p)
            };
            crate::fs_guard::normalize_lexical(&joined)
        };
        if has_symlink_component(&gitdir) || !fs::symlink_metadata(&gitdir).ok()?.is_dir() {
            return None;
        }
        let common_dir = {
            let commondir_file = gitdir.join("commondir");
            match fs::symlink_metadata(&commondir_file) {
                Ok(cm) if cm.file_type().is_symlink() => return None,
                Ok(cm) if cm.is_file() => {
                    let common_raw =
                        crate::fs_guard::read_regular_file_utf8_bounded(&commondir_file, 4096)
                            .ok()?;
                    let trimmed = common_raw.trim();
                    if trimmed.is_empty() {
                        gitdir
                    } else if trimmed.contains('\0') {
                        return None;
                    } else {
                        let p = PathBuf::from(trimmed);
                        let joined = if p.is_absolute() { p } else { gitdir.join(p) };
                        crate::fs_guard::normalize_lexical(&joined)
                    }
                }
                Ok(_) => return None,
                Err(_) => gitdir,
            }
        };
        if has_symlink_component(&common_dir) || !fs::symlink_metadata(&common_dir).ok()?.is_dir() {
            return None;
        }
        return Some(common_dir);
    }
    None
}

/// Resolves `<common-git-dir>/info/exclude` for both regular Git repos (`.git/` directory)
/// and linked Git worktrees (`.git` file containing `gitdir:` and optional `commondir`).
pub(super) fn resolve_git_info_exclude_path(repo_root: &Path) -> Option<PathBuf> {
    resolve_git_common_dir(repo_root).map(|dir| dir.join("info").join("exclude"))
}

/// Match one literal path at the repository root, even for a bare filename
/// like .mcp.json or a path containing Git pattern characters.
pub fn git_exclude_pattern(rel: &str) -> String {
    let mut pattern = String::from("/");
    for ch in rel.chars() {
        if matches!(ch, '\\' | '*' | '?' | '[' | ']' | ' ') {
            pattern.push('\\');
        }
        pattern.push(ch);
    }
    pattern
}

/// Idempotently updates the managed Local Overlay block in `<repo>/.git/info/exclude`
/// (or the common git dir's `info/exclude` for linked Git worktrees), preserving all
/// unrelated user entries and refusing symlinked `.git`, `info`, or `exclude` paths.
pub fn sync_git_info_exclude(repo_root: &Path, overlay_paths: &[String]) -> CoreResult<PathBuf> {
    let (path, bytes) = prepare_git_info_exclude(repo_root, overlay_paths)?;
    atomic_write_bytes(&path, &bytes)?;
    Ok(path)
}

pub(super) fn prepare_git_info_exclude(
    repo_root: &Path,
    overlay_paths: &[String],
) -> CoreResult<(PathBuf, Vec<u8>)> {
    let dot_git = repo_root.join(".git");
    if let Ok(meta) = fs::symlink_metadata(&dot_git)
        && meta.file_type().is_symlink()
    {
        return Err(CoreError::PathGuard {
            path: dot_git,
            message: "refusing to follow symlinked .git path".to_string(),
        });
    }
    let common_dir = match resolve_git_common_dir(repo_root) {
        Some(dir) => dir,
        None => {
            if dot_git.is_file() {
                return Err(CoreError::PathGuard {
                    path: dot_git,
                    message: "refusing to follow unsafe or symlinked gitdir/commondir".to_string(),
                });
            }
            dot_git
        }
    };
    let info_dir = common_dir.join("info");
    if let Ok(meta) = fs::symlink_metadata(&info_dir)
        && (meta.file_type().is_symlink() || !meta.is_dir())
    {
        return Err(CoreError::PathGuard {
            path: info_dir,
            message: "refusing to follow symlinked or non-directory .git/info path".to_string(),
        });
    }
    let exclude_path = info_dir.join("exclude");
    let existing = match fs::symlink_metadata(&exclude_path) {
        Ok(meta) if meta.file_type().is_symlink() || !meta.is_file() => {
            return Err(CoreError::PathGuard {
                path: exclude_path,
                message: "refusing to follow symlinked or non-regular git info/exclude".to_string(),
            });
        }
        Ok(_) => crate::fs_guard::read_regular_file_utf8_bounded(
            &exclude_path,
            crate::fs_guard::MAX_SKILL_BYTES,
        )
        .map_err(|message| CoreError::PathGuard {
            path: exclude_path.clone(),
            message,
        })?,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(source) => {
            return Err(CoreError::Io {
                path: exclude_path,
                source,
            });
        }
    };

    let mut out = String::new();
    let mut in_managed = false;
    for line in existing.split_inclusive('\n') {
        let t = line.trim();
        if t == EXCLUDE_BEGIN {
            if in_managed {
                return Err(CoreError::ConfigMerge {
                    path: exclude_path,
                    message: "nested or unclosed plugin-agent overlay BEGIN marker".to_string(),
                });
            }
            in_managed = true;
            continue;
        }
        if in_managed && t == EXCLUDE_END {
            in_managed = false;
            continue;
        }
        if !in_managed {
            out.push_str(line);
        }
    }
    if in_managed {
        return Err(CoreError::ConfigMerge {
            path: exclude_path,
            message: "unclosed plugin-agent overlay BEGIN marker (missing END marker)".to_string(),
        });
    }

    if !overlay_paths.is_empty() {
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(EXCLUDE_BEGIN);
        out.push('\n');
        for rel in overlay_paths.iter().collect::<BTreeSet<_>>() {
            if rel.contains(['\n', '\r']) {
                return Err(CoreError::PathGuard {
                    path: exclude_path,
                    message: "Git exclusion paths must fit on one line".into(),
                });
            }
            out.push_str(&git_exclude_pattern(rel));
            out.push('\n');
        }
        out.push_str(EXCLUDE_END);
        out.push('\n');
    }

    Ok((exclude_path, out.into_bytes()))
}

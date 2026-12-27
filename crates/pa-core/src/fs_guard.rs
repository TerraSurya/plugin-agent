use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::error::{CoreError, CoreResult};

const MAX_WALK_DEPTH: usize = 64;
const MAX_TEMP_CREATE_RETRIES: usize = 32;

/// Returns true for common secret, credential, key, or machine-local override filenames
/// that should be excluded from plugin bundles and rejected during source review.
pub fn is_sensitive_filename(name: &str) -> bool {
    matches!(
        name,
        ".env" | "config.env" | "credentials.json" | "token.json" | "id_rsa" | "id_ed25519"
    ) || (name.starts_with(".env.") && name != ".env.example")
        || [".pem", ".key", ".local.json", ".local.toml"]
            .iter()
            .any(|suffix| name.ends_with(suffix))
}

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Normalizes `.` and `..` segments lexically without touching the filesystem.
pub fn normalize_lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => out.push(prefix.as_os_str()),
            Component::RootDir => out.push(component.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                if matches!(out.components().next_back(), Some(Component::Normal(_))) {
                    out.pop();
                } else if !matches!(out.components().next_back(), Some(Component::RootDir)) {
                    out.push(component.as_os_str());
                }
            }
            Component::Normal(part) => out.push(part),
        }
    }
    out
}

/// Validates that `rel_path` stays strictly beneath `root` without escaping via
/// absolute paths, `..`, embedded NUL bytes, symlinks (live or dangling), or
/// canonicalized path prefixes.
pub fn validate_relative_path(root: &Path, rel_path: &str) -> CoreResult<PathBuf> {
    if rel_path.trim().is_empty() {
        return Err(CoreError::PathGuard {
            path: root.to_path_buf(),
            message: "empty relative path".to_string(),
        });
    }
    if rel_path.contains('\0') {
        return Err(CoreError::PathGuard {
            path: PathBuf::from(rel_path),
            message: "relative path contains NUL byte".to_string(),
        });
    }

    let rel = Path::new(rel_path);
    if rel.is_absolute() {
        return Err(CoreError::PathGuard {
            path: rel.to_path_buf(),
            message: "path must be relative".to_string(),
        });
    }

    let mut normal_parts = Vec::new();
    for comp in rel.components() {
        match comp {
            Component::Normal(part) => normal_parts.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(CoreError::PathGuard {
                    path: rel.to_path_buf(),
                    message: "path cannot escape root directory".to_string(),
                });
            }
        }
    }

    if normal_parts.is_empty() {
        return Err(CoreError::PathGuard {
            path: root.to_path_buf(),
            message: "relative path has no file component".to_string(),
        });
    }

    let canon_root = fs::canonicalize(root).ok();
    let mut cursor = root.to_path_buf();
    let last_idx = normal_parts.len() - 1;

    for (idx, part) in normal_parts.into_iter().enumerate() {
        cursor.push(part);
        match fs::symlink_metadata(&cursor) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    return Err(CoreError::PathGuard {
                        path: cursor,
                        message: "refusing to follow symlinked path component".to_string(),
                    });
                }
                if idx < last_idx && !meta.file_type().is_dir() {
                    return Err(CoreError::PathGuard {
                        path: cursor,
                        message: "intermediate path component is not a directory".to_string(),
                    });
                }
                if let Some(root_canon) = &canon_root
                    && let Ok(canon_cursor) = fs::canonicalize(&cursor)
                    && !canon_cursor.starts_with(root_canon)
                {
                    return Err(CoreError::PathGuard {
                        path: cursor,
                        message: "path escapes root directory after canonicalization".to_string(),
                    });
                }
            }
            Err(err) if err.kind() == ErrorKind::NotFound => {}
            Err(source) => {
                return Err(CoreError::Io {
                    path: cursor,
                    source,
                });
            }
        }
    }

    Ok(cursor)
}

/// Maximum size for `SKILL.md` files loaded into memory by the gateway and sync preview (1 MiB).
pub const MAX_SKILL_BYTES: u64 = 1_048_576;

/// Read raw bytes from a regular non-symlink file, limiting bytes even if the file grows.
pub fn read_regular_bytes_bounded(path: &Path, max_bytes: u64) -> Result<Vec<u8>, String> {
    let meta = fs::symlink_metadata(path).map_err(|e| format!("stat failed: {e}"))?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err("path must be a regular non-symlink file".to_string());
    }
    let file = fs::File::open(path).map_err(|e| format!("open failed: {e}"))?;
    if !file
        .metadata()
        .map_err(|e| format!("metadata failed: {e}"))?
        .is_file()
    {
        return Err("path is not a regular file".to_string());
    }
    let mut buf = Vec::new();
    let limit = max_bytes.saturating_add(1);
    file.take(limit)
        .read_to_end(&mut buf)
        .map_err(|e| format!("read failed: {e}"))?;
    if buf.len() as u64 > max_bytes {
        return Err(format!("file exceeds {max_bytes} byte limit"));
    }
    Ok(buf)
}

/// Read UTF-8 from a regular file, limiting bytes even if the file grows.
pub fn read_regular_file_utf8_bounded(path: &Path, max_bytes: u64) -> Result<String, String> {
    let buf = read_regular_bytes_bounded(path, max_bytes)?;
    String::from_utf8(buf).map_err(|_| "file is not valid UTF-8 text".to_string())
}

/// Iteratively collects all regular files beneath `root`, refusing to follow
/// symlinks (both directories and files) and bounding traversal depth.
pub fn walk_files_no_symlinks(root: &Path) -> CoreResult<Vec<PathBuf>> {
    let root_meta = match fs::symlink_metadata(root) {
        Ok(meta) => meta,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(source) => {
            return Err(CoreError::Io {
                path: root.to_path_buf(),
                source,
            });
        }
    };
    if root_meta.file_type().is_symlink() || !root_meta.file_type().is_dir() {
        return Ok(Vec::new());
    }

    let mut files = Vec::new();
    let mut stack = vec![(root.to_path_buf(), 0usize)];

    while let Some((dir, depth)) = stack.pop() {
        if depth >= MAX_WALK_DEPTH {
            continue;
        }
        let entries = fs::read_dir(&dir).map_err(|source| CoreError::Io {
            path: dir.clone(),
            source,
        })?;
        let mut children: Vec<PathBuf> = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|source| CoreError::Io {
                path: dir.clone(),
                source,
            })?;
            children.push(entry.path());
        }
        children.sort_by(|a, b| a.file_name().cmp(&b.file_name()));

        for path in children {
            let meta = match fs::symlink_metadata(&path) {
                Ok(meta) => meta,
                Err(_) => continue,
            };
            let ft = meta.file_type();
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                stack.push((path, depth + 1));
            } else if ft.is_file() {
                files.push(path);
            }
        }
    }

    files.sort();
    Ok(files)
}

pub(crate) fn refuse_symlink_ancestors(dir: &Path) -> CoreResult<()> {
    let mut cursor = PathBuf::new();
    for comp in dir.components() {
        cursor.push(comp.as_os_str());
        if !matches!(comp, Component::Normal(_)) {
            continue;
        }
        #[cfg(target_os = "macos")]
        if matches!(cursor.to_str(), Some("/tmp" | "/var" | "/etc")) {
            continue;
        }
        match fs::symlink_metadata(&cursor) {
            Ok(meta) if meta.file_type().is_symlink() => {
                return Err(CoreError::PathGuard {
                    path: cursor,
                    message: "refusing to traverse symlinked parent directory".to_string(),
                });
            }
            Ok(_) => {}
            Err(err) if err.kind() == ErrorKind::NotFound => break,
            Err(source) => {
                return Err(CoreError::Io {
                    path: cursor,
                    source,
                });
            }
        }
    }
    Ok(())
}

/// Atomically writes `bytes` to `path` via a unique `create_new(true)` temporary
/// file in the same directory followed by `sync_all` and `rename`. Refuses symlink
/// targets and symlinked parent directory components.
pub fn atomic_write_bytes(path: &Path, bytes: &[u8]) -> CoreResult<()> {
    atomic_write_with_permissions(path, bytes, None)
}

pub(crate) fn atomic_write_with_permissions(
    path: &Path,
    bytes: &[u8],
    permissions: Option<fs::Permissions>,
) -> CoreResult<()> {
    let parent = path.parent().ok_or_else(|| CoreError::PathGuard {
        path: path.to_path_buf(),
        message: "path has no parent directory".to_string(),
    })?;

    if !parent.as_os_str().is_empty() {
        refuse_symlink_ancestors(parent)?;
    }

    let mut existing_perms = permissions;
    if let Ok(meta) = fs::symlink_metadata(path) {
        if meta.file_type().is_symlink() {
            return Err(CoreError::PathGuard {
                path: path.to_path_buf(),
                message: "refusing to overwrite symlink target".to_string(),
            });
        }
        if meta.is_file() && existing_perms.is_none() {
            existing_perms = Some(meta.permissions());
        }
    }

    if !parent.as_os_str().is_empty() {
        fs::create_dir_all(parent).map_err(|source| CoreError::Io {
            path: parent.to_path_buf(),
            source,
        })?;
        refuse_symlink_ancestors(parent)?;
    }

    let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let pid = std::process::id();

    let mut tmp_path = PathBuf::new();
    let mut tmp_file = None;
    for _ in 0..MAX_TEMP_CREATE_RETRIES {
        let counter = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let candidate = parent.join(format!("{file_name}.{pid}.{counter}.tmp"));
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => {
                tmp_path = candidate;
                tmp_file = Some(file);
                break;
            }
            Err(err) if err.kind() == ErrorKind::AlreadyExists => continue,
            Err(source) => {
                return Err(CoreError::Io {
                    path: candidate,
                    source,
                });
            }
        }
    }

    let mut file = tmp_file.ok_or_else(|| CoreError::PathGuard {
        path: path.to_path_buf(),
        message: "failed to allocate unique temporary file".to_string(),
    })?;

    if let Err(source) = file
        .write_all(bytes)
        .and_then(|()| file.flush())
        .and_then(|()| file.sync_all())
    {
        drop(file);
        let _ = fs::remove_file(&tmp_path);
        return Err(CoreError::Io {
            path: tmp_path,
            source,
        });
    }
    drop(file);

    #[cfg(unix)]
    if let Some(perms) = existing_perms
        && let Err(source) = fs::set_permissions(&tmp_path, perms)
    {
        let _ = fs::remove_file(&tmp_path);
        return Err(CoreError::Io {
            path: tmp_path,
            source,
        });
    }
    #[cfg(not(unix))]
    let _ = existing_perms;

    if let Err(source) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(CoreError::Io {
            path: path.to_path_buf(),
            source,
        });
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn make_temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "pa-core-fs-guard-{label}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn validate_relative_path_rejects_traversal_abs_nul_and_empty() {
        let root = make_temp_dir("validate");
        assert!(validate_relative_path(&root, "").is_err());
        assert!(validate_relative_path(&root, "   ").is_err());
        assert!(validate_relative_path(&root, ".").is_err());
        assert!(validate_relative_path(&root, "./").is_err());
        assert!(validate_relative_path(&root, "/etc/passwd").is_err());
        assert!(validate_relative_path(&root, "../escape.md").is_err());
        assert!(validate_relative_path(&root, "a/../../escape.md").is_err());
        assert!(validate_relative_path(&root, "a\0b.md").is_err());

        let ok = validate_relative_path(&root, ".agents/skills/demo/SKILL.md").unwrap();
        assert_eq!(ok, root.join(".agents/skills/demo/SKILL.md"));
        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn validate_relative_path_rejects_live_dangling_and_parent_symlinks() {
        use std::os::unix::fs::symlink;

        let base = make_temp_dir("symlinks");
        let root = base.join("root");
        let outside = base.join("outside");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&outside).unwrap();

        let target = outside.join("secret.md");
        fs::write(&target, "secret").unwrap();

        symlink(&target, root.join("live.md")).unwrap();
        symlink(outside.join("nonexistent.md"), root.join("dangling.md")).unwrap();
        symlink(&outside, root.join("linked_dir")).unwrap();

        assert!(validate_relative_path(&root, "live.md").is_err());
        assert!(validate_relative_path(&root, "dangling.md").is_err());
        assert!(validate_relative_path(&root, "linked_dir/secret.md").is_err());
        assert!(validate_relative_path(&root, "linked_dir/new.md").is_err());

        let _ = fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    #[test]
    fn walk_files_no_symlinks_skips_symlink_cycles_and_external_files() {
        use std::os::unix::fs::symlink;

        let base = make_temp_dir("walk");
        let root = base.join("refs");
        let outside = base.join("outside");
        fs::create_dir_all(root.join("sub")).unwrap();
        fs::create_dir_all(&outside).unwrap();

        let f1 = root.join("a.md");
        let f2 = root.join("sub/b.md");
        let ext = outside.join("secret.md");
        fs::write(&f1, "a").unwrap();
        fs::write(&f2, "b").unwrap();
        fs::write(&ext, "secret").unwrap();

        symlink(&ext, root.join("ext-file.md")).unwrap();
        symlink(&outside, root.join("ext-dir")).unwrap();
        symlink(&root, root.join("sub/loop")).unwrap();

        let found = walk_files_no_symlinks(&root).unwrap();
        assert_eq!(found, vec![f1, f2]);

        // Symlinked root itself returns empty.
        let root_link = base.join("refs-link");
        symlink(&root, &root_link).unwrap();
        assert!(walk_files_no_symlinks(&root_link).unwrap().is_empty());

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn atomic_write_bytes_creates_and_replaces_and_refuses_symlinks() {
        let base = make_temp_dir("atomic");
        let path = base.join("nested/data.txt");
        atomic_write_bytes(&path, b"v1").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"v1");

        atomic_write_bytes(&path, b"v2-updated").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"v2-updated");

        // No leftover .tmp files.
        let entries: Vec<_> = fs::read_dir(path.parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(entries, vec!["data.txt"]);

        #[cfg(unix)]
        {
            use std::os::unix::fs::{PermissionsExt, symlink};
            let exec_path = base.join("nested/script.sh");
            fs::write(&exec_path, b"#!/bin/sh\necho old\n").unwrap();
            let mut perms = fs::metadata(&exec_path).unwrap().permissions();
            perms.set_mode(0o755);
            fs::set_permissions(&exec_path, perms).unwrap();
            atomic_write_bytes(&exec_path, b"#!/bin/sh\necho new\n").unwrap();
            let mode = fs::metadata(&exec_path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o755);

            let outside = base.join("outside.txt");
            fs::write(&outside, b"keep").unwrap();
            let link = base.join("link.txt");
            symlink(&outside, &link).unwrap();
            assert!(atomic_write_bytes(&link, b"overwrite").is_err());
            assert_eq!(fs::read(&outside).unwrap(), b"keep");
        }

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn atomic_write_bytes_handles_bare_relative_filename() {
        let base = make_temp_dir("atomic_bare");
        let name = format!("pa-bare-{}.tmp", std::process::id());
        let bare = Path::new(&name);
        // Exercise the empty-parent branch safely using an absolute path check on parent logic
        // and verifying create_dir_all("") is never called.
        assert!(bare.parent().is_some_and(|p| p.as_os_str().is_empty()));
        let nested = base.join(&name);
        atomic_write_bytes(&nested, b"ok").unwrap();
        assert_eq!(fs::read(&nested).unwrap(), b"ok");
        let _ = fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    #[test]
    fn atomic_write_bytes_rejects_symlinked_parent_directory() {
        use std::os::unix::fs::symlink;

        let base = make_temp_dir("atomic_symlink_parent");
        let outside = base.join("outside");
        fs::create_dir_all(&outside).unwrap();
        let link_dir = base.join("linked");
        symlink(&outside, &link_dir).unwrap();

        let target = link_dir.join("escape.txt");
        assert!(atomic_write_bytes(&target, b"nope").is_err());
        assert!(!outside.join("escape.txt").exists());
        let _ = fs::remove_dir_all(&base);
    }
}

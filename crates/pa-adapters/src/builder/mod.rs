//! Canonical source authoring and deterministic, offline profile builds.
pub mod audit;
mod build;
mod contract;
mod init;
mod render;
mod skills;

pub use build::{build, build_all, check, check_with_policy, verify_catalog};
pub(crate) use contract::audit_policy;
pub use contract::{catalog, validate_contract};
pub use init::{Init, add_target, init, title};

use pa_core::{atomic_write_bytes, validate_relative_path};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::LazyLock,
};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
pub static SPECS: LazyLock<Vec<Value>> = LazyLock::new(|| {
    serde_json::from_str(crate::PACKAGE_SPECS_JSON).expect("validated at compile time")
});
pub fn spec(id: &str) -> Result<&'static Value> {
    SPECS
        .iter()
        .find(|s| s["id"] == id)
        .ok_or_else(|| format!("unknown package target {id}").into())
}
pub fn validate_spec(path: Option<&Path>) -> Result<Value> {
    let schema: Value =
        serde_json::from_str(include_str!("../../../../spec/platforms/schema.json"))?;
    let validator = jsonschema::validator_for(&schema)?;
    let external;
    let profiles = match path {
        Some(path) => {
            external = read(path)?;
            std::slice::from_ref(&external)
        }
        None => SPECS.as_slice(),
    };
    for p in profiles {
        validator
            .validate(p)
            .map_err(|e| format!("{} at {}: {e}", p["id"], e.instance_path))?;
    }
    Ok(json!({"ok":true,"validated":profiles.len()}))
}
fn native_plugins() -> impl Iterator<Item = (&'static Value, &'static str, &'static Value)> {
    SPECS.iter().flat_map(|profile| {
        profile["native_plugins"]
            .as_object()
            .into_iter()
            .flatten()
            .map(move |(name, entry)| (profile, name.as_str(), entry))
    })
}

fn native_path(profile: &Value, entry: &Value) -> Result<String> {
    Ok(format!(
        "{}/{}",
        text(&profile["native_workspace"])?,
        text(&entry["path"])?
    ))
}

fn text(v: &Value) -> Result<&str> {
    v.as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| "expected nonempty string".into())
}
pub(crate) fn slug(s: &str) -> Result<&str> {
    if s.len() > 64
        || s.split('-').any(|part| {
            part.is_empty()
                || !part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        })
    {
        return Err(format!("invalid identifier {s:?}").into());
    }
    Ok(s)
}
fn object(v: &Value) -> Result<&serde_json::Map<String, Value>> {
    v.as_object().ok_or_else(|| "expected an object".into())
}
fn array(v: &Value) -> Result<&[Value]> {
    v.as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| "expected an array".into())
}
fn read(path: &Path) -> Result<Value> {
    if !fs::symlink_metadata(path)?.is_file() {
        return Err(format!("not a regular file: {}", path.display()).into());
    }
    let v = serde_json::from_slice(&fs::read(path)?)?;
    object(&v)?;
    Ok(v)
}
fn write(path: &Path, v: &Value) -> Result<()> {
    let mut bytes = serde_json::to_vec_pretty(v)?;
    bytes.push(b'\n');
    fs::create_dir_all(path.parent().ok_or("missing parent")?)?;
    atomic_write_bytes(path, &bytes)?;
    Ok(())
}
pub(crate) fn safe(path: &Path) -> Result<PathBuf> {
    let path = std::path::absolute(path)?;
    if path
        .components()
        .any(|c| c == std::path::Component::ParentDir)
        || path.ancestors().any(Path::is_symlink)
    {
        return Err(format!(
            "path contains a parent traversal or symbolic link: {}",
            path.display()
        )
        .into());
    }
    Ok(path)
}
/// Confine `candidate` strictly beneath `root`, rejecting NUL bytes, `..`,
/// symlinks, and out-of-workspace absolute paths.
pub fn safe_in_root(root: &Path, candidate: &Path) -> Result<PathBuf> {
    if candidate.as_os_str().to_string_lossy().contains('\0') {
        return Err("path contains NUL byte".into());
    }
    if candidate
        .components()
        .any(|c| c == std::path::Component::ParentDir)
    {
        return Err(format!("path escapes workspace root: {}", candidate.display()).into());
    }
    let root = safe(root)?;
    let joined = if candidate.is_absolute() {
        candidate.to_path_buf()
    } else {
        root.join(candidate)
    };
    let resolved = safe(&joined)?;
    if !resolved.starts_with(&root) {
        return Err(format!("path escapes workspace root: {}", candidate.display()).into());
    }
    Ok(resolved)
}
#[cfg(target_os = "linux")]
pub(crate) struct Lock(#[expect(dead_code)] fs::File);
#[cfg(target_os = "linux")]
impl Lock {
    pub(crate) fn acquire(dir: &Path) -> Result<Self> {
        use rustix::fs::{FlockOperation, flock};
        let lock_path = dir.join(".plugin-build.lock");
        let file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&lock_path)
            .map_err(|e| format!("cannot open {}: {e}", lock_path.display()))?;
        flock(&file, FlockOperation::NonBlockingLockExclusive)
            .map_err(|e| format!("cannot acquire {}: {e}", lock_path.display()))?;
        Ok(Self(file))
    }
}

#[cfg(not(target_os = "linux"))]
pub(crate) struct Lock(PathBuf);
#[cfg(not(target_os = "linux"))]
impl Lock {
    pub(crate) fn acquire(dir: &Path) -> Result<Self> {
        let lock = dir.join(".plugin-build.lock");
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&lock)
            .map_err(|e| format!("cannot acquire {}: {e}", lock.display()))?;
        Ok(Self(lock))
    }
}
#[cfg(not(target_os = "linux"))]
impl Drop for Lock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
pub fn descriptor(root: &Path, reference: &str) -> Result<PathBuf> {
    if reference.is_empty() || reference.starts_with('-') {
        return Err("invalid source reference".into());
    }
    let mut p = root.join(reference);
    if slug(reference).is_ok() && root.join("plugins").join(reference).exists() {
        p = root.join("plugins").join(reference);
    }
    if p.file_name().is_none_or(|s| s != "plugin-source.json") {
        p.push("plugin-source.json");
    }
    safe(&p)
}
/// Resolve a plugin descriptor strictly within `root`.
pub fn descriptor_in_root(root: &Path, reference: &str) -> Result<PathBuf> {
    if reference.is_empty() || reference.starts_with('-') {
        return Err("invalid source reference".into());
    }
    let root = safe(root)?;
    safe_in_root(&root, Path::new(reference))?;
    let desc = descriptor(&root, reference)?;
    if !desc.starts_with(&root) {
        return Err(format!("source reference escapes workspace root: {reference}").into());
    }
    Ok(desc)
}

#[cfg(test)]
mod confinement_tests {
    use super::*;

    #[test]
    fn safe_in_root_and_descriptor_in_root_confine_paths() {
        let dir = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let ws = dir.path().canonicalize().unwrap();
        let ext = other.path().canonicalize().unwrap();
        fs::create_dir_all(ws.join("plugins/demo")).unwrap();
        fs::write(ws.join("plugins/demo/plugin-source.json"), "{}\n").unwrap();

        assert!(safe_in_root(&ws, Path::new("plugins/demo")).is_ok());
        assert!(safe_in_root(&ws, &ws.join("plugins/demo")).is_ok());
        assert!(safe_in_root(&ws, Path::new(".")).is_ok());
        assert!(safe_in_root(&ws, Path::new("../escape")).is_err());
        assert!(safe_in_root(&ws, &ext).is_err());

        assert!(descriptor_in_root(&ws, "demo").is_ok());
        assert!(descriptor_in_root(&ws, "plugins/demo").is_ok());
        assert!(descriptor_in_root(&ws, "../escape").is_err());
        assert!(descriptor_in_root(&ws, ext.to_str().unwrap()).is_err());

        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&ext, ws.join("escape-link")).unwrap();
            assert!(safe_in_root(&ws, Path::new("escape-link")).is_err());
            assert!(descriptor_in_root(&ws, "escape-link").is_err());
        }
    }

    #[test]
    fn build_lock_is_exclusive_and_released_on_drop() {
        let dir = tempfile::tempdir().unwrap();
        let guard = Lock::acquire(dir.path()).unwrap();
        assert!(Lock::acquire(dir.path()).is_err());
        drop(guard);
        assert!(Lock::acquire(dir.path()).is_ok());
    }
}

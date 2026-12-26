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
pub(crate) struct Lock(PathBuf);
impl Lock {
    pub(crate) fn acquire(dir: &Path) -> Result<Self> {
        let lock = dir.join(".plugin-build.lock");
        fs::create_dir(&lock).map_err(|e| format!("cannot acquire {}: {e}", lock.display()))?;
        Ok(Self(lock))
    }
}
impl Drop for Lock {
    fn drop(&mut self) {
        let _ = fs::remove_dir(&self.0);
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

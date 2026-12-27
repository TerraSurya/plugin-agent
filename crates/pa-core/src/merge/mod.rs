mod hash;
mod paths;

#[cfg(test)]
mod tests;

pub use hash::{canonical_json_hash, canonical_toml_hash, canonical_value_hash};
use paths::{
    get_json_at, get_toml_at, parse_key_segments, remove_json_at, remove_toml_at, set_json_at,
    set_toml_at, validate_relative_config_path,
};
pub use paths::{parse_json_pointer, parse_toml_path};

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{CoreError, CoreResult};
use crate::fs_guard::atomic_write_bytes;
use crate::model::{InjectionMode, OwnedKeyEntry, RiskTier};
use crate::sync::SyncActionKind;

/// Serialization format of a shared project configuration file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ConfigFormat {
    Json,
    Toml,
}

/// Single key-level patch targeting a JSON Pointer or dotted TOML path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigKeyPatch {
    pub key_path: String,
    pub serialized_value: String,
}

/// Desired key-level configuration patches emitted by a component into a shared config file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesiredConfigPatch {
    pub component_id: String,
    pub source_id: String,
    pub source_url: String,
    pub commit_sha: String,
    pub risk_tier: RiskTier,
    pub mode: InjectionMode,
    pub target_rel_path: String,
    pub format: ConfigFormat,
    pub patches: Vec<ConfigKeyPatch>,
}

/// Planned or applied outcome for a single merged config key path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlannedKeyMerge {
    pub key_path: String,
    pub action: SyncActionKind,
    pub previous_hash: Option<String>,
    pub desired_hash: Option<String>,
    pub current_disk_hash: Option<String>,
}

/// Result of planning or applying key-level merges for a single config file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfigFileMergeResult {
    pub target_rel_path: String,
    pub format: ConfigFormat,
    pub changes: Vec<PlannedKeyMerge>,
    pub wrote_file: bool,
    pub skipped_conflicts: Vec<String>,
    pub owned_keys: Vec<OwnedKeyEntry>,
}

#[derive(Debug, Clone)]
pub(super) enum ParsedConfigValue {
    Json(serde_json::Value),
    Toml(toml::Value),
}

impl ParsedConfigValue {
    fn canonical_hash(&self) -> String {
        match self {
            Self::Json(v) => canonical_json_hash(v),
            Self::Toml(v) => canonical_toml_hash(v),
        }
    }
}

/// Infers config format from a project-relative config path.
pub fn infer_config_format(rel_path: &str) -> ConfigFormat {
    if rel_path.trim().to_ascii_lowercase().ends_with(".toml") {
        ConfigFormat::Toml
    } else {
        ConfigFormat::Json
    }
}

pub(super) fn parse_patch_value(
    format: ConfigFormat,
    path: &Path,
    raw: &str,
) -> CoreResult<ParsedConfigValue> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(CoreError::ConfigMerge {
            path: path.to_path_buf(),
            message: "empty serialized config patch value".to_string(),
        });
    }

    match format {
        ConfigFormat::Json => {
            let val: serde_json::Value =
                serde_json::from_str(trimmed).map_err(|err| CoreError::ConfigMerge {
                    path: path.to_path_buf(),
                    message: format!("invalid JSON patch value: {err}"),
                })?;
            Ok(ParsedConfigValue::Json(val))
        }
        ConfigFormat::Toml => {
            if let Ok(val) = toml::from_str::<toml::Value>(trimmed)
                && matches!(val, toml::Value::Table(ref t) if !t.is_empty())
            {
                return Ok(ParsedConfigValue::Toml(val));
            }
            let wrapped = format!("value = {trimmed}");
            let mut table: toml::Table =
                toml::from_str(&wrapped).map_err(|err| CoreError::ConfigMerge {
                    path: path.to_path_buf(),
                    message: format!("invalid TOML patch value: {err}"),
                })?;
            let val = table
                .remove("value")
                .ok_or_else(|| CoreError::ConfigMerge {
                    path: path.to_path_buf(),
                    message: "failed extracting TOML patch value".to_string(),
                })?;
            Ok(ParsedConfigValue::Toml(val))
        }
    }
}

#[derive(Debug, Clone)]
enum ConfigDocument {
    Json(serde_json::Value),
    Toml(toml::Value),
}

impl ConfigDocument {
    fn empty(format: ConfigFormat) -> Self {
        match format {
            ConfigFormat::Json => Self::Json(serde_json::Value::Object(serde_json::Map::new())),
            ConfigFormat::Toml => Self::Toml(toml::Value::Table(toml::map::Map::new())),
        }
    }

    fn parse(format: ConfigFormat, path: &Path, raw: &str) -> CoreResult<Self> {
        match format {
            ConfigFormat::Json => {
                if raw.trim().is_empty() {
                    return Ok(Self::empty(format));
                }
                let val: serde_json::Value =
                    serde_json::from_str(raw).map_err(|err| CoreError::ConfigMerge {
                        path: path.to_path_buf(),
                        message: format!("failed parsing existing JSON config: {err}"),
                    })?;
                if !val.is_object() {
                    return Err(CoreError::ConfigMerge {
                        path: path.to_path_buf(),
                        message: "existing JSON config root must be an object".to_string(),
                    });
                }
                Ok(Self::Json(val))
            }
            ConfigFormat::Toml => {
                if raw.trim().is_empty() {
                    return Ok(Self::empty(format));
                }
                let val: toml::Value =
                    toml::from_str(raw).map_err(|err| CoreError::ConfigMerge {
                        path: path.to_path_buf(),
                        message: format!("failed parsing existing TOML config: {err}"),
                    })?;
                if !val.is_table() {
                    return Err(CoreError::ConfigMerge {
                        path: path.to_path_buf(),
                        message: "existing TOML config root must be a table".to_string(),
                    });
                }
                Ok(Self::Toml(val))
            }
        }
    }

    fn disk_hash_at(&self, segments: &[String]) -> Option<String> {
        match self {
            Self::Json(root) => get_json_at(root, segments).map(canonical_json_hash),
            Self::Toml(root) => get_toml_at(root, segments).map(canonical_toml_hash),
        }
    }

    fn set_at(
        &mut self,
        segments: &[String],
        value: ParsedConfigValue,
        file_path: &Path,
    ) -> CoreResult<()> {
        match (self, value) {
            (Self::Json(root), ParsedConfigValue::Json(v)) => {
                set_json_at(root, segments, v, file_path)
            }
            (Self::Toml(root), ParsedConfigValue::Toml(v)) => {
                set_toml_at(root, segments, v, file_path)
            }
            _ => Err(CoreError::ConfigMerge {
                path: file_path.to_path_buf(),
                message: "mismatched config value format".to_string(),
            }),
        }
    }

    fn remove_at(&mut self, segments: &[String]) -> bool {
        match self {
            Self::Json(root) => remove_json_at(root, segments),
            Self::Toml(root) => remove_toml_at(root, segments),
        }
    }

    fn serialize(&self, path: &Path) -> CoreResult<String> {
        match self {
            Self::Json(root) => {
                let mut out =
                    serde_json::to_string_pretty(root).map_err(|err| CoreError::ConfigMerge {
                        path: path.to_path_buf(),
                        message: format!("failed serializing JSON config: {err}"),
                    })?;
                out.push('\n');
                Ok(out)
            }
            Self::Toml(root) => {
                toml::to_string_pretty(root).map_err(|err| CoreError::ConfigMerge {
                    path: path.to_path_buf(),
                    message: format!("failed serializing TOML config: {err}"),
                })
            }
        }
    }
}

fn has_legacy_opencode_config(root: &serde_json::Value) -> bool {
    if root.get("permission").is_some() {
        return true;
    }
    let Some(mcp) = root.get("mcp").and_then(|value| value.as_object()) else {
        return false;
    };
    mcp.iter().any(|(key, value)| match key.as_str() {
        // A v1 server could itself be named "servers" or "timeout".
        "servers" => value.as_object().is_none_or(|servers| {
            servers
                .values()
                .any(|server| !server.is_object() || server.get("enabled").is_some())
        }),
        "timeout" => value.as_object().is_none_or(|timeouts| {
            timeouts
                .keys()
                .any(|k| !matches!(k.as_str(), "startup" | "catalog" | "execution"))
        }),
        _ => true,
    })
}

/// Plans or applies key-level merges and unmerges for a single JSON/TOML config file.
///
/// Conflict safety rules:
/// - If an existing key on disk is NOT in `prev_owned_keys` (user-owned) OR its current canonical
///   value hash differs from `prev_owned_keys.value_hash` (user-modified), emit
///   [`SyncActionKind::ConflictLocalModified`] and preserve BOTH the user's disk value and any
///   previous [`OwnedKeyEntry`].
/// - If absent or matching `prev_owned_keys.value_hash`, insert/update cleanly and record the new
///   [`OwnedKeyEntry`].
/// - On removal (previously owned key absent from `desired_patches`), delete ONLY keys whose
///   current on-disk hash still matches `prev_owned_keys.value_hash`; otherwise skip with
///   [`SyncActionKind::ConflictLocalModified`] and preserve the user's disk value and previous
///   [`OwnedKeyEntry`].
/// - Unowned sibling keys are always preserved, and writes are performed atomically via
///   `pa_core::fs_guard::atomic_write_bytes`.
pub fn merge_config_file(
    primary_folder: &Path,
    target_rel_path: &str,
    format: ConfigFormat,
    prev_owned_keys: &[OwnedKeyEntry],
    desired_patches: &[&DesiredConfigPatch],
    dry_run: bool,
) -> CoreResult<ConfigFileMergeResult> {
    let (mut result, output) = prepare_config_file(
        primary_folder,
        target_rel_path,
        format,
        prev_owned_keys,
        desired_patches,
    )?;
    if !dry_run && let Some(bytes) = output {
        let path = validate_relative_config_path(primary_folder, target_rel_path)?;
        atomic_write_bytes(&path, &bytes)?;
        result.wrote_file = true;
    }
    Ok(result)
}

pub(crate) fn prepare_config_file(
    primary_folder: &Path,
    target_rel_path: &str,
    format: ConfigFormat,
    prev_owned_keys: &[OwnedKeyEntry],
    desired_patches: &[&DesiredConfigPatch],
) -> CoreResult<(ConfigFileMergeResult, Option<Vec<u8>>)> {
    let full_path = validate_relative_config_path(primary_folder, target_rel_path)?;

    if let Ok(meta) = fs::symlink_metadata(&full_path)
        && meta.file_type().is_symlink()
    {
        return Err(CoreError::ConfigMerge {
            path: full_path,
            message: "refusing to merge into symlinked config file".to_string(),
        });
    }

    let prev_map: BTreeMap<String, String> = prev_owned_keys
        .iter()
        .map(|entry| (entry.key_path.clone(), entry.value_hash.clone()))
        .collect();

    let mut desired_map: BTreeMap<String, (Vec<String>, ParsedConfigValue, String)> =
        BTreeMap::new();
    for patch_group in desired_patches {
        if patch_group.format != format {
            return Err(CoreError::ConfigMerge {
                path: full_path,
                message: format!(
                    "conflicting config formats for `{target_rel_path}` in component `{}`",
                    patch_group.component_id
                ),
            });
        }
        for kp in &patch_group.patches {
            let segments = parse_key_segments(format, &kp.key_path)?;
            let parsed_val = parse_patch_value(format, &full_path, &kp.serialized_value)?;
            let hash = parsed_val.canonical_hash();
            if let Some((_, _, existing_hash)) = desired_map.get(&kp.key_path)
                && existing_hash != &hash
            {
                return Err(CoreError::ConfigMerge {
                    path: full_path,
                    message: format!(
                        "conflicting desired patches for key `{}` in `{target_rel_path}`",
                        kp.key_path
                    ),
                });
            }
            desired_map.insert(kp.key_path.clone(), (segments, parsed_val, hash));
        }
    }

    let file_existed = full_path.exists();
    let mut doc = if file_existed {
        if !full_path.is_file() {
            return Err(CoreError::ConfigMerge {
                path: full_path,
                message: "config target exists and is not a regular file".to_string(),
            });
        }
        let raw = fs::read_to_string(&full_path).map_err(|source| CoreError::Io {
            path: full_path.clone(),
            source,
        })?;
        ConfigDocument::parse(format, &full_path, &raw)?
    } else {
        ConfigDocument::empty(format)
    };

    // A v1 entry and a v2 entry can refer to the same server despite having
    // different ownership keys. Check the parsed target before any prune or write.
    if full_path
        .file_name()
        .is_some_and(|name| name == "opencode.json")
        && desired_map
            .keys()
            .any(|key| key.starts_with("/mcp/servers/"))
        && let ConfigDocument::Json(root) = &doc
        && has_legacy_opencode_config(root)
    {
        return Err(CoreError::ConfigMerge {
            path: full_path,
            message: "Legacy OpenCode configuration detected. Migrate permission and direct MCP entries to v2 before syncing.".into(),
        });
    }

    // Snapshot original disk document so overlapping ancestor/descendant keys evaluate
    // against the true pre-mutation state rather than earlier loop iterations.
    let original_doc = doc.clone();

    let mut all_keys = BTreeSet::new();
    all_keys.extend(prev_map.keys().cloned());
    all_keys.extend(desired_map.keys().cloned());

    let mut changes = Vec::with_capacity(all_keys.len());
    let mut skipped_conflicts = Vec::new();
    let mut owned_keys = Vec::new();
    let mut needs_write = false;

    for key_path in all_keys {
        let prev_hash = prev_map.get(&key_path).cloned();
        let desired_entry = desired_map.remove(&key_path);

        let segments = match (&desired_entry, prev_hash.as_ref()) {
            (Some((segs, _, _)), _) => segs.clone(),
            (None, Some(_)) => parse_key_segments(format, &key_path)?,
            (None, None) => unreachable!(),
        };

        let disk_hash = original_doc.disk_hash_at(&segments);

        match (desired_entry, disk_hash, prev_hash) {
            // Desired key absent on disk -> Create
            (Some((_, parsed_val, want_hash)), None, prev_h) => {
                doc.set_at(&segments, parsed_val, &full_path)?;
                needs_write = true;
                owned_keys.push(OwnedKeyEntry {
                    key_path: key_path.clone(),
                    value_hash: want_hash.clone(),
                });
                changes.push(PlannedKeyMerge {
                    key_path,
                    action: SyncActionKind::Create,
                    previous_hash: prev_h,
                    desired_hash: Some(want_hash),
                    current_disk_hash: None,
                });
            }
            // Desired key already on disk, NOT previously owned -> User-owned conflict
            (Some((_, _, want_hash)), Some(cur_hash), None) => {
                skipped_conflicts.push(key_path.clone());
                changes.push(PlannedKeyMerge {
                    key_path,
                    action: SyncActionKind::ConflictLocalModified,
                    previous_hash: None,
                    desired_hash: Some(want_hash),
                    current_disk_hash: Some(cur_hash),
                });
            }
            // Desired key already on disk, previously owned, disk modified -> Conflict
            (Some((_, _, want_hash)), Some(cur_hash), Some(prev_h)) if cur_hash != prev_h => {
                skipped_conflicts.push(key_path.clone());
                owned_keys.push(OwnedKeyEntry {
                    key_path: key_path.clone(),
                    value_hash: prev_h.clone(),
                });
                changes.push(PlannedKeyMerge {
                    key_path,
                    action: SyncActionKind::ConflictLocalModified,
                    previous_hash: Some(prev_h),
                    desired_hash: Some(want_hash),
                    current_disk_hash: Some(cur_hash),
                });
            }
            // Desired key on disk, matches prev_hash and desired_hash -> Unchanged
            (Some((_, _, want_hash)), Some(cur_hash), Some(prev_h)) if want_hash == cur_hash => {
                owned_keys.push(OwnedKeyEntry {
                    key_path: key_path.clone(),
                    value_hash: want_hash.clone(),
                });
                changes.push(PlannedKeyMerge {
                    key_path,
                    action: SyncActionKind::Unchanged,
                    previous_hash: Some(prev_h),
                    desired_hash: Some(want_hash),
                    current_disk_hash: Some(cur_hash),
                });
            }
            // Desired key on disk, matches prev_hash, differs from desired_hash -> Update
            (Some((_, parsed_val, want_hash)), Some(cur_hash), Some(prev_h)) => {
                doc.set_at(&segments, parsed_val, &full_path)?;
                needs_write = true;
                owned_keys.push(OwnedKeyEntry {
                    key_path: key_path.clone(),
                    value_hash: want_hash.clone(),
                });
                changes.push(PlannedKeyMerge {
                    key_path,
                    action: SyncActionKind::Update,
                    previous_hash: Some(prev_h),
                    desired_hash: Some(want_hash),
                    current_disk_hash: Some(cur_hash),
                });
            }
            // Removal: key no longer desired and already absent on disk
            (None, None, prev_h) => {
                changes.push(PlannedKeyMerge {
                    key_path,
                    action: SyncActionKind::Unchanged,
                    previous_hash: prev_h,
                    desired_hash: None,
                    current_disk_hash: None,
                });
            }
            // Removal: key no longer desired, on disk and unmodified -> Remove
            (None, Some(cur_hash), Some(prev_h)) if cur_hash == prev_h => {
                if doc.remove_at(&segments) {
                    needs_write = true;
                }
                changes.push(PlannedKeyMerge {
                    key_path,
                    action: SyncActionKind::Remove,
                    previous_hash: Some(prev_h),
                    desired_hash: None,
                    current_disk_hash: Some(cur_hash),
                });
            }
            // Removal: key no longer desired, user modified on disk -> Conflict, preserve
            (None, Some(cur_hash), Some(prev_h)) => {
                skipped_conflicts.push(key_path.clone());
                owned_keys.push(OwnedKeyEntry {
                    key_path: key_path.clone(),
                    value_hash: prev_h.clone(),
                });
                changes.push(PlannedKeyMerge {
                    key_path,
                    action: SyncActionKind::ConflictLocalModified,
                    previous_hash: Some(prev_h),
                    desired_hash: None,
                    current_disk_hash: Some(cur_hash),
                });
            }
            (None, Some(_), None) => unreachable!(),
        }
    }

    let output = if needs_write {
        Some(doc.serialize(&full_path)?.into_bytes())
    } else {
        None
    };
    Ok((
        ConfigFileMergeResult {
            target_rel_path: target_rel_path.to_string(),
            format,
            changes,
            wrote_file: false,
            skipped_conflicts,
            owned_keys,
        },
        output,
    ))
}

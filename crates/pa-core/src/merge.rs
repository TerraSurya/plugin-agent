use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{CoreError, CoreResult};
use crate::fs_guard::{atomic_write_bytes, validate_relative_path};
use crate::model::{InjectionMode, OwnedKeyEntry, RiskTier};
use crate::sync::{SyncActionKind, sha256_hex};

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
enum ParsedConfigValue {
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

/// Computes canonical SHA-256 hex digest of a JSON value, independent of whitespace or key order.
pub fn canonical_json_hash(value: &serde_json::Value) -> String {
    let mut buf = String::new();
    write_canonical_json(value, &mut buf);
    sha256_hex(buf.as_bytes())
}

fn write_canonical_json(value: &serde_json::Value, out: &mut String) {
    match value {
        serde_json::Value::Null => out.push_str("null"),
        serde_json::Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        serde_json::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                out.push_str(&i.to_string());
            } else if let Some(u) = n.as_u64() {
                out.push_str(&u.to_string());
            } else if let Some(f) = n.as_f64() {
                if !f.is_finite() || f == 0.0 {
                    out.push('0');
                } else if f.fract() == 0.0 && f >= i64::MIN as f64 && f < -(i64::MIN as f64) {
                    out.push_str(&(f as i64).to_string());
                } else {
                    out.push_str(&format!("{f}"));
                }
            } else if let Ok(s) = serde_json::to_string(n) {
                out.push_str(&s);
            }
        }
        serde_json::Value::String(s) => {
            if let Ok(escaped) = serde_json::to_string(s) {
                out.push_str(&escaped);
            }
        }
        serde_json::Value::Array(items) => {
            out.push('[');
            for (idx, item) in items.iter().enumerate() {
                if idx > 0 {
                    out.push(',');
                }
                write_canonical_json(item, out);
            }
            out.push(']');
        }
        serde_json::Value::Object(map) => {
            let sorted: BTreeMap<&str, &serde_json::Value> =
                map.iter().map(|(k, v)| (k.as_str(), v)).collect();
            out.push('{');
            for (idx, (k, v)) in sorted.into_iter().enumerate() {
                if idx > 0 {
                    out.push(',');
                }
                if let Ok(escaped_key) = serde_json::to_string(k) {
                    out.push_str(&escaped_key);
                }
                out.push(':');
                write_canonical_json(v, out);
            }
            out.push('}');
        }
    }
}

/// Computes canonical SHA-256 hex digest of a TOML value, independent of table syntax, comments,
/// whitespace, or key insertion order.
pub fn canonical_toml_hash(value: &toml::Value) -> String {
    let mut buf = String::new();
    write_canonical_toml(value, &mut buf);
    sha256_hex(buf.as_bytes())
}

fn write_canonical_toml(value: &toml::Value, out: &mut String) {
    use std::fmt::Write;

    match value {
        toml::Value::String(s) => {
            out.push_str("s:");
            if let Ok(escaped) = serde_json::to_string(s) {
                out.push_str(&escaped);
            }
        }
        toml::Value::Integer(i) => {
            let _ = write!(out, "i:{i}");
        }
        toml::Value::Float(f) => {
            let norm = if *f == 0.0 { 0.0 } else { *f };
            let _ = write!(out, "f:{norm}");
        }
        toml::Value::Boolean(b) => {
            out.push_str(if *b { "b:true" } else { "b:false" });
        }
        toml::Value::Datetime(dt) => {
            let _ = write!(out, "d:{dt}");
        }
        toml::Value::Array(items) => {
            out.push('[');
            for (idx, item) in items.iter().enumerate() {
                if idx > 0 {
                    out.push(',');
                }
                write_canonical_toml(item, out);
            }
            out.push(']');
        }
        toml::Value::Table(map) => {
            let sorted: BTreeMap<&str, &toml::Value> =
                map.iter().map(|(k, v)| (k.as_str(), v)).collect();
            out.push('{');
            for (idx, (k, v)) in sorted.into_iter().enumerate() {
                if idx > 0 {
                    out.push(',');
                }
                if let Ok(escaped_key) = serde_json::to_string(k) {
                    out.push_str(&escaped_key);
                }
                out.push(':');
                write_canonical_toml(v, out);
            }
            out.push('}');
        }
    }
}

/// Parses a serialized config patch value according to `format` and returns its canonical hash.
pub fn canonical_value_hash(format: ConfigFormat, serialized_value: &str) -> CoreResult<String> {
    let parsed = parse_patch_value(format, Path::new("<memory>"), serialized_value)?;
    Ok(parsed.canonical_hash())
}

fn parse_patch_value(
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

/// Parses an RFC 6901 JSON Pointer (`/mcpServers/foo`, `/hooks/PreToolUse`, handling `~1`/`~0`).
///
/// Rejects empty pointers (`""`), non-slash-prefixed strings, and invalid `~` escape sequences.
/// `"/"` resolves to the single empty-string key `[""]`.
pub fn parse_json_pointer(pointer: &str) -> CoreResult<Vec<String>> {
    if !pointer.starts_with('/') {
        return Err(CoreError::InvalidKeyPath(pointer.to_string()));
    }
    let mut segments = Vec::new();
    for raw_seg in pointer[1..].split('/') {
        let mut unescaped = String::with_capacity(raw_seg.len());
        let mut chars = raw_seg.chars();
        while let Some(ch) = chars.next() {
            if ch == '~' {
                match chars.next() {
                    Some('0') => unescaped.push('~'),
                    Some('1') => unescaped.push('/'),
                    _ => return Err(CoreError::InvalidKeyPath(pointer.to_string())),
                }
            } else {
                unescaped.push(ch);
            }
        }
        segments.push(unescaped);
    }
    Ok(segments)
}

/// Parses a dotted TOML key path (`mcp_servers.foo` or `mcp_servers."foo.bar"`).
pub fn parse_toml_path(path: &str) -> CoreResult<Vec<String>> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err(CoreError::InvalidKeyPath(path.to_string()));
    }

    let mut segments = Vec::new();
    let mut chars = trimmed.chars().peekable();

    loop {
        let seg = match chars.peek().copied() {
            Some('"') => {
                chars.next();
                let mut out = String::new();
                let mut closed = false;
                while let Some(ch) = chars.next() {
                    match ch {
                        '"' => {
                            closed = true;
                            break;
                        }
                        '\\' => match chars.next() {
                            Some('"') => out.push('"'),
                            Some('\\') => out.push('\\'),
                            Some('b') => out.push('\u{0008}'),
                            Some('f') => out.push('\u{000C}'),
                            Some('n') => out.push('\n'),
                            Some('r') => out.push('\r'),
                            Some('t') => out.push('\t'),
                            Some('u') => {
                                let ch = parse_toml_unicode_escape(&mut chars, 4, path)?;
                                out.push(ch);
                            }
                            Some('U') => {
                                let ch = parse_toml_unicode_escape(&mut chars, 8, path)?;
                                out.push(ch);
                            }
                            _ => return Err(CoreError::InvalidKeyPath(path.to_string())),
                        },
                        other => out.push(other),
                    }
                }
                if !closed {
                    return Err(CoreError::InvalidKeyPath(path.to_string()));
                }
                out
            }
            Some('\'') => {
                chars.next();
                let mut out = String::new();
                let mut closed = false;
                for ch in chars.by_ref() {
                    if ch == '\'' {
                        closed = true;
                        break;
                    }
                    out.push(ch);
                }
                if !closed {
                    return Err(CoreError::InvalidKeyPath(path.to_string()));
                }
                out
            }
            Some(_) => {
                let mut out = String::new();
                while let Some(&ch) = chars.peek() {
                    if ch == '.' {
                        break;
                    }
                    if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
                        out.push(ch);
                        chars.next();
                    } else {
                        return Err(CoreError::InvalidKeyPath(path.to_string()));
                    }
                }
                if out.is_empty() {
                    return Err(CoreError::InvalidKeyPath(path.to_string()));
                }
                out
            }
            None => return Err(CoreError::InvalidKeyPath(path.to_string())),
        };

        segments.push(seg);

        match chars.next() {
            None => break,
            Some('.') => {
                if chars.peek().is_none() {
                    return Err(CoreError::InvalidKeyPath(path.to_string()));
                }
            }
            Some(_) => return Err(CoreError::InvalidKeyPath(path.to_string())),
        }
    }

    Ok(segments)
}

fn parse_toml_unicode_escape(
    chars: &mut std::iter::Peekable<std::str::Chars<'_>>,
    digits: usize,
    raw_path: &str,
) -> CoreResult<char> {
    let mut val = 0u32;
    for _ in 0..digits {
        let Some(ch) = chars.next() else {
            return Err(CoreError::InvalidKeyPath(raw_path.to_string()));
        };
        let Some(d) = ch.to_digit(16) else {
            return Err(CoreError::InvalidKeyPath(raw_path.to_string()));
        };
        val = (val << 4) | d;
    }
    char::from_u32(val).ok_or_else(|| CoreError::InvalidKeyPath(raw_path.to_string()))
}

fn parse_key_segments(format: ConfigFormat, key_path: &str) -> CoreResult<Vec<String>> {
    match format {
        ConfigFormat::Json => parse_json_pointer(key_path),
        ConfigFormat::Toml => parse_toml_path(key_path),
    }
}

fn validate_relative_config_path(
    primary_folder: &Path,
    target_rel_path: &str,
) -> CoreResult<std::path::PathBuf> {
    validate_relative_path(primary_folder, target_rel_path).map_err(|err| CoreError::ConfigMerge {
        path: primary_folder.join(target_rel_path),
        message: err.to_string(),
    })
}

fn get_json_at<'a>(
    root: &'a serde_json::Value,
    segments: &[String],
) -> Option<&'a serde_json::Value> {
    let mut cur = root;
    for seg in segments {
        match cur {
            serde_json::Value::Object(map) => {
                cur = map.get(seg)?;
            }
            _ => return None,
        }
    }
    Some(cur)
}

fn set_json_at(
    root: &mut serde_json::Value,
    segments: &[String],
    value: serde_json::Value,
    file_path: &Path,
) -> CoreResult<()> {
    let mut cur = root;
    for seg in &segments[..segments.len() - 1] {
        let map = cur.as_object_mut().ok_or_else(|| CoreError::ConfigMerge {
            path: file_path.to_path_buf(),
            message: format!("intermediate JSON segment `{seg}` parent is not an object"),
        })?;
        cur = map
            .entry(seg.clone())
            .or_insert_with(|| serde_json::Value::Object(serde_json::Map::new()));
        if !cur.is_object() {
            return Err(CoreError::ConfigMerge {
                path: file_path.to_path_buf(),
                message: format!("existing JSON key `{seg}` is not an object"),
            });
        }
    }
    let leaf = &segments[segments.len() - 1];
    let map = cur.as_object_mut().ok_or_else(|| CoreError::ConfigMerge {
        path: file_path.to_path_buf(),
        message: format!("parent of JSON key `{leaf}` is not an object"),
    })?;
    map.insert(leaf.clone(), value);
    Ok(())
}

fn remove_json_at(root: &mut serde_json::Value, segments: &[String]) -> bool {
    let Some(map) = root.as_object_mut() else {
        return false;
    };
    if segments.len() == 1 {
        return map.remove(&segments[0]).is_some();
    }
    let Some(child) = map.get_mut(&segments[0]) else {
        return false;
    };
    remove_json_at(child, &segments[1..])
}

fn get_toml_at<'a>(root: &'a toml::Value, segments: &[String]) -> Option<&'a toml::Value> {
    let mut cur = root;
    for seg in segments {
        match cur {
            toml::Value::Table(table) => {
                cur = table.get(seg)?;
            }
            _ => return None,
        }
    }
    Some(cur)
}

fn set_toml_at(
    root: &mut toml::Value,
    segments: &[String],
    value: toml::Value,
    file_path: &Path,
) -> CoreResult<()> {
    let mut cur = root;
    for seg in &segments[..segments.len() - 1] {
        let table = cur.as_table_mut().ok_or_else(|| CoreError::ConfigMerge {
            path: file_path.to_path_buf(),
            message: format!("intermediate TOML segment `{seg}` parent is not a table"),
        })?;
        cur = table
            .entry(seg.clone())
            .or_insert_with(|| toml::Value::Table(toml::map::Map::new()));
        if !cur.is_table() {
            return Err(CoreError::ConfigMerge {
                path: file_path.to_path_buf(),
                message: format!("existing TOML key `{seg}` is not a table"),
            });
        }
    }
    let leaf = &segments[segments.len() - 1];
    let table = cur.as_table_mut().ok_or_else(|| CoreError::ConfigMerge {
        path: file_path.to_path_buf(),
        message: format!("parent of TOML key `{leaf}` is not a table"),
    })?;
    table.insert(leaf.clone(), value);
    Ok(())
}

fn remove_toml_at(root: &mut toml::Value, segments: &[String]) -> bool {
    let Some(table) = root.as_table_mut() else {
        return false;
    };
    if segments.len() == 1 {
        return table.remove(&segments[0]).is_some();
    }
    let Some(child) = table.get_mut(&segments[0]) else {
        return false;
    };
    remove_toml_at(child, &segments[1..])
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(label: &str) -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("time")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "pa-core-merge-{label}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    fn make_patch(
        comp: &str,
        rel: &str,
        format: ConfigFormat,
        patches: Vec<ConfigKeyPatch>,
    ) -> DesiredConfigPatch {
        DesiredConfigPatch {
            component_id: comp.to_string(),
            source_id: "src".to_string(),
            source_url: "https://example.invalid/repo".to_string(),
            commit_sha: "abc1234".to_string(),
            risk_tier: RiskTier::Tier2Runtime,
            mode: InjectionMode::TeamCommitted,
            target_rel_path: rel.to_string(),
            format,
            patches,
        }
    }

    #[test]
    fn opencode_v2_sync_preserves_legacy_targets_and_v2_siblings() {
        let root = temp_dir("opencode-v2");
        let rel = "opencode.json";
        let file = root.join(rel);
        let patch = make_patch(
            "demo",
            rel,
            ConfigFormat::Json,
            vec![ConfigKeyPatch {
                key_path: "/mcp/servers/demo".into(),
                serialized_value: r#"{"type":"local","command":["pa"],"disabled":false}"#.into(),
            }],
        );
        for legacy in [
            r#"{"permission":{"read":"deny"}}"#,
            r#"{"mcp":{"demo":{"command":["pa"],"enabled":false}}}"#,
            r#"{"mcp":{"servers":{"type":"local","command":["old"]}}}"#,
        ] {
            fs::write(&file, legacy).unwrap();
            for dry_run in [true, false] {
                let err =
                    merge_config_file(&root, rel, ConfigFormat::Json, &[], &[&patch], dry_run)
                        .unwrap_err();
                assert!(err.to_string().contains("Legacy OpenCode"));
                assert_eq!(fs::read_to_string(&file).unwrap(), legacy);
            }
        }
        let original = serde_json::json!({"permissions":[],"mcp":{"timeout":{"catalog":1500},"servers":{"other":{"disabled":true}}}});
        fs::write(&file, original.to_string()).unwrap();
        merge_config_file(&root, rel, ConfigFormat::Json, &[], &[&patch], false).unwrap();
        let mut result: serde_json::Value =
            serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
        assert_eq!(result["mcp"]["servers"]["demo"]["disabled"], false);
        result["mcp"]["servers"]
            .as_object_mut()
            .unwrap()
            .remove("demo");
        assert_eq!(result, original);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn json_pointer_and_toml_path_parsing() {
        assert_eq!(
            parse_json_pointer("/mcpServers/foo~1bar~0baz").unwrap(),
            vec!["mcpServers", "foo/bar~baz"]
        );
        assert!(parse_json_pointer("").is_err());
        assert!(parse_json_pointer("mcpServers/foo").is_err());
        assert!(parse_json_pointer("/mcpServers/bad~2").is_err());

        assert_eq!(
            parse_toml_path("mcp_servers.foo-bar").unwrap(),
            vec!["mcp_servers", "foo-bar"]
        );
        assert_eq!(
            parse_toml_path(r#"mcp_servers."a.b".'c.d'"#).unwrap(),
            vec!["mcp_servers", "a.b", "c.d"]
        );
        assert!(parse_toml_path("").is_err());
        assert!(parse_toml_path(".foo").is_err());
        assert!(parse_toml_path("foo.").is_err());
        assert!(parse_toml_path("foo..bar").is_err());
    }

    #[test]
    fn canonical_hashing_ignores_formatting_and_key_order() {
        let h1 = canonical_value_hash(ConfigFormat::Json, r#"{"b": 2, "a": 1}"#).unwrap();
        let h2 = canonical_value_hash(ConfigFormat::Json, "{\n  \"a\": 1,\n  \"b\": 2\n}").unwrap();
        assert_eq!(h1, h2);

        let t1 =
            canonical_value_hash(ConfigFormat::Toml, "command = \"npx\"\nargs = [\"-y\"]").unwrap();
        let t2 = canonical_value_hash(ConfigFormat::Toml, r#"{ args = ["-y"], command = "npx" }"#)
            .unwrap();
        assert_eq!(t1, t2);
    }

    #[test]
    fn json_merge_protects_user_keys_and_prunes_on_uninstall() {
        let root = temp_dir("json-merge");
        let mcp_path = root.join(".mcp.json");
        fs::write(
            &mcp_path,
            r#"{
  "mcpServers": {
    "user-custom": { "command": "python3", "args": ["srv.py"] }
  }
}
"#,
        )
        .unwrap();

        let p1 = make_patch(
            "comp-a",
            ".mcp.json",
            ConfigFormat::Json,
            vec![ConfigKeyPatch {
                key_path: "/mcpServers/plugin-srv".to_string(),
                serialized_value: r#"{"command":"npx","args":["-y","srv"]}"#.to_string(),
            }],
        );

        let res1 =
            merge_config_file(&root, ".mcp.json", ConfigFormat::Json, &[], &[&p1], false).unwrap();
        assert!(res1.wrote_file);
        assert!(res1.skipped_conflicts.is_empty());
        assert_eq!(res1.owned_keys.len(), 1);

        let disk_v1: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&mcp_path).unwrap()).unwrap();
        assert!(disk_v1["mcpServers"]["user-custom"].is_object());
        assert_eq!(disk_v1["mcpServers"]["plugin-srv"]["command"], "npx");

        // Attempting to overwrite user-owned key triggers ConflictLocalModified and preserves disk.
        let p_conflict = make_patch(
            "comp-user",
            ".mcp.json",
            ConfigFormat::Json,
            vec![ConfigKeyPatch {
                key_path: "/mcpServers/user-custom".to_string(),
                serialized_value: r#"{"command":"node"}"#.to_string(),
            }],
        );
        let res_conflict = merge_config_file(
            &root,
            ".mcp.json",
            ConfigFormat::Json,
            &res1.owned_keys,
            &[&p1, &p_conflict],
            false,
        )
        .unwrap();
        assert_eq!(
            res_conflict.skipped_conflicts,
            vec!["/mcpServers/user-custom"]
        );
        let disk_after_conflict: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&mcp_path).unwrap()).unwrap();
        assert_eq!(
            disk_after_conflict["mcpServers"]["user-custom"]["command"],
            "python3"
        );

        // Uninstall plugin-srv -> removes only plugin-srv, keeps user-custom.
        let res_uninstall = merge_config_file(
            &root,
            ".mcp.json",
            ConfigFormat::Json,
            &res1.owned_keys,
            &[],
            false,
        )
        .unwrap();
        assert!(res_uninstall.wrote_file);
        assert!(res_uninstall.owned_keys.is_empty());
        let disk_final: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&mcp_path).unwrap()).unwrap();
        assert!(disk_final["mcpServers"]["user-custom"].is_object());
        assert!(disk_final["mcpServers"].get("plugin-srv").is_none());

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn toml_merge_preserves_modified_owned_key_and_siblings() {
        let root = temp_dir("toml-merge");
        let cfg_path = root.join(".codex").join("config.toml");
        fs::create_dir_all(cfg_path.parent().unwrap()).unwrap();
        fs::write(
            &cfg_path,
            "model = \"gpt-5\"\n\n[mcp_servers.existing]\ncommand = \"uvx\"\n",
        )
        .unwrap();

        let p = make_patch(
            "codex-mcp",
            ".codex/config.toml",
            ConfigFormat::Toml,
            vec![ConfigKeyPatch {
                key_path: "mcp_servers.plugin_srv".to_string(),
                serialized_value: "command = \"npx\"\nargs = [\"-y\", \"pkg\"]".to_string(),
            }],
        );
        let res1 = merge_config_file(
            &root,
            ".codex/config.toml",
            ConfigFormat::Toml,
            &[],
            &[&p],
            false,
        )
        .unwrap();
        assert!(res1.wrote_file);

        // User modifies plugin_srv on disk.
        let mut raw = fs::read_to_string(&cfg_path).unwrap();
        raw = raw.replace("\"npx\"", "\"bunx\"");
        fs::write(&cfg_path, raw).unwrap();

        // Uninstall must NOT delete user-modified plugin_srv, and preserves prev_owned hash.
        let res2 = merge_config_file(
            &root,
            ".codex/config.toml",
            ConfigFormat::Toml,
            &res1.owned_keys,
            &[],
            false,
        )
        .unwrap();
        assert!(!res2.wrote_file);
        assert_eq!(res2.skipped_conflicts, vec!["mcp_servers.plugin_srv"]);
        assert_eq!(res2.owned_keys, res1.owned_keys);
        let disk_raw = fs::read_to_string(&cfg_path).unwrap();
        assert!(disk_raw.contains("bunx"));
        assert!(disk_raw.contains("existing"));
        assert!(disk_raw.contains("gpt-5"));

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn dry_run_reports_wrote_file_false_and_preserves_empty_parent_on_remove() {
        let root = temp_dir("dry-run-and-empty-parent");
        let mcp_path = root.join(".mcp.json");
        fs::write(&mcp_path, r#"{"mcpServers":{}}"#).unwrap();

        let p = make_patch(
            "srv",
            ".mcp.json",
            ConfigFormat::Json,
            vec![ConfigKeyPatch {
                key_path: "/mcpServers/alpha".to_string(),
                serialized_value: r#"{"command":"npx"}"#.to_string(),
            }],
        );

        let dry =
            merge_config_file(&root, ".mcp.json", ConfigFormat::Json, &[], &[&p], true).unwrap();
        assert!(!dry.wrote_file);
        assert_eq!(dry.changes[0].action, SyncActionKind::Create);
        let after_dry: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&mcp_path).unwrap()).unwrap();
        assert!(after_dry["mcpServers"].get("alpha").is_none());

        let applied =
            merge_config_file(&root, ".mcp.json", ConfigFormat::Json, &[], &[&p], false).unwrap();
        assert!(applied.wrote_file);

        let removed = merge_config_file(
            &root,
            ".mcp.json",
            ConfigFormat::Json,
            &applied.owned_keys,
            &[],
            false,
        )
        .unwrap();
        assert!(removed.wrote_file);
        let after_remove: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&mcp_path).unwrap()).unwrap();
        assert!(after_remove["mcpServers"].is_object());
        assert!(after_remove["mcpServers"].as_object().unwrap().is_empty());

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn snapshot_prevents_overlapping_key_mutation_leak() {
        let root = temp_dir("snapshot-overlap");
        let mcp_path = root.join(".mcp.json");
        fs::write(&mcp_path, r#"{"mcpServers":{"user":{"command":"node"}}}"#).unwrap();

        let p_parent = make_patch(
            "parent",
            ".mcp.json",
            ConfigFormat::Json,
            vec![ConfigKeyPatch {
                key_path: "/mcpServers/srv".to_string(),
                serialized_value: r#"{"command":"npx"}"#.to_string(),
            }],
        );
        let p_child = make_patch(
            "child",
            ".mcp.json",
            ConfigFormat::Json,
            vec![ConfigKeyPatch {
                key_path: "/mcpServers/srv/args".to_string(),
                serialized_value: r#"["-y"]"#.to_string(),
            }],
        );
        // Against the pre-mutation snapshot, `/mcpServers/srv` does not exist yet so
        // `/mcpServers/srv/args` is evaluated as Create rather than ConflictLocalModified.
        let res = merge_config_file(
            &root,
            ".mcp.json",
            ConfigFormat::Json,
            &[],
            &[&p_parent, &p_child],
            true,
        )
        .unwrap();
        assert!(res.skipped_conflicts.is_empty());
        assert!(
            res.changes
                .iter()
                .all(|c| c.action == SyncActionKind::Create)
        );

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn rfc6901_root_empty_key_toml_escapes_and_json_numeric_normalization() {
        assert_eq!(parse_json_pointer("/").unwrap(), vec![""]);
        assert!(parse_json_pointer("").is_err());

        assert_eq!(
            parse_toml_path(r#"mcp_servers."".'a'."\u0041\U00000042\b\f""#).unwrap(),
            vec!["mcp_servers", "", "a", "AB\u{0008}\u{000C}"]
        );
        assert!(parse_toml_path(r#"mcp_servers."\uZZZZ""#).is_err());
        assert!(parse_toml_path(r#"mcp_servers."\U00110000""#).is_err());

        let h_int = canonical_value_hash(ConfigFormat::Json, "1").unwrap();
        let h_flt = canonical_value_hash(ConfigFormat::Json, "1.0").unwrap();
        let h_exp = canonical_value_hash(ConfigFormat::Json, "1e0").unwrap();
        assert_eq!(h_int, h_flt);
        assert_eq!(h_int, h_exp);

        let h_zero = canonical_value_hash(ConfigFormat::Json, "0").unwrap();
        let h_fzero = canonical_value_hash(ConfigFormat::Json, "0.0").unwrap();
        let h_nzero = canonical_value_hash(ConfigFormat::Json, "-0.0").unwrap();
        assert_eq!(h_zero, h_fzero);
        assert_eq!(h_zero, h_nzero);
    }
}

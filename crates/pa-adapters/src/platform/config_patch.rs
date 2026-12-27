use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use pa_core::{
    ComponentKind, ConfigFormat, ConfigKeyPatch, DesiredConfigPatch, InjectionMode, PlatformTarget,
};

use crate::source::{AdapterError, AdapterResult, DiscoveredComponent};

use super::targets::{McpEntryTemplate, platform_spec};
use super::{PlatformAdapter, sanitize_component_slug, to_posix_path};

/// Builds a canonical standard MCP stdio configuration JSON value.
pub(crate) fn build_standard_stdio_mcp_value(
    command: &str,
    args: &[String],
    env: Option<&serde_json::Map<String, serde_json::Value>>,
) -> serde_json::Value {
    let mut obj = serde_json::Map::new();
    obj.insert("command".to_string(), serde_json::json!(command));
    obj.insert("args".to_string(), serde_json::json!(args));
    if let Some(env_map) = env
        && !env_map.is_empty()
    {
        obj.insert(
            "env".to_string(),
            serde_json::Value::Object(env_map.clone()),
        );
    }
    serde_json::Value::Object(obj)
}

/// Builds an OpenCode local MCP configuration JSON value (`type: "local"`,
/// `command: [...]`, optional `environment`, `disabled: false`).
pub(crate) fn build_opencode_local_mcp_value(
    command: &str,
    args: &[String],
    env: Option<&serde_json::Map<String, serde_json::Value>>,
) -> serde_json::Value {
    let mut full_cmd = Vec::with_capacity(args.len() + 1);
    full_cmd.push(command.to_string());
    full_cmd.extend(args.iter().cloned());
    let mut obj = serde_json::Map::new();
    obj.insert("type".to_string(), serde_json::json!("local"));
    obj.insert("command".to_string(), serde_json::json!(full_cmd));
    if let Some(env_map) = env
        && !env_map.is_empty()
    {
        obj.insert(
            "environment".to_string(),
            serde_json::Value::Object(env_map.clone()),
        );
    }
    obj.insert("disabled".to_string(), serde_json::json!(false));
    serde_json::Value::Object(obj)
}

/// Translates between Standard MCP (`command` string + `args` + `env`) and
/// OpenCode MCP (`type: "local"|"remote"`, `command` array, `environment`, `disabled`).
pub(crate) fn translate_mcp_server_for_target(
    target: PlatformTarget,
    val: &serde_json::Value,
    comp_id: &str,
) -> AdapterResult<serde_json::Value> {
    let invalid = |reason: &str| AdapterError::Unavailable {
        id: comp_id.to_string(),
        reason: reason.to_string(),
    };
    let obj = val
        .as_object()
        .ok_or_else(|| invalid("MCP server must be an object"))?;

    if platform_spec(target).mcp_entry_template == McpEntryTemplate::OpenCodeV2 {
        // Accept v1 sources, but never silently reactivate a disabled server.
        let disabled = match (obj.get("disabled"), obj.get("enabled")) {
            (None, None) => false,
            (Some(serde_json::Value::Bool(value)), None) => *value,
            (None, Some(serde_json::Value::Bool(value))) => !value,
            _ => return Err(invalid("Use a single boolean disabled or enabled flag")),
        };
        let mut out = if let Some(command) = obj.get("command").and_then(|v| v.as_str()) {
            if command.trim().is_empty() {
                return Err(invalid("OpenCode command must not be empty"));
            }
            let args: Vec<String> = obj
                .get("args")
                .cloned()
                .map(serde_json::from_value)
                .transpose()
                .map_err(|_| invalid("MCP args must be an array of strings"))?
                .unwrap_or_default();
            let env = obj.get("env").and_then(|v| v.as_object());
            build_opencode_local_mcp_value(command, &args, env)
        } else if let Some(command) = obj.get("command").and_then(|v| v.as_array()) {
            if command
                .first()
                .and_then(|v| v.as_str())
                .is_none_or(|s| s.trim().is_empty())
                || !command.iter().all(serde_json::Value::is_string)
            {
                return Err(invalid(
                    "OpenCode command must be a non-empty array of strings",
                ));
            }
            let mut local = val.clone();
            local["type"] = serde_json::json!("local");
            local
        } else if let Some(url) = obj.get("url").and_then(|v| v.as_str()) {
            if url.trim().is_empty() {
                return Err(invalid("OpenCode URL must not be empty"));
            }
            let mut remote = if obj.get("type").and_then(|v| v.as_str()) == Some("remote") {
                val.clone()
            } else {
                serde_json::json!({"type":"remote","url":url})
            };
            if let Some(headers) = obj.get("headers") {
                remote["headers"] = headers.clone();
            }
            remote
        } else {
            return Err(invalid("OpenCode server requires a command or URL"));
        };
        if let Some(map) = out.as_object_mut() {
            map.remove("enabled");
        }
        out["disabled"] = serde_json::json!(disabled);
        return Ok(out);
    }

    // OpenCode -> Standard translation when targeting non-OpenCode platforms.
    if let Some(cmd_arr) = obj.get("command").and_then(|c| c.as_array()) {
        if cmd_arr.is_empty() {
            return Err(AdapterError::Unavailable {
                id: comp_id.to_string(),
                reason: "OpenCode MCP `command` array cannot be empty".to_string(),
            });
        }
        let mut iter = cmd_arr.iter();
        let command =
            iter.next()
                .and_then(|v| v.as_str())
                .ok_or_else(|| AdapterError::Unavailable {
                    id: comp_id.to_string(),
                    reason: "OpenCode MCP `command[0]` must be a string".to_string(),
                })?;
        let mut args = Vec::new();
        for item in iter {
            let s = item.as_str().ok_or_else(|| AdapterError::Unavailable {
                id: comp_id.to_string(),
                reason: "OpenCode MCP `command` elements must be strings".to_string(),
            })?;
            args.push(s.to_string());
        }
        let env = obj
            .get("environment")
            .or_else(|| obj.get("env"))
            .and_then(|e| e.as_object());
        return Ok(build_standard_stdio_mcp_value(command, &args, env));
    }

    if obj.get("type").and_then(|t| t.as_str()) == Some("remote")
        && let Some(url) = obj.get("url").and_then(|u| u.as_str())
    {
        let mut out = serde_json::Map::new();
        out.insert("url".to_string(), serde_json::json!(url));
        if let Some(headers) = obj.get("headers") {
            out.insert("headers".to_string(), headers.clone());
        }
        return Ok(serde_json::Value::Object(out));
    }

    Ok(val.clone())
}

/// Builds key-level JSON/TOML configuration patches for `McpServer` and `Hook` components
/// when the target platform supports config merging via [`PlatformAdapter::config_target_for`].
///
/// Returns `Ok(None)` for whole-file component kinds (`Skill`, `Rule`, `Agent`, `Command`).
pub fn collect_component_config_patch(
    adapter: &dyn PlatformAdapter,
    target_root: &Path,
    comp: &DiscoveredComponent,
    src_file: &Path,
    mode: InjectionMode,
) -> AdapterResult<Option<DesiredConfigPatch>> {
    if let Some(reason) = adapter.unsupported_reason(comp.kind) {
        return Err(AdapterError::Unavailable {
            id: comp.id.clone(),
            reason: reason.to_string(),
        });
    }

    let Some((rel_path, format)) = adapter.config_target_for(target_root, comp.kind) else {
        return Ok(None);
    };

    let meta = fs::symlink_metadata(src_file).map_err(|source| AdapterError::Io {
        path: src_file.to_path_buf(),
        source,
    })?;
    if meta.file_type().is_symlink() || !meta.file_type().is_file() {
        return Err(AdapterError::Unavailable {
            id: comp.id.clone(),
            reason: format!(
                "config patch source `{}` is a symlink or non-regular file",
                src_file.display()
            ),
        });
    }

    let raw = fs::read_to_string(src_file).map_err(|source| AdapterError::Io {
        path: src_file.to_path_buf(),
        source,
    })?;
    let ext = src_file
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase());

    let patches = match comp.kind {
        ComponentKind::McpServer => collect_mcp_patches(
            adapter.target(),
            format,
            &comp.id,
            src_file,
            ext.as_deref(),
            &raw,
        )?,
        ComponentKind::Hook => {
            collect_hook_patches(format, &comp.id, src_file, ext.as_deref(), &raw)?
        }
        _ => return Ok(None),
    };

    if patches.is_empty() {
        return Err(AdapterError::Unavailable {
            id: comp.id.clone(),
            reason: format!(
                "config source `{}` produced no mergeable key patches",
                src_file.display()
            ),
        });
    }

    Ok(Some(DesiredConfigPatch {
        component_id: comp.id.clone(),
        source_id: comp.source_id.clone(),
        source_url: comp
            .upstream
            .as_ref()
            .map(|u| u.url.clone())
            .unwrap_or_default(),
        commit_sha: String::new(),
        risk_tier: comp.risk_tier,
        mode,
        target_rel_path: to_posix_path(&rel_path),
        format,
        patches,
    }))
}

/// Combines multiple hook `DesiredConfigPatch` entries targeting the same config file
/// and event key (e.g. `.claude/settings.json` `/hooks/PreToolUse`) by concatenating
/// hook arrays safely without clobbering sibling plugins.
///
/// Event keys claimed by only a single hook keep their original `DesiredConfigPatch`
/// ownership (`component_id`) so per-component lockfile entries remain intact.
pub fn combine_hook_patches(
    patches: &[DesiredConfigPatch],
) -> AdapterResult<Vec<DesiredConfigPatch>> {
    let mut grouped: BTreeMap<(String, ConfigFormat), Vec<&DesiredConfigPatch>> = BTreeMap::new();
    for patch in patches {
        grouped
            .entry((patch.target_rel_path.clone(), patch.format))
            .or_default()
            .push(patch);
    }

    let mut out = Vec::new();
    for ((target_rel_path, format), group) in grouped {
        if group.len() == 1 {
            out.push(group[0].clone());
            continue;
        }
        // Count how many distinct patches touch each event key_path.
        let mut key_claims: BTreeMap<&str, Vec<(usize, &ConfigKeyPatch)>> = BTreeMap::new();
        for (idx, patch) in group.iter().enumerate() {
            for kp in &patch.patches {
                key_claims
                    .entry(kp.key_path.as_str())
                    .or_default()
                    .push((idx, kp));
            }
        }

        let mut single_owner_keys: BTreeMap<usize, Vec<ConfigKeyPatch>> = BTreeMap::new();
        // Group overlapping keys by the ordered list of contributing patch indices so
        // identical colliding hook sets stay together under one combined component_id.
        let mut shared_groups: BTreeMap<Vec<usize>, BTreeMap<String, Vec<serde_json::Value>>> =
            BTreeMap::new();

        for (key_path, claimants) in key_claims {
            let distinct_indices: Vec<usize> = {
                let mut set = BTreeSet::new();
                for (idx, _) in &claimants {
                    set.insert(*idx);
                }
                set.into_iter().collect()
            };
            if distinct_indices.len() == 1 {
                let idx = distinct_indices[0];
                let slot = single_owner_keys.entry(idx).or_default();
                for (_, kp) in claimants {
                    slot.push(kp.clone());
                }
                continue;
            }
            let by_key = shared_groups.entry(distinct_indices).or_default();
            let items_slot = by_key.entry(key_path.to_string()).or_default();
            for (idx, kp) in claimants {
                let patch = group[idx];
                let val: serde_json::Value =
                    serde_json::from_str(&kp.serialized_value).map_err(|err| {
                        AdapterError::Unavailable {
                            id: patch.component_id.clone(),
                            reason: format!("invalid hook JSON patch for `{}`: {err}", kp.key_path),
                        }
                    })?;
                match val {
                    serde_json::Value::Array(items) => items_slot.extend(items),
                    other => items_slot.push(other),
                }
            }
        }

        for (idx, owned_patches) in single_owner_keys {
            let orig = group[idx];
            out.push(DesiredConfigPatch {
                component_id: orig.component_id.clone(),
                source_id: orig.source_id.clone(),
                source_url: orig.source_url.clone(),
                commit_sha: orig.commit_sha.clone(),
                risk_tier: orig.risk_tier,
                mode: orig.mode,
                target_rel_path: target_rel_path.clone(),
                format,
                patches: owned_patches,
            });
        }

        for (indices, by_key) in shared_groups {
            let merged_patches: Vec<ConfigKeyPatch> = by_key
                .into_iter()
                .map(|(key_path, items)| {
                    let serialized_value = serde_json::to_string(&serde_json::Value::Array(items))
                        .map_err(|err| AdapterError::Unavailable {
                            id: target_rel_path.clone(),
                            reason: format!("failed serializing combined hook array: {err}"),
                        })?;
                    Ok(ConfigKeyPatch {
                        key_path,
                        serialized_value,
                    })
                })
                .collect::<AdapterResult<Vec<_>>>()?;

            let first = group[indices[0]];
            if indices.iter().any(|&i| group[i].mode != first.mode) {
                let ids = indices
                    .iter()
                    .map(|&i| group[i].component_id.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                return Err(AdapterError::Unavailable {
                    id: target_rel_path.clone(),
                    reason: format!(
                        "hooks targeting the same event key must share the same InjectionMode (conflicting components: {ids})"
                    ),
                });
            }
            let component_id = indices
                .iter()
                .map(|&i| group[i].component_id.as_str())
                .collect::<Vec<_>>()
                .join("+");
            let risk_tier = indices
                .iter()
                .map(|&i| group[i].risk_tier)
                .max()
                .unwrap_or(first.risk_tier);
            out.push(DesiredConfigPatch {
                component_id,
                source_id: first.source_id.clone(),
                source_url: first.source_url.clone(),
                commit_sha: first.commit_sha.clone(),
                risk_tier,
                mode: first.mode,
                target_rel_path: target_rel_path.clone(),
                format,
                patches: merged_patches,
            });
        }
    }
    Ok(out)
}

fn collect_mcp_patches(
    target: PlatformTarget,
    format: ConfigFormat,
    comp_id: &str,
    src_file: &Path,
    ext: Option<&str>,
    raw: &str,
) -> AdapterResult<Vec<ConfigKeyPatch>> {
    let slug = sanitize_component_slug(comp_id).ok_or_else(|| AdapterError::Unavailable {
        id: comp_id.to_string(),
        reason: format!("invalid MCP server slug `{comp_id}`"),
    })?;

    let parsed: serde_json::Value = match ext {
        Some("json") | None => {
            serde_json::from_str(raw).map_err(|err| AdapterError::Unavailable {
                id: comp_id.to_string(),
                reason: format!("invalid JSON in `{}`: {err}", src_file.display()),
            })?
        }
        Some("toml") => {
            let toml_val: toml::Value =
                toml::from_str(raw).map_err(|err| AdapterError::Unavailable {
                    id: comp_id.to_string(),
                    reason: format!("invalid TOML in `{}`: {err}", src_file.display()),
                })?;
            toml_value_to_json(toml_val, comp_id)?
        }
        Some(other) => {
            return Err(AdapterError::Unavailable {
                id: comp_id.to_string(),
                reason: format!(
                    "unsupported MCP config file extension `.{other}` for target `{}`",
                    target.as_str()
                ),
            });
        }
    };

    let root_map = parsed
        .as_object()
        .ok_or_else(|| AdapterError::Unavailable {
            id: comp_id.to_string(),
            reason: format!(
                "MCP config `{}` root must be an object/table",
                src_file.display()
            ),
        })?;
    if root_map.is_empty() {
        return Err(AdapterError::Unavailable {
            id: comp_id.to_string(),
            reason: format!("MCP config `{}` is empty", src_file.display()),
        });
    }

    let servers: Vec<(String, serde_json::Value)> = if let Some(container) = root_map
        .get("mcpServers")
        .or_else(|| parsed.pointer("/mcp/servers"))
        .or_else(|| root_map.get("mcp"))
        .or_else(|| root_map.get("mcp_servers"))
    {
        let map = container
            .as_object()
            .ok_or_else(|| AdapterError::Unavailable {
                id: comp_id.to_string(),
                reason: format!(
                    "MCP container in `{}` must be an object/table",
                    src_file.display()
                ),
            })?;
        if map.is_empty() {
            return Err(AdapterError::Unavailable {
                id: comp_id.to_string(),
                reason: format!("MCP container in `{}` is empty", src_file.display()),
            });
        }
        if let Some(exact) = map.get(&slug) {
            vec![(slug.clone(), exact.clone())]
        } else {
            let sorted: BTreeMap<&str, &serde_json::Value> =
                map.iter().map(|(k, v)| (k.as_str(), v)).collect();
            sorted
                .into_iter()
                .map(|(k, v)| (k.to_string(), v.clone()))
                .collect()
        }
    } else {
        vec![(slug, parsed)]
    };

    let container_key = platform_spec(target).mcp_json_container_key;
    let mut out = Vec::with_capacity(servers.len());
    for (server_id, raw_server_val) in servers {
        let translated = translate_mcp_server_for_target(target, &raw_server_val, comp_id)?;
        let (key_path, serialized_value) = match format {
            ConfigFormat::Json => {
                let key_path = format!(
                    "/{container_key}/{}",
                    escape_json_pointer_segment(&server_id)
                );
                let serialized_value = serde_json::to_string(&translated).map_err(|err| {
                    AdapterError::Unavailable {
                        id: comp_id.to_string(),
                        reason: format!("failed serializing MCP JSON value: {err}"),
                    }
                })?;
                (key_path, serialized_value)
            }
            ConfigFormat::Toml => {
                let key_path = format!("{container_key}.{}", format_toml_key_segment(&server_id));
                let serialized_value = json_value_to_toml_value(&translated, comp_id)?;
                (key_path, serialized_value)
            }
        };
        out.push(ConfigKeyPatch {
            key_path,
            serialized_value,
        });
    }
    Ok(out)
}

fn collect_hook_patches(
    format: ConfigFormat,
    comp_id: &str,
    src_file: &Path,
    ext: Option<&str>,
    raw: &str,
) -> AdapterResult<Vec<ConfigKeyPatch>> {
    if format != ConfigFormat::Json || (ext.is_some() && ext != Some("json")) {
        return Err(AdapterError::Unavailable {
            id: comp_id.to_string(),
            reason: format!(
                "hook config `{}` must be a `.json` file for key-level settings merge",
                src_file.display()
            ),
        });
    }

    let parsed: serde_json::Value =
        serde_json::from_str(raw).map_err(|err| AdapterError::Unavailable {
            id: comp_id.to_string(),
            reason: format!("invalid hook JSON in `{}`: {err}", src_file.display()),
        })?;
    let root_map = parsed
        .as_object()
        .ok_or_else(|| AdapterError::Unavailable {
            id: comp_id.to_string(),
            reason: format!("hook JSON `{}` root must be an object", src_file.display()),
        })?;
    if root_map.is_empty() {
        return Err(AdapterError::Unavailable {
            id: comp_id.to_string(),
            reason: format!("hook JSON `{}` is empty", src_file.display()),
        });
    }

    let event_map = if let Some(hooks_val) = root_map.get("hooks") {
        hooks_val
            .as_object()
            .ok_or_else(|| AdapterError::Unavailable {
                id: comp_id.to_string(),
                reason: format!(
                    "`hooks` field in `{}` must be a JSON object",
                    src_file.display()
                ),
            })?
    } else {
        root_map
    };

    if event_map.is_empty() {
        return Err(AdapterError::Unavailable {
            id: comp_id.to_string(),
            reason: format!("hook event map in `{}` is empty", src_file.display()),
        });
    }

    let sorted: BTreeMap<&str, &serde_json::Value> =
        event_map.iter().map(|(k, v)| (k.as_str(), v)).collect();
    let mut out = Vec::with_capacity(sorted.len());
    for (event, val) in sorted {
        if val.is_null() {
            return Err(AdapterError::Unavailable {
                id: comp_id.to_string(),
                reason: format!("hook event `{event}` cannot be null"),
            });
        }
        let serialized_value =
            serde_json::to_string(val).map_err(|err| AdapterError::Unavailable {
                id: comp_id.to_string(),
                reason: format!("failed serializing hook JSON value: {err}"),
            })?;
        out.push(ConfigKeyPatch {
            key_path: format!("/hooks/{}", escape_json_pointer_segment(event)),
            serialized_value,
        });
    }
    Ok(out)
}

/// Computes the canonical config key path for an MCP server component on `target`
/// without touching the filesystem (e.g. `"/mcpServers/demo"` or `"mcp_servers.demo"`).
pub fn expected_mcp_config_key_path(
    target: PlatformTarget,
    format: ConfigFormat,
    server_id: &str,
) -> Option<String> {
    let slug = sanitize_component_slug(server_id)?;
    let container_key = platform_spec(target).mcp_json_container_key;
    Some(match format {
        ConfigFormat::Json => format!("/{container_key}/{}", escape_json_pointer_segment(&slug)),
        ConfigFormat::Toml => format!("{container_key}.{}", format_toml_key_segment(&slug)),
    })
}

pub(crate) fn escape_json_pointer_segment(seg: &str) -> String {
    seg.replace('~', "~0").replace('/', "~1")
}

pub(crate) fn format_toml_key_segment(seg: &str) -> String {
    if !seg.is_empty()
        && seg
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        seg.to_string()
    } else {
        serde_json::to_string(seg).unwrap_or_else(|_| format!("\"{seg}\""))
    }
}

fn toml_value_to_json(val: toml::Value, comp_id: &str) -> AdapterResult<serde_json::Value> {
    match val {
        toml::Value::String(s) => Ok(serde_json::Value::String(s)),
        toml::Value::Integer(i) => Ok(serde_json::json!(i)),
        toml::Value::Float(f) => serde_json::Number::from_f64(f)
            .map(serde_json::Value::Number)
            .ok_or_else(|| AdapterError::Unavailable {
                id: comp_id.to_string(),
                reason: "non-finite TOML float cannot be converted to JSON".to_string(),
            }),
        toml::Value::Boolean(b) => Ok(serde_json::Value::Bool(b)),
        toml::Value::Datetime(dt) => Ok(serde_json::Value::String(dt.to_string())),
        toml::Value::Array(arr) => arr
            .into_iter()
            .map(|item| toml_value_to_json(item, comp_id))
            .collect::<AdapterResult<Vec<_>>>()
            .map(serde_json::Value::Array),
        toml::Value::Table(table) => {
            let mut map = serde_json::Map::with_capacity(table.len());
            for (k, v) in table {
                map.insert(k, toml_value_to_json(v, comp_id)?);
            }
            Ok(serde_json::Value::Object(map))
        }
    }
}

fn json_to_toml_ast(val: &serde_json::Value, comp_id: &str) -> AdapterResult<toml::Value> {
    match val {
        serde_json::Value::Null => Err(AdapterError::Unavailable {
            id: comp_id.to_string(),
            reason: "TOML config values cannot be null".to_string(),
        }),
        serde_json::Value::Bool(b) => Ok(toml::Value::Boolean(*b)),
        serde_json::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Ok(toml::Value::Integer(i))
            } else if let Some(u) = n.as_u64() {
                i64::try_from(u)
                    .map(toml::Value::Integer)
                    .map_err(|_| AdapterError::Unavailable {
                        id: comp_id.to_string(),
                        reason: format!("TOML integer out of i64 range: {u}"),
                    })
            } else if let Some(f) = n.as_f64() {
                Ok(toml::Value::Float(f))
            } else {
                Err(AdapterError::Unavailable {
                    id: comp_id.to_string(),
                    reason: format!("unsupported JSON number `{n}` for TOML"),
                })
            }
        }
        serde_json::Value::String(s) => Ok(toml::Value::String(s.clone())),
        serde_json::Value::Array(items) => items
            .iter()
            .map(|item| json_to_toml_ast(item, comp_id))
            .collect::<AdapterResult<Vec<_>>>()
            .map(toml::Value::Array),
        serde_json::Value::Object(map) => {
            let mut table = toml::map::Map::new();
            for (k, v) in map {
                table.insert(k.clone(), json_to_toml_ast(v, comp_id)?);
            }
            Ok(toml::Value::Table(table))
        }
    }
}

pub(crate) fn json_value_to_toml_value(
    val: &serde_json::Value,
    comp_id: &str,
) -> AdapterResult<String> {
    let ast = json_to_toml_ast(val, comp_id)?;
    if let toml::Value::Table(ref t) = ast {
        if t.is_empty() {
            return Ok("{}".to_string());
        }
        return toml::to_string_pretty(t).map_err(|err| AdapterError::Unavailable {
            id: comp_id.to_string(),
            reason: format!("failed serializing TOML table: {err}"),
        });
    }
    Ok(ast.to_string())
}

//! Read-only, symlink-safe upstream plugin format sniffer (Issue #94).

use std::fs;
use std::path::{Component, Path, PathBuf};

use pa_core::parse_skill_markdown;
use serde::{Deserialize, Serialize};

use crate::source::{AdapterError, AdapterResult};

/// Detected layout/manifest format of an external plugin or skill directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PluginFormat {
    PluginSourceJson,
    ClaudePlugin,
    ClaudeMarketplace,
    AntigravityPlugin,
    CodexMarketplace,
    OpenCodePlugin,
    CursorPlugin,
    RawSkillsDir,
    Unknown,
}

/// Summary produced by [`sniff_plugin_dir`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SniffedPlugin {
    pub format: PluginFormat,
    pub name: Option<String>,
    pub root: PathBuf,
    pub has_mcp: bool,
    pub has_hooks: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub catalog_plugins: Vec<String>,
}

/// Inspects `root` strictly read-only (never following symlinks at any path segment)
/// and classifies its plugin format along with MCP and hook presence.
pub fn sniff_plugin_dir(root: &Path) -> AdapterResult<SniffedPlugin> {
    let root_meta = fs::symlink_metadata(root).map_err(|source| AdapterError::Io {
        path: root.to_path_buf(),
        source,
    })?;
    if root_meta.file_type().is_symlink() || !root_meta.is_dir() {
        return Err(AdapterError::Unavailable {
            id: root.display().to_string(),
            reason: "plugin root must be a non-symlink directory".to_string(),
        });
    }
    let canon_root = fs::canonicalize(root).map_err(|source| AdapterError::Io {
        path: root.to_path_buf(),
        source,
    })?;

    let plugin_source_json = safe_regular_file(root, &canon_root, "plugin-source.json");
    let claude_plugin_json = safe_regular_file(root, &canon_root, ".claude-plugin/plugin.json");
    let claude_marketplace_json =
        safe_regular_file(root, &canon_root, ".claude-plugin/marketplace.json");
    let antigravity_plugin_json =
        safe_regular_file(root, &canon_root, ".antigravity-plugin/plugin.json");
    let antigravity_root_plugin_json = safe_regular_file(root, &canon_root, "plugin.json");
    let codex_marketplace_json =
        safe_regular_file(root, &canon_root, ".agents/plugins/marketplace.json");
    let opencode_root_json = safe_regular_file(root, &canon_root, "opencode.json");
    let opencode_nested_json = safe_regular_file(root, &canon_root, ".opencode/opencode.json");
    let opencode_plugins_dir = safe_dir(root, &canon_root, ".opencode/plugins");
    let cursor_plugin_json = safe_regular_file(root, &canon_root, ".cursor-plugin/plugin.json");
    let cursor_rules_dir = safe_dir(root, &canon_root, ".cursor/rules");
    let cursor_skills_dir = safe_dir(root, &canon_root, ".cursor/skills");
    let cursor_mcp_json = safe_regular_file(root, &canon_root, ".cursor/mcp.json");

    let mut has_mcp = safe_regular_file(root, &canon_root, "mcp_config.json").is_some()
        || safe_regular_file(root, &canon_root, ".mcp.json").is_some()
        || safe_regular_file(root, &canon_root, ".claude/.mcp.json").is_some()
        || cursor_mcp_json.is_some()
        || safe_regular_file(root, &canon_root, ".agents/mcp_config.json").is_some()
        || opencode_root_json
            .as_deref()
            .is_some_and(|p| file_contains_non_empty_json_key(p, "mcp"))
        || opencode_nested_json
            .as_deref()
            .is_some_and(|p| file_contains_non_empty_json_key(p, "mcp"))
        || safe_regular_file(root, &canon_root, ".codex/config.toml")
            .as_deref()
            .is_some_and(codex_toml_has_mcp);

    let mut has_hooks = safe_dir(root, &canon_root, "hooks")
        .as_deref()
        .is_some_and(|d| dir_has_non_symlink_entries(&canon_root, d))
        || safe_dir(root, &canon_root, ".claude/hooks")
            .as_deref()
            .is_some_and(|d| dir_has_non_symlink_entries(&canon_root, d))
        || opencode_plugins_dir
            .as_deref()
            .is_some_and(|d| dir_has_non_symlink_entries(&canon_root, d))
        || safe_regular_file(root, &canon_root, ".claude/settings.json")
            .as_deref()
            .is_some_and(|p| file_contains_non_empty_json_key(p, "hooks"))
        || safe_regular_file(root, &canon_root, ".claude/settings.local.json")
            .as_deref()
            .is_some_and(|p| file_contains_non_empty_json_key(p, "hooks"));

    let mut catalog_plugins = Vec::new();
    let (format, name) = if let Some(path) = plugin_source_json.as_deref() {
        let parsed = read_json_object(path);
        let name = parsed.as_ref().and_then(|v| json_non_empty_str(v, "name"));
        if let Some(obj) = parsed.as_ref().and_then(|v| v.as_object())
            && let Some(components) = obj.get("components").and_then(|c| c.as_array())
        {
            for item in components {
                match item.get("kind").and_then(|k| k.as_str()) {
                    Some("mcp-server") => has_mcp = true,
                    Some("hook") => has_hooks = true,
                    _ => {}
                }
            }
        }
        (PluginFormat::PluginSourceJson, name)
    } else if let Some(path) = claude_plugin_json.as_deref() {
        let parsed = read_json_object(path);
        let name = parsed.as_ref().and_then(|v| json_non_empty_str(v, "name"));
        if let Some(v) = &parsed {
            if v.get("mcpServers").is_some_and(|m| m.is_object()) {
                has_mcp = true;
            }
            if v.get("hooks").is_some_and(|h| !h.is_null()) {
                has_hooks = true;
            }
        }
        if let Some(mp) = claude_marketplace_json
            .as_deref()
            .and_then(read_json_object)
        {
            catalog_plugins = extract_catalog_plugin_names(&mp);
        }
        (PluginFormat::ClaudePlugin, name)
    } else if let Some(path) = claude_marketplace_json.as_deref() {
        let parsed = read_json_object(path);
        let name = parsed
            .as_ref()
            .and_then(|v| json_non_empty_str(v, "name").or_else(|| json_non_empty_str(v, "title")));
        if let Some(v) = &parsed {
            catalog_plugins = extract_catalog_plugin_names(v);
        }
        (PluginFormat::ClaudeMarketplace, name)
    } else if let Some(path) = antigravity_plugin_json
        .as_deref()
        .or(antigravity_root_plugin_json.as_deref())
    {
        let parsed = read_json_object(path);
        let name = parsed.as_ref().and_then(|v| json_non_empty_str(v, "name"));
        (PluginFormat::AntigravityPlugin, name)
    } else if let Some(path) = codex_marketplace_json.as_deref() {
        let parsed = read_json_object(path);
        let name = parsed
            .as_ref()
            .and_then(|v| json_non_empty_str(v, "name").or_else(|| json_non_empty_str(v, "title")));
        if let Some(v) = &parsed {
            catalog_plugins = extract_catalog_plugin_names(v);
        }
        (PluginFormat::CodexMarketplace, name)
    } else if opencode_root_json.is_some()
        || opencode_nested_json.is_some()
        || opencode_plugins_dir.is_some()
    {
        let parsed = opencode_root_json
            .as_deref()
            .and_then(read_json_object)
            .or_else(|| opencode_nested_json.as_deref().and_then(read_json_object));
        let name = parsed.as_ref().and_then(|v| json_non_empty_str(v, "name"));
        (PluginFormat::OpenCodePlugin, name)
    } else if cursor_plugin_json.is_some()
        || cursor_rules_dir.is_some()
        || cursor_skills_dir.is_some()
        || cursor_mcp_json.is_some()
    {
        let parsed = cursor_plugin_json.as_deref().and_then(read_json_object);
        let name = parsed.as_ref().and_then(|v| json_non_empty_str(v, "name"));
        (PluginFormat::CursorPlugin, name)
    } else if has_raw_skill_md(&canon_root, root, 0, 4) {
        let name = extract_root_skill_name(root, &canon_root);
        (PluginFormat::RawSkillsDir, name)
    } else {
        (PluginFormat::Unknown, None)
    };

    Ok(SniffedPlugin {
        format,
        name,
        root: root.to_path_buf(),
        has_mcp,
        has_hooks,
        catalog_plugins,
    })
}

fn extract_catalog_plugin_names(val: &serde_json::Value) -> Vec<String> {
    let Some(entries) = val.get("plugins").and_then(|p| p.as_array()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries {
        if let Some(name) = json_non_empty_str(entry, "name")
            && !out.contains(&name)
        {
            out.push(name);
        }
    }
    out
}

fn safe_join_rel(root: &Path, canon_root: &Path, rel: &str) -> Option<PathBuf> {
    let mut cur = root.to_path_buf();
    let components: Vec<Component<'_>> = Path::new(rel).components().collect();
    if components.is_empty() {
        return None;
    }
    for (idx, comp) in components.iter().enumerate() {
        let Component::Normal(seg) = comp else {
            return None;
        };
        cur.push(seg);
        let meta = fs::symlink_metadata(&cur).ok()?;
        if meta.file_type().is_symlink() {
            return None;
        }
        let is_last = idx + 1 == components.len();
        if !is_last && !meta.is_dir() {
            return None;
        }
    }
    let canon_cur = fs::canonicalize(&cur).ok()?;
    if !canon_cur.starts_with(canon_root) {
        return None;
    }
    Some(cur)
}

fn safe_regular_file(root: &Path, canon_root: &Path, rel: &str) -> Option<PathBuf> {
    let path = safe_join_rel(root, canon_root, rel)?;
    let meta = fs::symlink_metadata(&path).ok()?;
    (!meta.file_type().is_symlink() && meta.is_file()).then_some(path)
}

fn safe_dir(root: &Path, canon_root: &Path, rel: &str) -> Option<PathBuf> {
    let path = safe_join_rel(root, canon_root, rel)?;
    let meta = fs::symlink_metadata(&path).ok()?;
    (!meta.file_type().is_symlink() && meta.is_dir()).then_some(path)
}

fn is_regular_non_symlink_contained(canon_root: &Path, path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| !m.file_type().is_symlink() && m.is_file())
        && fs::canonicalize(path).is_ok_and(|c| c.starts_with(canon_root))
}

fn is_non_symlink_dir_contained(canon_root: &Path, path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| !m.file_type().is_symlink() && m.is_dir())
        && fs::canonicalize(path).is_ok_and(|c| c.starts_with(canon_root))
}

fn dir_has_non_symlink_entries(canon_root: &Path, dir: &Path) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    entries.flatten().any(|entry| {
        let path = entry.path();
        fs::symlink_metadata(&path).is_ok_and(|m| !m.file_type().is_symlink())
            && fs::canonicalize(&path).is_ok_and(|c| c.starts_with(canon_root))
    })
}

fn read_json_object(path: &Path) -> Option<serde_json::Value> {
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

fn json_non_empty_str(val: &serde_json::Value, key: &str) -> Option<String> {
    val.get(key)
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
}

fn file_contains_non_empty_json_key(path: &Path, key: &str) -> bool {
    let Some(val) = read_json_object(path) else {
        return false;
    };
    match val.get(key) {
        Some(serde_json::Value::Object(m)) => !m.is_empty(),
        Some(serde_json::Value::Array(a)) => !a.is_empty(),
        _ => false,
    }
}

fn codex_toml_has_mcp(path: &Path) -> bool {
    let Ok(raw) = fs::read_to_string(path) else {
        return false;
    };
    raw.lines().any(|line| {
        let t = line.trim();
        !t.starts_with('#') && (t.starts_with("[mcp_servers") || t.starts_with("mcp_servers."))
    })
}

fn has_raw_skill_md(canon_root: &Path, dir: &Path, depth: usize, max_depth: usize) -> bool {
    if depth > max_depth || !is_non_symlink_dir_contained(canon_root, dir) {
        return false;
    }
    if is_regular_non_symlink_contained(canon_root, &dir.join("SKILL.md")) {
        return true;
    }
    if depth == max_depth {
        return false;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !is_non_symlink_dir_contained(canon_root, &path) {
            continue;
        }
        let skip = path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|name| matches!(name, ".git" | "target" | "node_modules" | "__pycache__"));
        if !skip && has_raw_skill_md(canon_root, &path, depth + 1, max_depth) {
            return true;
        }
    }
    false
}

fn extract_root_skill_name(root: &Path, canon_root: &Path) -> Option<String> {
    if let Some(skill_md) = safe_regular_file(root, canon_root, "SKILL.md")
        && let Ok(raw) = fs::read_to_string(&skill_md)
        && let Ok(doc) = parse_skill_markdown(&raw)
    {
        return Some(doc.name);
    }
    root.file_name()
        .and_then(|n| n.to_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    fn temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("pa-sniffer-{label}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&dir).expect("mkdir");
        dir
    }

    fn write_file(path: &Path, body: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("mkdir parent");
        }
        fs::write(path, body).expect("write");
    }

    #[test]
    fn sniffs_all_plugin_formats_read_only() {
        let root = temp_dir("formats");

        let ps_dir = root.join("plugin-source");
        write_file(
            &ps_dir.join("plugin-source.json"),
            r#"{"name":"pa-demo","components":[{"id":"ctx","kind":"mcp-server","path":"mcp.json"}]}"#,
        );
        let res = sniff_plugin_dir(&ps_dir).expect("plugin-source");
        assert_eq!(res.format, PluginFormat::PluginSourceJson);
        assert_eq!(res.name.as_deref(), Some("pa-demo"));
        assert!(res.has_mcp);
        assert!(!res.has_hooks);

        let claude_dir = root.join("claude");
        write_file(
            &claude_dir.join(".claude-plugin/plugin.json"),
            r#"{"name":"claude-pack","hooks":{"PreToolUse":[]}}"#,
        );
        write_file(&claude_dir.join(".mcp.json"), r#"{"mcpServers":{}}"#);
        let res = sniff_plugin_dir(&claude_dir).expect("claude");
        assert_eq!(res.format, PluginFormat::ClaudePlugin);
        assert_eq!(res.name.as_deref(), Some("claude-pack"));
        assert!(res.has_mcp);
        assert!(res.has_hooks);

        let agy_dir = root.join("agy");
        write_file(
            &agy_dir.join(".antigravity-plugin/plugin.json"),
            r#"{"name":"agy-pack"}"#,
        );
        let res = sniff_plugin_dir(&agy_dir).expect("agy");
        assert_eq!(res.format, PluginFormat::AntigravityPlugin);
        assert_eq!(res.name.as_deref(), Some("agy-pack"));

        let codex_dir = root.join("codex");
        write_file(
            &codex_dir.join(".agents/plugins/marketplace.json"),
            r#"{"name":"codex-pack"}"#,
        );
        write_file(&codex_dir.join(".codex/config.toml"), "[mcp_servers.foo]\n");
        let res = sniff_plugin_dir(&codex_dir).expect("codex");
        assert_eq!(res.format, PluginFormat::CodexMarketplace);
        assert!(res.has_mcp);

        let oc_dir = root.join("opencode");
        write_file(
            &oc_dir.join("opencode.json"),
            r#"{"name":"oc-pack","mcp":{"gh":{}}}"#,
        );
        write_file(&oc_dir.join(".opencode/plugins/p.ts"), "export default {}");
        let res = sniff_plugin_dir(&oc_dir).expect("opencode");
        assert_eq!(res.format, PluginFormat::OpenCodePlugin);
        assert!(res.has_mcp);
        assert!(res.has_hooks);

        let cur_dir = root.join("cursor");
        write_file(&cur_dir.join(".cursor/rules/sec.mdc"), "Always check.");
        write_file(&cur_dir.join(".cursor/mcp.json"), r#"{"mcpServers":{}}"#);
        let res = sniff_plugin_dir(&cur_dir).expect("cursor");
        assert_eq!(res.format, PluginFormat::CursorPlugin);
        assert!(res.has_mcp);

        let raw_dir = root.join("raw-skills");
        write_file(
            &raw_dir.join("skills/my-skill/SKILL.md"),
            "---\nname: my-skill\ndescription: hi\n---\nBody\n",
        );
        let res = sniff_plugin_dir(&raw_dir).expect("raw");
        assert_eq!(res.format, PluginFormat::RawSkillsDir);
        assert_eq!(res.name.as_deref(), Some("raw-skills"));

        let empty_dir = root.join("empty");
        fs::create_dir_all(&empty_dir).expect("mkdir empty");
        let res = sniff_plugin_dir(&empty_dir).expect("unknown");
        assert_eq!(res.format, PluginFormat::Unknown);
        assert_eq!(res.name, None);

        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn sniffer_rejects_symlinked_root() {
        let root = temp_dir("symlink");
        let real_dir = root.join("real");
        let link_dir = root.join("link");
        fs::create_dir_all(&real_dir).expect("mkdir real");
        std::os::unix::fs::symlink(&real_dir, &link_dir).expect("symlink");

        let err = sniff_plugin_dir(&link_dir).expect_err("must reject symlink root");
        assert!(matches!(err, AdapterError::Unavailable { .. }));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn sniffs_claude_and_codex_marketplaces_with_catalog_plugins() {
        let root = temp_dir("marketplaces");

        let claude_mp = root.join("claude-mp");
        write_file(
            &claude_mp.join(".claude-plugin/marketplace.json"),
            r#"{"name":"team-catalog","plugins":[{"name":"alpha"},{"name":"beta"},{"name":"alpha"}]}"#,
        );
        let res = sniff_plugin_dir(&claude_mp).expect("claude marketplace");
        assert_eq!(res.format, PluginFormat::ClaudeMarketplace);
        assert_eq!(res.name.as_deref(), Some("team-catalog"));
        assert_eq!(res.catalog_plugins, vec!["alpha", "beta"]);

        let codex_mp = root.join("codex-mp");
        write_file(
            &codex_mp.join(".agents/plugins/marketplace.json"),
            r#"{"name":"codex-catalog","plugins":[{"name":"gamma"},{"name":"delta"}]}"#,
        );
        let res = sniff_plugin_dir(&codex_mp).expect("codex marketplace");
        assert_eq!(res.format, PluginFormat::CodexMarketplace);
        assert_eq!(res.name.as_deref(), Some("codex-catalog"));
        assert_eq!(res.catalog_plugins, vec!["gamma", "delta"]);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn sniffs_root_plugin_json_as_antigravity_plugin() {
        let root = temp_dir("agy_root_manifest");
        write_file(
            &root.join("plugin.json"),
            r#"{"name":"zotero-cite","version":"1.0.0"}"#,
        );
        let res = sniff_plugin_dir(&root).expect("antigravity root plugin.json");
        assert_eq!(res.format, PluginFormat::AntigravityPlugin);
        assert_eq!(res.name.as_deref(), Some("zotero-cite"));
        let _ = fs::remove_dir_all(&root);
    }
}

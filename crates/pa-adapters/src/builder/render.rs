use super::*;
use fluent_uri::Uri;

fn strings(v: &Value) -> Result<()> {
    if object(v)?.values().any(|x| !x.is_string()) {
        return Err("expected string values".into());
    }
    Ok(())
}
fn server(package: &Path, profile: &Value, s: &Value) -> Result<Value> {
    let flavor = text(&profile["package"]["format"])?;
    let opencode = profile["mcp_entry_template"] == "opencode-v2";
    let mut disabled = false;
    if opencode {
        disabled = match (s.get("enabled"), s.get("disabled")) {
            (Some(Value::Bool(b)), None) => !*b,
            (None, Some(Value::Bool(b))) => *b,
            (None, None) => false,
            _ => return Err("expected a single boolean enabled or disabled".into()),
        };
    }
    match text(&s["type"])? {
        "stdio" => {
            if profile["mcp_entry_template"] == "remote-only" {
                return Err("web targets cannot run stdio".into());
            }
            let command = text(&s["command"])?;
            let args = s
                .get("args")
                .map(array)
                .transpose()?
                .unwrap_or_default()
                .iter()
                .map(|v| v.as_str().ok_or("invalid MCP argument"))
                .collect::<std::result::Result<Vec<_>, _>>()?;
            if let Some(env) = s.get("env") {
                strings(env)?;
            }
            let cwd = s.get("cwd").map(text).transpose()?;
            if cwd.is_some() && matches!(flavor, "opencode" | "cursor" | "claude-code") {
                return Err("unsupported explicit cwd".into());
            }
            let root = "${PLUGIN_ROOT}";
            for part in std::iter::once(command)
                .chain(args.iter().copied())
                .chain(cwd)
            {
                if let Some(rel) = part.strip_prefix(&format!("{root}/"))
                    && !validate_relative_path(package, rel)?.exists()
                {
                    return Err(format!("missing MCP path {rel}").into());
                }
            }
            if flavor == "agent-plugins" {
                return Ok(s.clone());
            }
            if flavor == "antigravity" {
                let mut out = s.clone();
                out.as_object_mut().unwrap().remove("type");
                return Ok(out);
            }
            let replacement = if flavor == "claude-code" {
                "${CLAUDE_PLUGIN_ROOT}"
            } else {
                "."
            };
            let replace = |s: &str| s.replace(root, replacement);
            let mut out = if opencode {
                json!({"type":"local","command":std::iter::once(command).chain(args).map(replace).collect::<Vec<_>>(),"disabled":disabled})
            } else {
                json!({"command":replace(command),"args":args.into_iter().map(replace).collect::<Vec<_>>()})
            };
            if let Some(env) = s.get("env")
                && !object(env)?.is_empty()
            {
                let key = if opencode { "environment" } else { "env" };
                for (k, v) in object(env)? {
                    out[key][k] = json!(replace(v.as_str().unwrap()));
                }
            }
            Ok(out)
        }
        "streamable-http" => {
            let raw = text(&s["url"])?;
            let url = Uri::parse(raw).map_err(|_| "invalid MCP URL")?;
            if !url.scheme().as_str().eq_ignore_ascii_case("https")
                || url
                    .authority()
                    .is_none_or(|a| a.host().is_empty() || a.userinfo().is_some())
            {
                return Err("expected HTTPS URL without credentials".into());
            }
            let mut out = match flavor {
                "agent-plugins" => s.clone(),
                "opencode" => json!({"type":"remote","url":raw,"disabled":disabled}),
                "claude-code" => json!({"type":"http","url":raw}),
                _ => json!({"url":raw}),
            };
            if flavor == "antigravity" {
                for key in ["variables", "disabled"] {
                    if let Some(v) = s.get(key) {
                        out[key] = v.clone();
                    }
                }
            }
            if let Some(h) = s.get("headers") {
                strings(h)?;
                out["headers"] = h.clone();
            }
            Ok(out)
        }
        _ => Err("unsupported MCP transport".into()),
    }
}

pub(super) fn manifests(dir: &Path, m: &Value, id: &str) -> Result<()> {
    render_profile(dir, m, id, spec(id)?)
}

fn render_profile(dir: &Path, m: &Value, id: &str, profile: &Value) -> Result<()> {
    let layout = &profile["package"];
    let flavor = text(&layout["format"])?;
    let schema = &profile["agent_plugins"];
    let options = &m["targets"][id];
    let mut servers = json!({});
    if let Some(map) = options.get("mcp") {
        for (name, s) in object(map)? {
            if name.trim().is_empty() {
                return Err("empty MCP key".into());
            }
            servers[name] = server(dir, profile, s)?;
        }
    }
    let has_servers = !object(&servers)?.is_empty();
    let mut native = options.get("manifest").cloned().unwrap_or(json!({}));
    object(&native)?;
    let mut out = json!({"name":m["name"],"version":m["version"],"description":m["description"]});
    let author = m
        .get("author")
        .cloned()
        .unwrap_or(json!("Plugin Agent Team"));
    let display = m
        .get("displayName")
        .filter(|v| v.as_str().is_some_and(|s| !s.is_empty()));
    let path = dir.join(text(&layout["manifest"])?);
    match flavor {
        "opencode" => {
            out = json!({"$schema":"https://opencode.ai/config.json","name":m["name"],"permissions":[{"action":"read","resource":"*.env*","effect":"deny"}]});
            out.as_object_mut()
                .unwrap()
                .extend(object(&native)?.clone());
            if has_servers {
                out["mcp"] = json!({"servers":servers});
            }
            return write(&path, &out);
        }
        "antigravity" | "cursor" | "claude-code" => {
            let mut data = json!({});
            if let Some(d) = display {
                data["displayName"] = d.clone();
            }
            data.as_object_mut()
                .unwrap()
                .extend(object(&native)?.clone());
            data.as_object_mut().unwrap().extend(object(&out)?.clone());
            out = data;
            if flavor == "antigravity" {
                out["$schema"] = json!("https://antigravity.google/schemas/v1/plugin.json");
                out["author"] = author;
            } else {
                out["author"] = json!({"name":author});
            }
        }
        "agent-plugins" => {
            if native
                .get("$schema")
                .is_some_and(|s| s != &schema["$schema"])
            {
                return Err("mismatched plugin schema".into());
            }
            let hooks = dir.join("hooks.json");
            if hooks.exists()
                && (schema.get("hooks_schema").is_none()
                    || read(&hooks)?["$schema"] != schema["hooks_schema"])
            {
                return Err("mismatched hooks schema".into());
            }
            out["author"] = json!({"name":author});
            out["$schema"] = schema["$schema"].clone();
            if matches!(id, "codex-local" | "chatgpt-web") {
                if let Some(d) = display {
                    if let Some(interface) = native.get("interface") {
                        object(interface)?;
                    }
                    if native["interface"].get("displayName").is_none() {
                        native["interface"]["displayName"] = d.clone();
                    }
                }
                if id == "codex-local" {
                    native["requires_local_executor"] = json!(true);
                }
                if !object(&native)?.is_empty() {
                    out["extensions"] = json!({"com.openai":native});
                }
            } else if !object(&native)?.is_empty() {
                out["extensions"] = native;
            }
        }
        _ => return Err("unknown profile format".into()),
    }
    write(&path, &out)?;
    if has_servers {
        let mut config = json!({"mcpServers":servers});
        if flavor == "agent-plugins" {
            config["$schema"] = schema["mcp_schema"].clone();
        }
        write(&dir.join(text(&layout["mcp"])?), &config)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portable_profile_emits_matching_manifest_mcp_and_hooks_versions() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let m = json!({
            "name":"sample", "description":"Sample", "version":"1.0.0",
            "targets":{"example":{"mcp":{"demo":{"type":"stdio","command":"pa"}}}}
        });
        let mut profile = spec("codex-local").unwrap().clone();
        let base = "https://agent-plugins.org/schemas/1.1.0";
        profile["agent_plugins_schema_version"] = json!("1.1.0");
        profile["agent_plugins"] = json!({
            "$schema": format!("{base}/plugin.schema.json"),
            "mcp_schema": format!("{base}/mcp.schema.json"),
            "hooks_schema": format!("{base}/hooks.schema.json")
        });
        let hooks = root.join("hooks.json");
        write(&hooks, &json!({"$schema":"wrong"})).unwrap();
        assert!(render_profile(root, &m, "example", &profile).is_err());
        write(
            &hooks,
            &json!({"$schema":profile["agent_plugins"]["hooks_schema"]}),
        )
        .unwrap();
        render_profile(root, &m, "example", &profile).unwrap();
        for (file, key) in [("plugin.json", "$schema"), ("mcp.json", "mcp_schema")] {
            assert_eq!(
                read(&root.join(file)).unwrap()["$schema"],
                profile["agent_plugins"][key]
            );
        }
    }
}

//! Authoring uses the same bounded JSON-RPC transport as the read-only gateway.
use super::author::{Create, publish};
use pa_adapters::builder::{self, Result, audit};
use serde_json::{Value, json};
use std::{io, path::Path, time::Duration};

fn tools() -> Vec<Value> {
    let mut tools: Vec<Value> =
        serde_json::from_str(include_str!("author_tools.json")).expect("embedded tool definitions");
    let targets = builder::SPECS.iter().map(|s| &s["id"]).collect::<Vec<_>>();
    for tool in &mut tools {
        let name = tool["name"].as_str().unwrap().to_owned();
        let props = &mut tool["inputSchema"]["properties"];
        match name.as_str() {
            "init" => props["targets"]["items"]["enum"] = json!(targets),
            "add_target" | "build" | "check" => props["target"]["enum"] = json!(targets),
            "scaffold_native" => {
                props["target"]["enum"] =
                    json!(audit::native_specs().map(|s| &s["id"]).collect::<Vec<_>>())
            }
            "audit_platform_builder" => {
                props["platform"]["enum"] = json!(
                    std::iter::once(json!("all"))
                        .chain(audit::native_specs().map(|s| s["target"]["id"].clone()))
                        .collect::<Vec<_>>()
                )
            }
            _ => {}
        }
    }
    tools
}
fn call(root: &Path, trusted: bool, name: &str, a: &Value) -> Result<Value> {
    let string = |k: &str| a[k].as_str().unwrap_or_default();
    let plugin = string("plugin");
    let target = string("target");
    let timeout = Duration::from_secs(60);
    if !trusted && matches!(name, "audit_platform_builder" | "scaffold_native") {
        return Err("native execution requires --trusted-native and a trusted workspace".into());
    }
    match name {
        "init" => {
            let create: Create = serde_json::from_value(a.clone())?;
            if let Some(dir) = a.get("output_dir").and_then(Value::as_str) {
                builder::safe_in_root(root, Path::new(dir))?;
            }
            create.execute(root)
        }
        "catalog" => builder::catalog(root),
        "get_architecture_guide" => Ok(
            json!({"guide":include_str!("../../../../plugins/plugin-agent/skills/add-platform-spec/references/builders.md")}),
        ),
        "add_target" => {
            builder::descriptor_in_root(root, plugin)?;
            builder::add_target(
                root,
                plugin,
                target,
                &serde_json::from_value::<Vec<String>>(
                    a.get("capabilities").cloned().unwrap_or(json!([])),
                )?,
                a["variant"].as_str(),
            )
        }
        "validate_contract" => {
            let all = a["all"] == true;
            if all == a.get("target").is_some() {
                return Err("provide exactly one target or all=true".into());
            }
            if let Some(t) = a["target"].as_str() {
                builder::descriptor_in_root(root, t)?;
            }
            builder::validate_contract(root, a["target"].as_str())
        }
        "build" => {
            builder::descriptor_in_root(root, plugin)?;
            let out_dir = builder::safe_in_root(
                root,
                Path::new(a["output_root"].as_str().unwrap_or("dist/plugins")),
            )?;
            publish(root, plugin, target, &out_dir, a["replace"] == true)
        }
        "check" => {
            builder::descriptor_in_root(root, plugin)?;
            builder::check_with_policy(root, plugin, target, trusted, a["strict"] == true, timeout)
        }
        "sniff_plugin" => {
            let path = builder::safe_in_root(root, Path::new(string("path")))?;
            Ok(serde_json::to_value(pa_adapters::sniff_plugin_dir(&path)?)?)
        }
        "doctor" => Ok(serde_json::to_value(pa_adapters::run_plugin_doctor(
            &builder::descriptor_in_root(root, target)?,
            a["check_updates"] == true,
        )?)?),
        "inspect_upstream" => {
            let provider = super::inspect::parse_provider_kind(string("provider"))?;
            let confined;
            let effective_target = if provider == pa_core::ProviderKind::Local {
                confined = builder::safe_in_root(root, Path::new(target))?;
                confined.to_str().ok_or("non-UTF8 path")?
            } else {
                target
            };
            Ok(serde_json::to_value(pa_adapters::inspect_upstream_spec(
                provider,
                effective_target,
                a["runner"].as_str(),
            )?)?)
        }
        "list_platform_builders" => audit::list(root),
        "audit_platform_builder" => audit::audit(
            root,
            a["platform"].as_str().unwrap_or("all"),
            a["strict"] != false,
            a["run_tests"] != false,
            timeout,
        ),
        "scaffold_native" => audit::scaffold(
            root,
            target,
            plugin,
            string("template"),
            &builder::title(plugin, a["app_name"].as_str(), a["display_name"].as_str())?,
            None,
        ),
        _ => Err("unknown tool".into()),
    }
}
pub(super) fn serve(root: &Path, trusted: bool) -> Result<()> {
    let tools = tools();
    let schemas = tools
        .iter()
        .map(|t| jsonschema::validator_for(&t["inputSchema"]).map_err(|e| e.to_string()))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    crate::mcp_gateway::serve(
        io::stdin().lock(),
        io::stdout().lock(),
        |method, params| match method {
            "initialize" => {
                if params.is_some_and(|p| !p.is_object()) {
                    return Err((-32602, "initialize params must be an object".into()));
                }
                Ok(
                    json!({"protocolVersion":"2025-03-26","capabilities":{"tools":{"listChanged":false}},"serverInfo":{"name":"plugin-agent","version":env!("CARGO_PKG_VERSION")}}),
                )
            }
            "ping" => {
                if params.is_some_and(|p| !p.is_object()) {
                    return Err((-32602, "ping params must be an object".into()));
                }
                Ok(json!({}))
            }
            "tools/list" => {
                if params.is_some_and(|p| !p.is_object()) {
                    return Err((-32602, "tools/list params must be an object".into()));
                }
                Ok(json!({"tools":tools}))
            }
            "tools/call" => {
                let p = params
                    .filter(|v| v.is_object())
                    .ok_or((-32602, "missing or invalid parameters object".into()))?;
                let index = tools
                    .iter()
                    .position(|t| t["name"] == p["name"])
                    .ok_or((-32602, "unknown tool".into()))?;
                let empty = json!({});
                let args = p.get("arguments").unwrap_or(&empty);
                if !schemas[index].is_valid(args) {
                    return Err((-32602, "invalid tool arguments".into()));
                }
                let data = match call(root, trusted, p["name"].as_str().unwrap(), args) {
                    Ok(data) => data,
                    Err(e) => json!({"ok":false,"error":e.to_string()}),
                };
                Ok(
                    json!({"isError":data["ok"]==false,"content":[{"type":"text","text":data.to_string()}],"structuredContent":data}),
                )
            }
            _ => Err((-32601, "method not found".into())),
        },
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mcp_author_confines_all_path_tools_and_aligns_check_annotation() {
        let ws = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let root = ws.path().canonicalize().unwrap();
        let ext = outside.path().canonicalize().unwrap();
        let ext_s = ext.to_str().unwrap();

        let check_tool = tools().into_iter().find(|t| t["name"] == "check").unwrap();
        assert_eq!(check_tool["annotations"]["readOnlyHint"], false);
        assert_eq!(check_tool["annotations"]["destructiveHint"], false);

        // Verify scalar JSON-RPC params are rejected before tool dispatch.
        assert!(call(&root, false, "unknown_tool", &json!({})).is_err());
        assert!(
            call(
                &root,
                false,
                "validate_contract",
                &json!({"all": true, "target": "demo"})
            )
            .is_err()
        );

        for (name, args) in [
            (
                "init",
                json!({"plugin":"demo","targets":["cursor"],"output_dir":ext_s}),
            ),
            (
                "init",
                json!({"plugin":"demo","targets":["cursor"],"output_dir":"../escape"}),
            ),
            (
                "build",
                json!({"plugin":"demo","target":"cursor","output_root":ext_s}),
            ),
            ("build", json!({"plugin":ext_s,"target":"cursor"})),
            ("add_target", json!({"plugin":ext_s,"target":"cursor"})),
            ("validate_contract", json!({"target":ext_s})),
            ("check", json!({"plugin":ext_s,"target":"cursor"})),
            ("sniff_plugin", json!({"path":ext_s})),
            ("sniff_plugin", json!({"path":"../escape"})),
            ("doctor", json!({"target":ext_s})),
            (
                "inspect_upstream",
                json!({"provider":"local","target":ext_s}),
            ),
            (
                "inspect_upstream",
                json!({"provider":"local","target":"../escape"}),
            ),
        ] {
            let err =
                call(&root, false, name, &args).expect_err(&format!("{name} should reject {args}"));
            assert!(
                err.to_string().contains("escapes workspace root")
                    || err.to_string().contains("parent traversal")
                    || err.to_string().contains("symbolic link"),
                "{name} unexpected error for {args}: {err}"
            );
        }
    }
}

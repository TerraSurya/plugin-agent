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
        "init" => serde_json::from_value::<Create>(a.clone())?.execute(root),
        "catalog" => builder::catalog(root),
        "get_architecture_guide" => Ok(
            json!({"guide":include_str!("../../../../plugins/plugin-agent/skills/add-platform-spec/references/builders.md")}),
        ),
        "add_target" => builder::add_target(
            root,
            plugin,
            target,
            &serde_json::from_value::<Vec<String>>(
                a.get("capabilities").cloned().unwrap_or(json!([])),
            )?,
            a["variant"].as_str(),
        ),
        "validate_contract" => {
            let all = a["all"] == true;
            if all == a.get("target").is_some() {
                return Err("provide exactly one target or all=true".into());
            }
            builder::validate_contract(root, a["target"].as_str())
        }
        "build" => publish(
            root,
            plugin,
            target,
            Path::new(a["output_root"].as_str().unwrap_or("dist/plugins")),
            a["replace"] == true,
        ),
        "check" => {
            builder::check_with_policy(root, plugin, target, trusted, a["strict"] == true, timeout)
        }
        "sniff_plugin" => Ok(serde_json::to_value(pa_adapters::sniff_plugin_dir(
            &root.join(string("path")),
        )?)?),
        "doctor" => Ok(serde_json::to_value(pa_adapters::run_plugin_doctor(
            &builder::descriptor(root, target)?,
            a["check_updates"] == true,
        )?)?),
        "inspect_upstream" => Ok(serde_json::to_value(pa_adapters::inspect_upstream_spec(
            super::inspect::parse_provider_kind(string("provider"))?,
            target,
            a["runner"].as_str(),
        )?)?),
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
            "initialize" => Ok(
                json!({"protocolVersion":"2025-03-26","capabilities":{"tools":{"listChanged":false}},"serverInfo":{"name":"plugin-agent","version":env!("CARGO_PKG_VERSION")}}),
            ),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({"tools":tools})),
            "tools/call" => {
                let p = params.ok_or((-32602, "missing parameters".into()))?;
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

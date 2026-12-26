//! Validate and embed the registry once, without runtime file or network access.

#[path = "../../spec/registry.rs"]
mod registry;

use serde_json::Value;
use std::fmt::Write;

fn support(entry: &Value) -> String {
    match entry["level"].as_str().unwrap() {
        "full" => "SupportLevel::Full".into(),
        "partial" => format!(
            "SupportLevel::Partial {{ degradation: {:?}, warning: {:?} }}",
            entry["degradation"].as_str().unwrap(),
            entry["warning"].as_str().unwrap()
        ),
        "incompatible" => format!(
            "SupportLevel::Incompatible {{ reason: {:?} }}",
            entry["reason"].as_str().unwrap()
        ),
        _ => unreachable!("schema-validated level"),
    }
}

fn layout(profile: &Value, variant: &str) -> String {
    let mut out = format!("PlatformSpec {{ target: PlatformTarget::{variant},\n");
    for key in [
        "id",
        "label",
        "skills_dir",
        "rule_ext",
        "default_mcp_config",
        "hooks_strategy",
        "agent_plugins_schema_version",
    ] {
        writeln!(out, "{key}: {:?},", profile[key].as_str().unwrap()).unwrap();
    }
    for key in [
        "rules_dir",
        "agents_dir",
        "commands_dir",
        "default_hook_config",
        "native_validator",
    ] {
        writeln!(out, "{key}: {:?},", profile[key].as_str()).unwrap();
    }
    for key in [
        "extra_scan_skill_dirs",
        "extra_scan_rule_dirs",
        "hooks_scan_dirs",
        "mcp_config_paths",
        "hook_config_paths",
    ] {
        let paths: Vec<_> = profile[key]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        writeln!(out, "{key}: &{paths:?},").unwrap();
    }
    let format = if profile["mcp_config_format"] == "toml" {
        "Toml"
    } else {
        "Json"
    };
    let template = if profile["mcp_entry_template"] == "opencode-v2" {
        "OpenCodeV2"
    } else {
        "Standard"
    };
    writeln!(out, "mcp_config_format: ConfigFormat::{format}, mcp_entry_template: McpEntryTemplate::{template},").unwrap();
    writeln!(
        out,
        "mcp_json_container_key: {:?},",
        profile["mcp_container_key"].as_str().unwrap()
    )
    .unwrap();
    out.push_str("capabilities: Capabilities {\n");
    for key in ["skill", "rule", "agent", "command", "hook", "mcp-server"] {
        writeln!(
            out,
            "{}: {},",
            key.replace('-', "_"),
            support(&profile["capability_matrix"][key])
        )
        .unwrap();
    }
    out + "}},\n"
}

fn main() {
    let schema: Value =
        serde_json::from_str(include_str!("../../spec/platforms/schema.json")).unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();
    let mut profiles = registry::profiles();
    let mut layouts = String::from(
        "pub const ALL_PLATFORM_SPECS: [PlatformSpec; PlatformTarget::ALL.len()] = [\n",
    );
    let mut adapters = String::from("declare_adapters! {\n");
    for profile in &profiles {
        let id = &profile["id"];
        validator
            .validate(profile)
            .unwrap_or_else(|e| panic!("{id} at {}: {e}", e.instance_path));
        let caps = &profile["capability_matrix"];
        for kind in ["rule", "agent", "command"] {
            assert_eq!(
                profile[format!("{kind}s_dir")].is_string(),
                caps[kind]["level"] == "full",
                "{id}: {kind} capability"
            );
        }
        for kind in ["hook", "mcp"] {
            let default = &profile[format!("default_{kind}_config")];
            let paths = profile[format!("{kind}_config_paths")].as_array().unwrap();
            assert!(
                if default.is_null() {
                    paths.is_empty()
                } else {
                    paths.contains(default)
                },
                "{id}: invalid {kind} default"
            );
        }
        let merges = profile["hooks_strategy"] == "merge-settings";
        assert_eq!(
            merges,
            profile["default_hook_config"].is_string(),
            "{id}: hook config"
        );
        assert_eq!(
            merges,
            caps["hook"]["level"] == "partial",
            "{id}: hook support"
        );
        if let Some(variant) = profile["target"]["variant"].as_str() {
            layouts.push_str(&layout(profile, variant));
            writeln!(adapters, "({variant}, {variant}Adapter),").unwrap();
        }
    }
    profiles.sort_by_key(|p| p["package"]["order"].as_u64().unwrap());
    let package_json = serde_json::to_string(&profiles).unwrap();
    registry::emit(
        "platforms.rs",
        format!(
            "{layouts}];\n{adapters}}}\npub const PACKAGE_SPECS_JSON: &str = {package_json:?};\n"
        ),
    );
}

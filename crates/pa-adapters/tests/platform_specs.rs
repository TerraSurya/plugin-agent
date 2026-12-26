use pa_adapters::{
    ALL_PLATFORM_SPECS, PACKAGE_SPECS_JSON, adapter_for, parse_platforms, platform_spec,
};
use pa_core::{ComponentKind, PlatformTarget};
use serde_json::{Value, json};

#[test]
fn all_package_profiles_match_their_local_adapters_or_are_web_only() {
    let profiles: Vec<Value> = serde_json::from_str(PACKAGE_SPECS_JSON).unwrap();
    let mut local = Vec::new();
    for p in profiles {
        let id = p["id"].as_str().unwrap();
        let names = parse_platforms(&[id.to_owned()]);
        if p["target"].is_null() {
            assert!(names.is_empty());
            assert_eq!(p["mcp_entry_template"], "remote-only");
            continue;
        }
        let target: PlatformTarget = p["target"]["id"].as_str().unwrap().parse().unwrap();
        assert_eq!(names, [target]);
        local.push(target);
        let spec = platform_spec(target);
        assert_eq!(spec.target, target);
        assert_eq!(spec.id, id);
        assert_eq!(spec.label, target.label());
        let adapter = adapter_for(target);
        assert_eq!(adapter.project_skills_rel_dir(), p["skills_dir"]);
        assert_eq!(json!(spec.mcp_config_paths), p["mcp_config_paths"]);
        assert_eq!(json!(spec.mcp_config_format), p["mcp_config_format"]);
        assert_eq!(spec.default_mcp_config, p["default_mcp_config"]);
        assert_eq!(spec.mcp_json_container_key, p["mcp_container_key"]);
        assert_eq!(
            spec.agent_plugins_schema_version,
            p["agent_plugins_schema_version"]
        );
        assert_eq!(json!(spec.native_validator), p["native_validator"]);
        assert_eq!(json!(spec.hook_config_paths), p["hook_config_paths"]);
        assert_eq!(spec.hooks_strategy, p["hooks_strategy"]);
        for kind in [
            ComponentKind::Skill,
            ComponentKind::Rule,
            ComponentKind::Agent,
            ComponentKind::Command,
            ComponentKind::Hook,
            ComponentKind::McpServer,
        ] {
            let key = serde_json::to_value(kind).unwrap();
            assert_eq!(
                json!(adapter.capability_level(kind)),
                p["capability_matrix"][key.as_str().unwrap()],
                "{id} {kind:?}"
            );
        }
    }
    local.sort();
    assert_eq!(local, PlatformTarget::ALL);
    assert_eq!(local.len(), ALL_PLATFORM_SPECS.len());
    assert_eq!(
        parse_platforms(&["codex".into(), "codex-local".into()]),
        [PlatformTarget::Codex]
    );
    assert_eq!(json!(PlatformTarget::OpenCode), "open-code");
}

#[test]
fn schema_rejects_unsafe_paths_and_mixed_agent_plugin_versions() {
    let schema = serde_json::from_str(include_str!("../../../spec/platforms/schema.json")).unwrap();
    let validate = jsonschema::validator_for(&schema).unwrap();
    let mut opencode: Value =
        serde_json::from_str(include_str!("../../../spec/platforms/opencode.json")).unwrap();
    opencode["mcp_container_key"] = json!("mcp");
    assert!(!validate.is_valid(&opencode));
    let mut profile: Value =
        serde_json::from_str(include_str!("../../../spec/platforms/codex-local.json")).unwrap();
    assert!(validate.is_valid(&profile));
    for (key, invalid) in [
        ("skills_dir", json!("../external")),
        ("default_mcp_config", json!("/absolute")),
        ("mcp_config_paths", json!(["safe/../escape"])),
        ("mcp_config_format", json!("xml")),
        ("capability_matrix", json!({"skill":{"level":"unknown"}})),
        ("unknown", json!(true)),
        ("agent_plugins_schema_version", json!("1.1.0")),
    ] {
        let mut bad = profile.clone();
        bad[key] = invalid;
        assert!(!validate.is_valid(&bad), "{key}");
    }
    profile["agent_plugins_schema_version"] = json!("1.1.0");
    profile["agent_plugins"] = json!({
        "$schema":"https://agent-plugins.org/schemas/1.1.0/plugin.schema.json",
        "mcp_schema":"https://agent-plugins.org/schemas/1.1.0/mcp.schema.json",
        "hooks_schema":"https://agent-plugins.org/schemas/1.1.0/hooks.schema.json"
    });
    assert!(validate.is_valid(&profile));
    for (key, value) in profile["agent_plugins"].as_object().unwrap() {
        let mut bad = profile.clone();
        bad["agent_plugins"][key] = json!(value.as_str().unwrap().replace("1.1.0", "1.0.0"));
        assert!(!validate.is_valid(&bad), "{key}");
    }
}

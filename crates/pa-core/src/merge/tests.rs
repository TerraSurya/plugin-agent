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
            let err = merge_config_file(&root, rel, ConfigFormat::Json, &[], &[&patch], dry_run)
                .unwrap_err();
            assert!(err.to_string().contains("Legacy OpenCode"));
            assert_eq!(fs::read_to_string(&file).unwrap(), legacy);
        }
    }
    let original = serde_json::json!({"permissions":[],"mcp":{"timeout":{"catalog":1500},"servers":{"other":{"disabled":true}}}});
    fs::write(&file, original.to_string()).unwrap();
    merge_config_file(&root, rel, ConfigFormat::Json, &[], &[&patch], false).unwrap();
    let mut result: serde_json::Value = serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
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
    let t2 =
        canonical_value_hash(ConfigFormat::Toml, r#"{ args = ["-y"], command = "npx" }"#).unwrap();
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

    let dry = merge_config_file(&root, ".mcp.json", ConfigFormat::Json, &[], &[&p], true).unwrap();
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

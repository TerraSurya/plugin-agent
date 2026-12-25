use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use pa_core::{
    ComponentKind, ComponentOrigin, ConfigFormat, ConfigKeyPatch, DesiredConfigPatch,
    DesiredInjection, InjectionMode, LockEntry, OwnedKeyEntry, ProjectLockfile, RiskTier,
    SyncActionKind, apply_project_injection_with_patches, canonical_json_hash, canonical_toml_hash,
    load_lockfile, merge_config_file, save_lockfile,
};

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(prefix: &str) -> Self {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "pa-core-accept-{prefix}-{}-{id}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create temp test dir");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn make_patch(
    component_id: &str,
    target_rel_path: &str,
    format: ConfigFormat,
    patches: Vec<(&str, &str)>,
) -> DesiredConfigPatch {
    DesiredConfigPatch {
        component_id: component_id.to_string(),
        source_id: "test-source".to_string(),
        source_url: "https://example.invalid/repo.git".to_string(),
        commit_sha: "deadbeef1234".to_string(),
        risk_tier: RiskTier::Tier2Runtime,
        mode: InjectionMode::TeamCommitted,
        target_rel_path: target_rel_path.to_string(),
        format,
        patches: patches
            .into_iter()
            .map(|(k, v)| ConfigKeyPatch {
                key_path: k.to_string(),
                serialized_value: v.to_string(),
            })
            .collect(),
    }
}

#[test]
fn json_key_merge_preserves_siblings_updates_protects_conflicts_and_prunes_safely() {
    let dir = TempDir::new("json-merge");
    let root = dir.path();

    let initial_mcp = serde_json::json!({
        "customSetting": true,
        "mcpServers": {
            "user-local": {
                "command": "node",
                "args": ["local-server.js"]
            }
        }
    });
    fs::write(
        root.join(".mcp.json"),
        serde_json::to_string_pretty(&initial_mcp).unwrap(),
    )
    .unwrap();

    // 1. Install two plugin MCP keys and one Claude hook key; sibling user keys remain intact.
    let mcp_a = make_patch(
        "mcp-alpha",
        ".mcp.json",
        ConfigFormat::Json,
        vec![(
            "/mcpServers/alpha",
            r#"{"command":"npx","args":["-y","alpha@1.0"]}"#,
        )],
    );
    let mcp_b = make_patch(
        "mcp-beta",
        ".mcp.json",
        ConfigFormat::Json,
        vec![(
            "/mcpServers/beta",
            r#"{"command":"uvx","args":["beta-mcp"]}"#,
        )],
    );
    let hook_a = make_patch(
        "hook-guard",
        ".claude/settings.json",
        ConfigFormat::Json,
        vec![(
            "/hooks/PreToolUse",
            r#"[{"matcher":"Bash","hooks":[{"type":"command","command":"echo ok"}]}]"#,
        )],
    );

    let report1 = apply_project_injection_with_patches(
        root,
        &ProjectLockfile::default(),
        &BTreeMap::new(),
        &[],
        &[mcp_a, mcp_b, hook_a.clone()],
        false,
    )
    .expect("initial patch injection succeeds");
    assert!(report1.skipped_conflicts.is_empty());

    let disk_mcp: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(root.join(".mcp.json")).unwrap()).unwrap();
    assert_eq!(disk_mcp["customSetting"], serde_json::json!(true));
    assert_eq!(
        disk_mcp["mcpServers"]["user-local"]["command"],
        serde_json::json!("node")
    );
    assert_eq!(
        disk_mcp["mcpServers"]["alpha"]["args"],
        serde_json::json!(["-y", "alpha@1.0"])
    );
    assert_eq!(
        disk_mcp["mcpServers"]["beta"]["command"],
        serde_json::json!("uvx")
    );

    let owned_alpha = &report1.updated_lockfile.entries["mcp-alpha"].owned_config_keys[".mcp.json"];
    assert_eq!(owned_alpha.len(), 1);
    assert_eq!(owned_alpha[0].key_path, "/mcpServers/alpha");
    assert_eq!(
        owned_alpha[0].value_hash,
        canonical_json_hash(&disk_mcp["mcpServers"]["alpha"])
    );

    let disk_settings: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(root.join(".claude/settings.json")).unwrap())
            .unwrap();
    assert!(disk_settings["hooks"]["PreToolUse"].is_array());

    // 2. Cleanly update owned key when disk matches lockfile hash.
    let mcp_alpha_v2 = make_patch(
        "mcp-alpha",
        ".mcp.json",
        ConfigFormat::Json,
        vec![(
            "/mcpServers/alpha",
            r#"{"command":"npx","args":["-y","alpha@2.0"]}"#,
        )],
    );
    let mcp_beta_same = make_patch(
        "mcp-beta",
        ".mcp.json",
        ConfigFormat::Json,
        vec![(
            "/mcpServers/beta",
            r#"{"command":"uvx","args":["beta-mcp"]}"#,
        )],
    );
    let report2 = apply_project_injection_with_patches(
        root,
        &report1.updated_lockfile,
        &BTreeMap::new(),
        &[],
        &[mcp_alpha_v2.clone(), mcp_beta_same.clone()],
        false,
    )
    .expect("clean update succeeds");
    assert!(report2.skipped_conflicts.is_empty());
    let disk_mcp_v2: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(root.join(".mcp.json")).unwrap()).unwrap();
    assert_eq!(
        disk_mcp_v2["mcpServers"]["alpha"]["args"],
        serde_json::json!(["-y", "alpha@2.0"])
    );

    // 3. External edit on /mcpServers/alpha triggers ConflictLocalModified without overwriting,
    //    and attempting to insert over pre-existing user key /mcpServers/user-local also conflicts.
    let mut modified = disk_mcp_v2.clone();
    modified["mcpServers"]["alpha"]["args"] = serde_json::json!(["-y", "alpha@custom"]);
    fs::write(
        root.join(".mcp.json"),
        serde_json::to_string_pretty(&modified).unwrap(),
    )
    .unwrap();

    let mcp_alpha_v3 = make_patch(
        "mcp-alpha",
        ".mcp.json",
        ConfigFormat::Json,
        vec![(
            "/mcpServers/alpha",
            r#"{"command":"npx","args":["-y","alpha@3.0"]}"#,
        )],
    );
    let mcp_collide_user = make_patch(
        "mcp-user-collide",
        ".mcp.json",
        ConfigFormat::Json,
        vec![("/mcpServers/user-local", r#"{"command":"hijack"}"#)],
    );
    let report3 = apply_project_injection_with_patches(
        root,
        &report2.updated_lockfile,
        &BTreeMap::new(),
        &[],
        &[mcp_alpha_v3, mcp_beta_same, mcp_collide_user],
        false,
    )
    .expect("conflict detection should not error");
    assert!(
        report3
            .skipped_conflicts
            .contains(&".mcp.json#/mcpServers/alpha".to_string())
    );
    assert!(
        report3
            .skipped_conflicts
            .contains(&".mcp.json#/mcpServers/user-local".to_string())
    );

    let disk_after_conflict: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(root.join(".mcp.json")).unwrap()).unwrap();
    assert_eq!(
        disk_after_conflict["mcpServers"]["alpha"]["args"],
        serde_json::json!(["-y", "alpha@custom"])
    );
    assert_eq!(
        disk_after_conflict["mcpServers"]["user-local"]["command"],
        serde_json::json!("node")
    );
    assert_eq!(
        report3.updated_lockfile.entries["mcp-alpha"].owned_config_keys[".mcp.json"],
        report2.updated_lockfile.entries["mcp-alpha"].owned_config_keys[".mcp.json"]
    );

    // 4. Uninstall all patches: unmodified /mcpServers/beta is pruned, user-local & customSetting
    //    stay untouched, and locally modified /mcpServers/alpha is preserved as a conflict.
    let report4 = apply_project_injection_with_patches(
        root,
        &report3.updated_lockfile,
        &BTreeMap::new(),
        &[],
        &[],
        false,
    )
    .expect("uninstall merge succeeds");
    assert!(
        report4
            .skipped_conflicts
            .contains(&".mcp.json#/mcpServers/alpha".to_string())
    );
    let disk_after_uninstall: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(root.join(".mcp.json")).unwrap()).unwrap();
    assert_eq!(
        disk_after_uninstall["customSetting"],
        serde_json::json!(true)
    );
    assert_eq!(
        disk_after_uninstall["mcpServers"]["user-local"]["command"],
        serde_json::json!("node")
    );
    assert_eq!(
        disk_after_uninstall["mcpServers"]["alpha"]["args"],
        serde_json::json!(["-y", "alpha@custom"])
    );
    assert!(disk_after_uninstall["mcpServers"].get("beta").is_none());
}

#[test]
fn toml_key_merge_preserves_siblings_detects_conflicts_and_prunes_owned_keys() {
    let dir = TempDir::new("toml-merge");
    let root = dir.path();
    fs::create_dir_all(root.join(".codex")).unwrap();
    fs::write(
        root.join(".codex/config.toml"),
        "model = \"gpt-5\"\n\n[mcp_servers.user_codex]\ncommand = \"python3\"\nargs = [\"user.py\"]\n",
    )
    .unwrap();

    let patch_a = make_patch(
        "codex-a",
        ".codex/config.toml",
        ConfigFormat::Toml,
        vec![(
            "mcp_servers.plugin_a",
            "command = \"npx\"\nargs = [\"-y\", \"server-a@1\"]\n",
        )],
    );
    let patch_b = make_patch(
        "codex-b",
        ".codex/config.toml",
        ConfigFormat::Toml,
        vec![("mcp_servers.plugin_b", "command = \"uvx\"\n")],
    );

    let res1 = merge_config_file(
        root,
        ".codex/config.toml",
        ConfigFormat::Toml,
        &[],
        &[&patch_a, &patch_b],
        false,
    )
    .expect("initial toml merge succeeds");
    assert!(res1.skipped_conflicts.is_empty());
    assert!(res1.wrote_file);

    let doc1: toml::Value =
        toml::from_str(&fs::read_to_string(root.join(".codex/config.toml")).unwrap()).unwrap();
    assert_eq!(doc1["model"].as_str(), Some("gpt-5"));
    assert_eq!(
        doc1["mcp_servers"]["user_codex"]["command"].as_str(),
        Some("python3")
    );
    assert_eq!(
        doc1["mcp_servers"]["plugin_a"]["command"].as_str(),
        Some("npx")
    );
    assert_eq!(
        doc1["mcp_servers"]["plugin_b"]["command"].as_str(),
        Some("uvx")
    );

    // Clean update of plugin_a
    let patch_a_v2 = make_patch(
        "codex-a",
        ".codex/config.toml",
        ConfigFormat::Toml,
        vec![(
            "mcp_servers.plugin_a",
            "command = \"npx\"\nargs = [\"-y\", \"server-a@2\"]\n",
        )],
    );
    let res2 = merge_config_file(
        root,
        ".codex/config.toml",
        ConfigFormat::Toml,
        &res1.owned_keys,
        &[&patch_a_v2, &patch_b],
        false,
    )
    .expect("clean toml update succeeds");
    assert!(res2.skipped_conflicts.is_empty());
    let doc2: toml::Value =
        toml::from_str(&fs::read_to_string(root.join(".codex/config.toml")).unwrap()).unwrap();
    assert_eq!(
        doc2["mcp_servers"]["plugin_a"]["args"][1].as_str(),
        Some("server-a@2")
    );
    assert_eq!(
        canonical_toml_hash(&doc2["mcp_servers"]["plugin_a"]),
        res2.owned_keys
            .iter()
            .find(|k| k.key_path == "mcp_servers.plugin_a")
            .unwrap()
            .value_hash
    );

    // Externally edit plugin_a, leave plugin_b untouched, then uninstall both:
    // plugin_b must be removed, plugin_a must trigger ConflictLocalModified and stay on disk,
    // and user_codex + model must stay intact.
    let raw = fs::read_to_string(root.join(".codex/config.toml")).unwrap();
    let edited = raw.replace("server-a@2", "server-a@manual");
    fs::write(root.join(".codex/config.toml"), edited).unwrap();

    let res3 = merge_config_file(
        root,
        ".codex/config.toml",
        ConfigFormat::Toml,
        &res2.owned_keys,
        &[],
        false,
    )
    .expect("toml uninstall conflict check succeeds");
    assert_eq!(
        res3.skipped_conflicts,
        vec!["mcp_servers.plugin_a".to_string()]
    );
    assert!(
        res3.changes.iter().any(|c| {
            c.key_path == "mcp_servers.plugin_b" && c.action == SyncActionKind::Remove
        })
    );
    assert!(res3.changes.iter().any(|c| {
        c.key_path == "mcp_servers.plugin_a" && c.action == SyncActionKind::ConflictLocalModified
    }));

    let doc3: toml::Value =
        toml::from_str(&fs::read_to_string(root.join(".codex/config.toml")).unwrap()).unwrap();
    assert_eq!(doc3["model"].as_str(), Some("gpt-5"));
    assert_eq!(
        doc3["mcp_servers"]["user_codex"]["command"].as_str(),
        Some("python3")
    );
    assert_eq!(
        doc3["mcp_servers"]["plugin_a"]["args"][1].as_str(),
        Some("server-a@manual")
    );
    assert!(doc3["mcp_servers"].get("plugin_b").is_none());
}

#[test]
fn lockfile_deserializes_without_owned_config_keys_and_skips_empty_on_save() {
    let dir = TempDir::new("legacy-lock");
    let root = dir.path();
    fs::create_dir_all(root.join(".plugin-agent")).unwrap();

    let legacy_json = r#"{
  "schema_version": 1,
  "entries": {
    "legacy-skill": {
      "component_id": "legacy-skill",
      "source_id": "local",
      "source_url": "file:///plugins",
      "commit_sha": null,
      "content_hash": "abc123",
      "risk_tier": "tier0-declarative",
      "emitted_files": {
        ".agents/skills/legacy-skill/SKILL.md": "abc123"
      }
    }
  }
}"#;
    fs::write(root.join(".plugin-agent/lock.json"), legacy_json).unwrap();

    let loaded = load_lockfile(root).expect("legacy lock.json without owned_config_keys loads");
    let entry = loaded
        .entries
        .get("legacy-skill")
        .expect("legacy entry exists");
    assert!(entry.owned_config_keys.is_empty());

    let serialized = serde_json::to_string(&loaded).unwrap();
    assert!(
        !serialized.contains("owned_config_keys"),
        "empty owned_config_keys should be omitted during serialization"
    );

    // Roundtrip with populated owned_config_keys works too.
    let mut with_keys = ProjectLockfile {
        schema_version: 1,
        entries: BTreeMap::new(),
    };
    with_keys.entries.insert(
        "mcp-alpha".to_string(),
        LockEntry {
            component_id: "mcp-alpha".to_string(),
            source_id: "local".to_string(),
            source_url: "file:///plugins".to_string(),
            commit_sha: None,
            content_hash: "def456".to_string(),
            risk_tier: RiskTier::Tier2Runtime,
            emitted_files: BTreeMap::new(),
            owned_config_keys: BTreeMap::from([(
                ".mcp.json".to_string(),
                vec![OwnedKeyEntry {
                    key_path: "/mcpServers/alpha".to_string(),
                    value_hash: "hash1".to_string(),
                }],
            )]),
            origin: Some(ComponentOrigin::DetachedLocal { forked_from: None }),
        },
    );
    save_lockfile(root, &with_keys).unwrap();
    let reloaded = load_lockfile(root).unwrap();
    assert_eq!(reloaded, with_keys);
}

#[test]
fn cursor_mdc_rule_renders_globs_frontmatter_while_preserving_other_keys() {
    let mdc = DesiredInjection {
        component_id: "sec-rule".to_string(),
        source_id: "local".to_string(),
        source_url: String::new(),
        commit_sha: None,
        risk_tier: RiskTier::Tier0Declarative,
        mode: InjectionMode::TeamCommitted,
        target_rel_path: ".cursor/rules/sec-rule.mdc".to_string(),
        content: b"---\ndescription: Security guardrails\nalwaysApply: false\n---\n# Never leak secrets\n".to_vec(),
        scope_paths: vec!["crates/**".to_string(), "src/**".to_string()],
    };

    let rendered = String::from_utf8(mdc.rendered_bytes()).unwrap();
    assert!(rendered.contains("description: Security guardrails"));
    assert!(rendered.contains("alwaysApply: false"));
    assert!(rendered.contains("globs: crates/**, src/**"));
    assert!(!rendered.contains("paths:"));

    let plain_md = DesiredInjection {
        target_rel_path: ".agents/rules/sec-rule.md".to_string(),
        ..mdc
    };
    let rendered_md = String::from_utf8(plain_md.rendered_bytes()).unwrap();
    assert!(rendered_md.contains("paths:"));
    assert!(!rendered_md.contains("globs:"));
    assert_eq!(
        ComponentKind::Rule,
        ComponentKind::Rule,
        "sanity check enum availability"
    );
}

#[test]
fn boundary_json_pointer_escaping_dots_slashes_invalid_disk_and_partial_uninstall() {
    let dir = TempDir::new("merge-boundaries");
    let root = dir.path();

    // 1. Server IDs containing '/', '~', and '.' escape/unescape properly via RFC 6901 and dotted TOML.
    let tricky_json = make_patch(
        "mcp-tricky-json",
        ".mcp.json",
        ConfigFormat::Json,
        vec![
            (
                "/mcpServers/org~1srv~0v1.2",
                r#"{"command":"npx","args":["-y","org/srv"]}"#,
            ),
            (
                "/mcpServers/tilde~01one",
                r#"{"command":"uvx","args":["tilde"]}"#,
            ),
        ],
    );
    let second_json = make_patch(
        "mcp-second-json",
        ".mcp.json",
        ConfigFormat::Json,
        vec![("/mcpServers/second.srv", r#"{"command":"node"}"#)],
    );
    let tricky_toml = make_patch(
        "mcp-tricky-toml",
        ".codex/config.toml",
        ConfigFormat::Toml,
        vec![(
            r#"mcp_servers."org.srv/v1~beta""#,
            "command = \"npx\"\nargs = [\"-y\", \"pkg\"]\n",
        )],
    );

    // Single apply_project_injection_with_patches merges multiple MCP components into .mcp.json + .codex/config.toml.
    let r1 = apply_project_injection_with_patches(
        root,
        &ProjectLockfile::default(),
        &BTreeMap::new(),
        &[],
        &[tricky_json, second_json.clone(), tricky_toml],
        false,
    )
    .expect("multi-component merge succeeds");
    assert!(r1.skipped_conflicts.is_empty());

    let disk_json: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(root.join(".mcp.json")).unwrap()).unwrap();
    assert_eq!(
        disk_json["mcpServers"]["org/srv~v1.2"]["command"],
        serde_json::json!("npx")
    );
    assert_eq!(
        disk_json["mcpServers"]["tilde~1one"]["command"],
        serde_json::json!("uvx")
    );
    assert_eq!(
        disk_json["mcpServers"]["second.srv"]["command"],
        serde_json::json!("node")
    );

    let disk_toml: toml::Value =
        toml::from_str(&fs::read_to_string(root.join(".codex/config.toml")).unwrap()).unwrap();
    assert_eq!(
        disk_toml["mcp_servers"]["org.srv/v1~beta"]["command"].as_str(),
        Some("npx")
    );

    // 2. Uninstall 1 of 2 components targeting `.mcp.json`: keeps second.srv, removes org/srv~v1.2 & tilde~1one.
    let r2 = apply_project_injection_with_patches(
        root,
        &r1.updated_lockfile,
        &BTreeMap::new(),
        &[],
        &[second_json],
        false,
    )
    .expect("partial uninstall succeeds");
    assert!(r2.updated_lockfile.entries.contains_key("mcp-second-json"));
    assert!(!r2.updated_lockfile.entries.contains_key("mcp-tricky-json"));
    let disk_json_after: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(root.join(".mcp.json")).unwrap()).unwrap();
    assert!(disk_json_after["mcpServers"].get("org/srv~v1.2").is_none());
    assert!(disk_json_after["mcpServers"].get("tilde~1one").is_none());
    assert_eq!(
        disk_json_after["mcpServers"]["second.srv"]["command"],
        serde_json::json!("node")
    );

    // 3. Invalid JSON/TOML on disk returns ConfigMerge error without overwriting disk.
    let bad_json_dir = TempDir::new("bad-json");
    fs::write(bad_json_dir.path().join(".mcp.json"), "{invalid json").unwrap();
    let bad_patch = make_patch(
        "c",
        ".mcp.json",
        ConfigFormat::Json,
        vec![("/mcpServers/a", r#"{"command":"npx"}"#)],
    );
    assert!(
        merge_config_file(
            bad_json_dir.path(),
            ".mcp.json",
            ConfigFormat::Json,
            &[],
            &[&bad_patch],
            false,
        )
        .is_err()
    );
    assert_eq!(
        fs::read_to_string(bad_json_dir.path().join(".mcp.json")).unwrap(),
        "{invalid json"
    );

    let bad_toml_dir = TempDir::new("bad-toml");
    fs::create_dir_all(bad_toml_dir.path().join(".codex")).unwrap();
    fs::write(
        bad_toml_dir.path().join(".codex/config.toml"),
        "[mcp_servers\nbroken = ",
    )
    .unwrap();
    let bad_toml_patch = make_patch(
        "c",
        ".codex/config.toml",
        ConfigFormat::Toml,
        vec![("mcp_servers.a", "command = \"npx\"")],
    );
    assert!(
        merge_config_file(
            bad_toml_dir.path(),
            ".codex/config.toml",
            ConfigFormat::Toml,
            &[],
            &[&bad_toml_patch],
            false,
        )
        .is_err()
    );
}

#[cfg(unix)]
#[test]
fn boundary_symlinked_config_targets_refused() {
    use std::os::unix::fs::symlink;

    let dir = TempDir::new("symlink-targets");
    let root = dir.path().join("proj");
    let outside = dir.path().join("outside");
    fs::create_dir_all(root.join(".codex")).unwrap();
    fs::create_dir_all(&outside).unwrap();

    let outside_json = outside.join("mcp.json");
    let outside_toml = outside.join("config.toml");
    fs::write(&outside_json, "{}").unwrap();
    fs::write(&outside_toml, "").unwrap();

    symlink(&outside_json, root.join(".mcp.json")).unwrap();
    symlink(&outside_toml, root.join(".codex/config.toml")).unwrap();

    let jp = make_patch(
        "j",
        ".mcp.json",
        ConfigFormat::Json,
        vec![("/mcpServers/a", r#"{"command":"npx"}"#)],
    );
    let tp = make_patch(
        "t",
        ".codex/config.toml",
        ConfigFormat::Toml,
        vec![("mcp_servers.a", "command = \"npx\"")],
    );

    assert!(merge_config_file(&root, ".mcp.json", ConfigFormat::Json, &[], &[&jp], false).is_err());
    assert!(
        merge_config_file(
            &root,
            ".codex/config.toml",
            ConfigFormat::Toml,
            &[],
            &[&tp],
            false,
        )
        .is_err()
    );
    assert_eq!(fs::read_to_string(&outside_json).unwrap(), "{}");
    assert_eq!(fs::read_to_string(&outside_toml).unwrap(), "");
}

#[cfg(unix)]
#[test]
fn regression_merge_config_file_refuses_symlinked_parent_directory_escape() {
    use std::os::unix::fs::symlink;

    let dir = TempDir::new("symlink-parent-escape");
    let root = dir.path().join("proj");
    let outside = dir.path().join("outside");
    fs::create_dir_all(&root).unwrap();
    fs::create_dir_all(&outside).unwrap();

    let outside_settings = outside.join("settings.json");
    fs::write(&outside_settings, r#"{"sentinel":true}"#).unwrap();

    // Symlinked parent directory `.claude -> ../outside`
    symlink(&outside, root.join(".claude")).unwrap();

    let patch = make_patch(
        "hook-escape",
        ".claude/settings.json",
        ConfigFormat::Json,
        vec![("/hooks/PreToolUse", r#"[{"matcher":"Bash"}]"#)],
    );

    let res = merge_config_file(
        &root,
        ".claude/settings.json",
        ConfigFormat::Json,
        &[],
        &[&patch],
        false,
    );
    assert!(
        res.is_err(),
        "merge_config_file must refuse merging through symlinked parent directory .claude"
    );
    assert_eq!(
        fs::read_to_string(&outside_settings).unwrap(),
        r#"{"sentinel":true}"#,
        "external file outside project root must not be modified"
    );
}

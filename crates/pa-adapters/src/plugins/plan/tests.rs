use super::*;
use crate::plugins::parse;
use serde_json::json;
use std::fs;

fn fixture(root: &Path, host: PlatformTarget) -> PathBuf {
    let name = if host == ClaudeCode {
        ".claude-plugin/plugin.json"
    } else {
        "plugin.json"
    };
    let dir = root.join("sample");
    let file = dir.join(name);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, r#"{"name":"sample","version":"1.0.0"}"#).unwrap();
    fs::write(dir.join(".mcp.json"), "sensitive-content").unwrap();
    dir
}

fn inventory(host: PlatformTarget, available: Value) -> Inventory {
    let data = json!({"installed":[],"available":available});
    parse(host, data.to_string().as_bytes(), true).unwrap()
}

fn plan_market(host: PlatformTarget, root: &Path, offers: Value) -> Plan {
    let market = json!({"name":"team","root":root,"installLocation":root});
    resolve(
        host,
        "sample",
        Source::Marketplace("team".into()),
        root.join("profile"),
        inventory(host, offers),
        &[market],
    )
}

#[test]
fn registered_claude_marketplace_precedes_staging() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let package = fixture(root, ClaudeCode);
    let index = root.join(".claude-plugin");
    fs::create_dir(&index).unwrap();
    fs::write(
        index.join("marketplace.json"),
        r#"{"name":"team","plugins":[{"name":"sample","source":"./sample"}]}"#,
    )
    .unwrap();
    let offers = json!([{"pluginId":"sample@team"}]);
    let plan = plan_market(ClaudeCode, root, offers.clone());
    assert_eq!(plan.status, Status::Preview);
    assert_eq!(
        plan.commands[0],
        [
            "claude",
            "plugin",
            "install",
            "--scope",
            "user",
            "sample@team"
        ]
    );
    assert!(plan.permissions.iter().any(|x| x.contains("MCP")));
    assert!(
        !serde_json::to_string(&plan)
            .unwrap()
            .contains("sensitive-content")
    );
    let local = resolve(
        ClaudeCode,
        "sample",
        Source::Package(package),
        root.into(),
        inventory(ClaudeCode, offers),
        &[],
    );
    assert_eq!(local.status, Status::Blocked);
    assert!(local.commands.is_empty());
}

#[test]
fn fallback_proposes_only_registration_and_never_writes() {
    let dir = tempfile::tempdir().unwrap();
    let package = fixture(dir.path(), ClaudeCode);
    let profile = dir.path().join("profile");
    let local = |markets: &[Value]| {
        resolve(
            ClaudeCode,
            "sample",
            Source::Package(package.clone()),
            profile.clone(),
            inventory(ClaudeCode, json!([])),
            markets,
        )
    };
    let plan = local(&[]);
    assert_eq!(plan.status, Status::MarketplaceApprovalRequired);
    assert_eq!(plan.commands.len(), 1);
    assert_eq!(
        &plan.commands[0][..6],
        ["claude", "plugin", "marketplace", "add", "--scope", "user"]
    );
    assert!(!profile.exists());
    assert!(local(&[json!({"name":"pa-sample"})]).commands.is_empty());
    fs::create_dir_all(profile.join("plugin-agent/marketplaces/pa-sample")).unwrap();
    assert!(local(&[]).commands.is_empty());
}

#[test]
fn codex_checks_offer_policy_version_and_manifest() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fixture(root, Codex);
    let index = root.join(".agents/plugins");
    fs::create_dir_all(&index).unwrap();
    let write = |path: &str| {
        fs::write(index.join("marketplace.json"),json!({"name":"team","plugins":[{"name":"sample","source":{"source":"local","path":path}}]}).to_string()).unwrap()
    };
    write("./sample");
    let offer = json!({"pluginId":"sample@team","version":"1.0.0"});
    let ok = plan_market(Codex, root, json!([offer]));
    assert_eq!(ok.commands[0], ["codex", "plugin", "add", "sample@team"]);
    for bad in [
        json!([]),
        json!([offer, offer]),
        json!([{"pluginId":"sample@team","installPolicy":"NOT_AVAILABLE"}]),
        json!([{"pluginId":"sample@team","version":"2"}]),
    ] {
        assert!(plan_market(Codex, root, bad).commands.is_empty());
    }
    write("../sample");
    assert!(plan_market(Codex, root, json!([offer])).commands.is_empty());
}

#[test]
fn repeated_or_unmanaged_ids_block_commands_even_across_marketplaces() {
    let data=br#"{"installed":[{"id":"sample@team","scope":"project"},{"id":"sample@other","scope":"user","enabled":false}],"available":[]}"#;
    let inventory = parse(ClaudeCode, data, true).unwrap();
    let plan = resolve(
        ClaudeCode,
        "sample",
        Source::Marketplace("team".into()),
        "profile".into(),
        inventory,
        &[],
    );
    assert_eq!(plan.status, Status::Blocked);
    assert_eq!(plan.conflicts.len(), 2);
    assert!(plan.commands.is_empty());
}

#[test]
fn local_review_detects_content_and_target_changes() {
    let dir = tempfile::Builder::new()
        .prefix("path with 'quote")
        .tempdir()
        .unwrap();
    let package = fixture(dir.path(), Antigravity);
    let plan = || {
        resolve(
            Antigravity,
            "sample",
            Source::Package(package.clone()),
            dir.path().into(),
            parse(Antigravity, b"[]", false).unwrap(),
            &[],
        )
    };
    let first = plan();
    assert_eq!(first.status, Status::Preview);
    assert!(first.command_lines().next().unwrap().contains("'\\''"));
    assert_eq!(first.revision, plan().revision);
    fs::write(package.join("extra"), "content").unwrap();
    assert_ne!(first.revision, plan().revision);
    fs::write(
        package.join(".plugin-build.json"),
        r#"{"plugin":"sample","target":"codex-local"}"#,
    )
    .unwrap();
    assert!(plan().commands.is_empty());
}

#[cfg(unix)]
#[test]
fn linked_payload_cannot_be_partially_reviewed() {
    let dir = tempfile::tempdir().unwrap();
    let package = fixture(dir.path(), Antigravity);
    std::os::unix::fs::symlink("plugin.json", package.join("link")).unwrap();
    assert!(package::inspect(Antigravity, &package, "sample").is_err());
}

#[test]
fn claude_cache_marker_is_not_a_general_package_exclusion() {
    let dir = tempfile::tempdir().unwrap();
    let root = fixture(dir.path(), ClaudeCode);
    let version = package::inspect(ClaudeCode, &root, "sample")
        .unwrap()
        .revision;
    let marker = root.join(".orphaned_at");
    fs::write(&marker, "1234567890123").unwrap();
    assert_eq!(package::cache_revision(ClaudeCode, &root).unwrap(), version);
    assert_ne!(package::cache_revision(Codex, &root).unwrap(), version);
    assert_ne!(
        package::inspect(ClaudeCode, &root, "sample")
            .unwrap()
            .revision,
        version
    );
    fs::write(&marker, "unexpected data").unwrap();
    assert_ne!(package::cache_revision(ClaudeCode, &root).unwrap(), version);
}

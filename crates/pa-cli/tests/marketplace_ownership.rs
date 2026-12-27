#![cfg(target_os = "linux")]

use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

const SETUP: &[&str] = &["install", "demo", "--package", "pkg"];
const REMOVE: &[&str] = &["plugins", "unregister-marketplace", "demo"];
const RECORD: &str = "profile/plugin-agent/records/claude-code/marketplaces/demo.json";
const STAGE: &str = "profile/plugin-agent/marketplaces/pa-demo";

fn fixture() -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::create_dir_all(root.join("pkg/.claude-plugin")).unwrap();
    fs::write(
        root.join("pkg/.claude-plugin/plugin.json"),
        r#"{"name":"demo","version":"1"}"#,
    )
    .unwrap();
    fs::write(root.join("markets"), "[]").unwrap();
    let host = root.join("claude");
    fs::write(&host, r#"#!/bin/sh
set -eu
case "$2:$3" in
    list:--json)
        if test "${4:-}" = --available; then echo '{"installed":[],"available":[]}'
        else echo '[]'; fi ;;
    marketplace:list) cat "$HOME/markets" ;;
    marketplace:add)
        printf '[{"name":"pa-demo","source":"directory","path":"%s","installLocation":"%s"}]' "$6" "$6" > "$HOME/markets"
        test ! -f "$HOME/interrupt" ;;
    marketplace:remove)
        test "$4 $5 $6" = "--scope user pa-demo"
        echo remove >> "$HOME/calls"
        test -f "$HOME/noop" || echo '[]' > "$HOME/markets" ;;
    *) exit 99 ;;
esac
"#).unwrap();
    fs::set_permissions(host, fs::Permissions::from_mode(0o700)).unwrap();
    tmp
}

fn run(root: &Path, args: &[&str], approval: Option<&str>, success: bool) -> Value {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_pa"));
    cmd.current_dir(root)
        .env("HOME", root)
        .env("CLAUDE_CONFIG_DIR", root.join("profile"))
        .env("PATH", format!("{}:/usr/bin:/bin", root.display()))
        .args(args)
        .args(["--target", "claude-code", "--scope", "global", "--json"]);
    if let Some(id) = approval {
        cmd.args(["--apply", id]);
    } else {
        cmd.arg("--dry-run");
    }
    let out = cmd.output().unwrap();
    assert_eq!(out.status.success(), success, "{out:?}");
    let result: Value = serde_json::from_slice(if out.stdout.is_empty() {
        &out.stderr
    } else {
        &out.stdout
    })
    .unwrap();
    if !success {
        assert!(result.get("plan_id").is_none());
        assert!(result.get("commands").is_none());
    }
    result
}

fn review(root: &Path, args: &[&str]) -> String {
    run(root, args, None, true)["plan_id"]
        .as_str()
        .unwrap()
        .into()
}

fn setup(root: &Path) {
    run(root, SETUP, Some(&review(root, SETUP)), true);
}

#[test]
fn matching_name_or_directory_without_receipt_never_authorizes_removal() {
    let tmp = fixture();
    let root = tmp.path();
    for path in [root.join("foreign"), root.join(STAGE)] {
        fs::create_dir_all(&path).unwrap();
        fs::write(path.join("personal"), "keep").unwrap();
        fs::write(
            root.join("markets"),
            json!([{"name":"pa-demo","installLocation":path}]).to_string(),
        )
        .unwrap();
        run(root, REMOVE, None, false);
        assert!(path.join("personal").exists());
    }
    assert!(!root.join("calls").exists());
}

#[test]
fn changed_registration_or_staged_payload_blocks_preview_and_stale_approval() {
    let tmp = fixture();
    let root = tmp.path();
    setup(root);
    let approval = review(root, REMOVE);
    let list = root.join("markets");
    let original: Value = serde_json::from_slice(&fs::read(&list).unwrap()).unwrap();
    let row = &original[0];
    for changed in [
        json!([{"name":"pa-demo","installLocation":root.join("foreign")}]),
        json!([{"name":"pa-demo","installLocation":root.join(STAGE),"path":root.join("foreign")}]),
        json!([{"name":"pa-demo","installLocation":root.join(STAGE),"scope":"project"}]),
        json!([{"name":"pa-demo","installLocation":root.join(STAGE),"source":"git"}]),
        json!([{"name":"other","installLocation":root.join(STAGE)}]),
        json!([row, row]),
    ] {
        fs::write(&list, changed.to_string()).unwrap();
        run(root, REMOVE, None, false);
        run(root, REMOVE, Some(&approval), false);
    }
    fs::write(list, original.to_string()).unwrap();
    let index = root.join(STAGE).join(".claude-plugin/marketplace.json");
    let saved = root.join("saved-index");
    fs::rename(&index, &saved).unwrap();
    run(root, REMOVE, None, false);
    std::os::unix::fs::symlink(&saved, &index).unwrap();
    run(root, REMOVE, Some(&approval), false);
    fs::remove_file(&index).unwrap();
    fs::write(&index, r#"{"name":"pa-demo","plugins":[]}"#).unwrap();
    run(root, REMOVE, None, false);
    run(root, REMOVE, Some(&approval), false);
    fs::rename(saved, index).unwrap();
    for relative in ["personal", ".claude-plugin/extra", "demo/changed"] {
        let path = root.join(STAGE).join(relative);
        fs::write(&path, "keep").unwrap();
        run(root, REMOVE, None, false);
        run(root, REMOVE, Some(&approval), false);
        assert!(path.exists());
        fs::remove_file(path).unwrap();
    }
    assert!(!root.join("calls").exists());
    assert!(root.join(RECORD).exists());
}

#[test]
fn unfinished_registration_requires_explicit_recovery_before_removal() {
    let tmp = fixture();
    let root = tmp.path();
    fs::write(root.join("interrupt"), "").unwrap();
    run(root, SETUP, Some(&review(root, SETUP)), false);
    let error = run(root, REMOVE, None, false);
    assert!(error["error"].as_str().unwrap().contains("reconcile"));
    let recovery = run(root, SETUP, None, true);
    assert_eq!(recovery["commands"], json!([]));
    run(root, SETUP, recovery["plan_id"].as_str(), true);
    let approval = review(root, REMOVE);
    fs::write(root.join("noop"), "").unwrap();
    run(root, REMOVE, Some(&approval), false);
    assert!(root.join(STAGE).exists() && root.join(RECORD).exists());
    fs::remove_file(root.join("noop")).unwrap();
    run(root, REMOVE, Some(&approval), true);
    assert!(!root.join(STAGE).exists() && !root.join(RECORD).exists());
    assert!(root.join("pkg/.claude-plugin/plugin.json").exists());
}

#[test]
fn missing_registration_requires_new_local_cleanup_approval() {
    let tmp = fixture();
    let root = tmp.path();
    setup(root);
    let approval = review(root, REMOVE);
    fs::write(root.join("markets"), "[]").unwrap();
    run(root, REMOVE, Some(&approval), false);
    let cleanup = run(root, REMOVE, None, true);
    assert_eq!(cleanup["commands"], json!([]));
    run(root, REMOVE, cleanup["plan_id"].as_str(), true);
    assert!(!root.join("calls").exists());
    assert!(!root.join(STAGE).exists() && !root.join(RECORD).exists());
}

#[test]
fn receipt_identity_and_staged_revision_are_bound_to_approval() {
    let tmp = fixture();
    let root = tmp.path();
    setup(root);
    let approval = review(root, REMOVE);
    let record = root.join(RECORD);
    let original = fs::read(&record).unwrap();
    for (field, value) in [
        ("/action", "install"),
        ("/identity/profile", "/other"),
        ("/identity/host", "codex"),
        ("/identity/id", "other"),
        ("/identity/source", "pa-other"),
        ("/identity/version", "2"),
        ("/identity/revision", "different"),
    ] {
        let mut receipt: Value = serde_json::from_slice(&original).unwrap();
        *receipt.pointer_mut(field).unwrap() = json!(value);
        fs::write(&record, receipt.to_string()).unwrap();
        run(root, REMOVE, None, false);
        run(root, REMOVE, Some(&approval), false);
    }
    fs::write(record, original).unwrap();
    // A legitimate refresh can keep the same name, path and version.
    fs::write(root.join("pkg/new"), "updated").unwrap();
    setup(root);
    assert_ne!(review(root, REMOVE), approval);
    run(root, REMOVE, Some(&approval), false);
    assert!(!root.join("calls").exists());
    assert!(root.join(STAGE).join("demo/new").exists());
}

#[test]
fn reconciling_an_unverified_setup_does_not_grant_removal_rights() {
    let tmp = fixture();
    let root = tmp.path();
    fs::write(root.join("interrupt"), "").unwrap();
    run(root, SETUP, Some(&review(root, SETUP)), false);
    let reconcile = &["plugins", "reconcile", "demo"];
    let plan = run(root, reconcile, None, true);
    assert_eq!(plan["setup"], true);
    assert_eq!(plan["resolution"], "clear-unverified");
    run(root, reconcile, plan["plan_id"].as_str(), true);
    assert!(!root.join(RECORD).exists());
    run(root, REMOVE, None, false);
    assert!(root.join(STAGE).exists());
    assert!(!root.join("calls").exists());
}

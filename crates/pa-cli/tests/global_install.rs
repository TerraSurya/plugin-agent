#![cfg(target_os = "linux")]

use serde_json::Value;
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;
use std::process::Command;

// Each call spawns the real CLI. The fixture simulates a host which can fail
// after changing the profile or return success without installing anything.
fn profile() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let host = home.join("agy");
    fs::write(&host, r#"#!/bin/sh
set -eu
cache="$HOME/.gemini/config/plugins/sample"
case "$2" in
list)
  if test -f "$HOME/installed"; then
    printf '[{"name":"sample","enabled":%s,"version":"1","source":"antigravity","path":"%s"}]' "$(cat "$HOME/installed")" "$cache"
  else echo '[]'; fi ;;
install)
  echo install >> "$HOME/calls"
  echo sensitive-output >&2
  test ! -e "$HOME/skip" || exit 0
  mkdir -p "$cache"
  cp "$3/plugin.json" "$cache/"
  echo true > "$HOME/installed"
  test ! -e "$HOME/interrupt" || exit 12 ;;
*) exit 99 ;;
esac
"#).unwrap();
    fs::set_permissions(host, fs::Permissions::from_mode(0o700)).unwrap();
    fs::create_dir(home.join("sample")).unwrap();
    fs::write(
        home.join("sample/plugin.json"),
        r#"{"name":"sample","version":"1"}"#,
    )
    .unwrap();
    dir
}

const RECORD: &str = ".gemini/config/plugin-agent/records/antigravity/installs/sample.json";

fn run(home: &Path, extra: &[&str], success: bool) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_pa"))
        .current_dir(home)
        .env("HOME", home)
        .env("PATH", format!("{}:/usr/bin:/bin", home.display()))
        .args([
            "install",
            "sample",
            "--target",
            "antigravity",
            "--scope",
            "global",
            "--package",
            "sample",
            "--json",
        ])
        .args(extra)
        .output()
        .unwrap();
    assert_eq!(output.status.success(), success, "{output:?}");
    assert!(!String::from_utf8_lossy(&output.stderr).contains("sensitive-output"));
    serde_json::from_slice(if output.stdout.is_empty() {
        &output.stderr
    } else {
        &output.stdout
    })
    .unwrap()
}

fn preview(home: &Path) -> String {
    run(home, &["--dry-run"], true)["plan_id"]
        .as_str()
        .unwrap()
        .into()
}

#[test]
fn confirmation_is_bound_to_the_profile_and_contents() {
    let dir = profile();
    let home = dir.path();
    let hash = preview(home);
    assert!(!home.join(".gemini").exists());
    run(profile().path(), &["--apply", &hash], false);
    fs::write(home.join("sample/new"), "changed").unwrap();
    run(home, &["--apply", &hash], false);
    assert!(!home.join("calls").exists());
    assert!(!home.join(RECORD).exists());
}

#[test]
fn reconcile_a_partial_success_without_reinstalling() {
    let dir = profile();
    let home = dir.path();
    fs::write(home.join("interrupt"), "").unwrap();
    run(home, &["--apply", &preview(home)], false);
    let receipt =
        || serde_json::from_slice::<Value>(&fs::read(home.join(RECORD)).unwrap()).unwrap();
    assert_eq!(receipt()["verified"], false);
    let recover = run(home, &["--dry-run"], true);
    assert_eq!(recover["action"], "recover");
    assert_eq!(recover["commands"], serde_json::json!([]));
    run(
        home,
        &["--apply", recover["plan_id"].as_str().unwrap()],
        true,
    );
    assert_eq!(receipt()["verified"], true);
    assert_eq!(receipt()["action"], "install");
    assert_eq!(
        run(home, &["--apply", &preview(home)], true)["action"],
        "already-managed"
    );
    assert_eq!(fs::read_to_string(home.join("calls")).unwrap(), "install\n");
    fs::write(home.join(".gemini/config/plugins/sample/new"), "drift").unwrap();
    run(home, &["--dry-run"], false);
}

#[test]
fn zero_exit_without_native_registration_is_not_success() {
    let dir = profile();
    let home = dir.path();
    fs::write(home.join("skip"), "").unwrap();
    run(home, &["--apply", &preview(home)], false);
    let record: Value = serde_json::from_slice(&fs::read(home.join(RECORD)).unwrap()).unwrap();
    assert_eq!(record["verified"], false);
    assert_eq!(run(home, &["--dry-run"], true)["action"], "install");
}

#[test]
fn adoption_preserves_a_disabled_registration() {
    let dir = profile();
    let home = dir.path();
    let cache = home.join(".gemini/config/plugins/sample");
    fs::create_dir_all(&cache).unwrap();
    fs::copy(home.join("sample/plugin.json"), cache.join("plugin.json")).unwrap();
    fs::write(home.join("installed"), "false").unwrap();
    run(home, &["--dry-run"], false);
    let plan = run(home, &["--adopt", "--dry-run"], true);
    let token = plan["plan_id"].as_str().unwrap();
    run(home, &["--apply", token], false);
    run(home, &["--adopt", "--apply", token], true);
    let record: Value = serde_json::from_slice(&fs::read(home.join(RECORD)).unwrap()).unwrap();
    assert_eq!(record["action"], "adopt");
    assert_eq!(record["previous_enabled"], false);
    assert_eq!(record["enabled"], false);
    assert!(!home.join("calls").exists());
}

#[test]
fn cannot_follow_a_redirected_journal() {
    let dir = profile();
    let home = dir.path();
    let hash = preview(home);
    let path = home.join(RECORD);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    symlink(home.join("unrelated"), &path).unwrap();
    run(home, &["--apply", &hash], false);
    assert!(!home.join("calls").exists());
    assert!(!home.join("unrelated").exists());
}

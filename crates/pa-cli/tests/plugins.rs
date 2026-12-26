#![cfg(target_os = "linux")]

use std::process::Command;

fn plugins(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_pa"))
        .env("PATH", "/nonexistent/pa-no-hosts")
        .args(["plugins", "--json"])
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn capabilities_need_no_host_cli() {
    let output = plugins(&["capabilities"]);
    assert!(output.status.success());
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout).unwrap();
    let codex = rows.iter().find(|r| r["target"] == "codex").unwrap();
    assert_eq!(codex["inventory"], "supported");
    assert_eq!(codex["install"], "native-only");
    assert_eq!(codex["rollback"], "unsupported");
}

#[test]
fn missing_cli_fails_instead_of_reporting_an_empty_profile() {
    let output = plugins(&["list", "--target", "codex"]);
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    let error: serde_json::Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(error["ok"], false);
    assert!(error["error"].as_str().unwrap().contains("codex not found"));
}

#[test]
fn install_requires_explicit_global_dry_run_and_one_source() {
    for args in [
        vec!["--scope", "global", "--marketplace", "demo"],
        vec!["--dry-run", "--marketplace", "demo"],
        vec!["--scope", "project", "--dry-run", "--marketplace", "demo"],
        vec!["--scope", "global", "--dry-run"],
        vec![
            "--scope",
            "global",
            "--dry-run",
            "--marketplace",
            "demo",
            "--package",
            "dir",
        ],
    ] {
        let result = Command::new(env!("CARGO_BIN_EXE_pa"))
            .env("PATH", "/nonexistent/pa-no-hosts")
            .args(["install", "sample", "--target", "codex"])
            .args(args)
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(2));
    }
}

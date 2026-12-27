use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

const LOCK: &str = ".plugin-agent/lock.json";
const CLAUDE: &str = ".claude/skills/demo";
const CODEX: &str = ".agents/skills/demo";

fn fixture(platforms: &[&str]) -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    assert!(
        Command::new("git")
            .current_dir(root)
            .args(["init", "-q", "project"])
            .status()
            .unwrap()
            .success()
    );
    let src = root.join("source");
    fs::create_dir_all(src.join("skills/demo/references")).unwrap();
    fs::write(
        src.join("skills/demo/SKILL.md"),
        "---\nname: demo\ndescription: Example\n---\nBody\n",
    )
    .unwrap();
    fs::write(src.join("skills/demo/references/example.md"), "example").unwrap();
    fs::write(
        src.join("tools.json"),
        r#"{"mcpServers":{"tools":{"command":"echo","args":[]}}}"#,
    )
    .unwrap();
    fs::write(
        src.join("plugin-source.json"),
        json!({
            "name":"fixture",
            "components":[
                {"id":"demo","kind":"skill","path":"skills/demo/SKILL.md"},
                {"id":"tools","kind":"mcp-server","path":"tools.json","platforms":platforms}
            ]
        })
        .to_string(),
    )
    .unwrap();
    tmp
}

fn inject(root: &Path, target: &str, flags: &[&str], dry: bool) -> std::process::Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_pa"));
    cmd.current_dir(root)
        .args([
            "inject",
            "--project",
            "project",
            "--source",
            "source",
            "--target",
            target,
            "--json",
            "--skill",
            "demo",
            "--skill",
            "tools",
        ])
        .args(flags);
    if dry {
        cmd.arg("--dry-run");
    }
    cmd.output().unwrap()
}

fn read_json(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

fn preview_and_apply(root: &Path, target: &str, flags: &[&str]) -> Value {
    let run = |dry| {
        let out = inject(root, target, flags, dry);
        assert!(out.status.success(), "{out:?}");
        serde_json::from_slice::<Value>(&out.stdout).unwrap()
    };
    let mut preview = run(true);
    assert_eq!(preview["dry_run"], true);
    preview["dry_run"] = json!(false);
    let applied = run(false);
    assert_eq!(preview, applied);
    let lock = root.join("project").join(LOCK);
    if !flags.contains(&"--overlay") {
        assert_eq!(read_json(&lock), applied["updated_lockfile"]);
    }
    applied
}

#[test]
fn unsupported_component_blocks_entire_request_before_any_changes() {
    let tmp = fixture(&["claude-code"]);
    let root = tmp.path();
    let project = root.join("project");
    preview_and_apply(root, "claude-code", &[]);
    let before =
        [LOCK, ".mcp.json", ".git/info/exclude"].map(|p| fs::read(project.join(p)).unwrap());
    for flags in [&[][..], &["--prune"], &["--overlay"]] {
        for dry in [true, false] {
            let out = inject(root, "codex", flags, dry);
            assert!(!out.status.success());
            let error = String::from_utf8_lossy(&out.stderr);
            assert!(
                error.contains("tools") && error.contains("codex"),
                "{out:?}"
            );
            assert_eq!(
                before,
                [LOCK, ".mcp.json", ".git/info/exclude"]
                    .map(|p| fs::read(project.join(p)).unwrap())
            );
            assert!(!project.join(".codex").exists());
            assert!(!project.join(".agents").exists());
            assert!(!project.join(".git/info/plugin-agent-overlay.json").exists());
            assert!(project.join(CLAUDE).join("SKILL.md").exists());
        }
    }
}

#[test]
fn switching_targets_preserves_files_keys_and_ownership_until_explicit_prune() {
    for flags in [&[][..], &["--overlay"]] {
        let tmp = fixture(&[]);
        let root = tmp.path();
        let project = root.join("project");
        preview_and_apply(root, "claude-code", flags);
        let initial = fs::read(project.join(".mcp.json")).unwrap();
        let report = preview_and_apply(root, "codex", flags);
        assert_eq!(report["removed_files"], json!([]));
        assert_eq!(fs::read(project.join(".mcp.json")).unwrap(), initial);
        assert!(
            fs::read_to_string(project.join(".codex/config.toml"))
                .unwrap()
                .contains("tools")
        );
        for dir in [CLAUDE, CODEX] {
            assert!(project.join(dir).join("SKILL.md").exists());
            assert!(project.join(dir).join("references/example.md").exists());
        }
        if flags.is_empty() {
            let entries = &report["updated_lockfile"]["entries"];
            assert_eq!(
                entries["demo"]["emitted_files"].as_object().unwrap().len(),
                4
            );
            assert_eq!(
                entries["tools"]["owned_config_keys"]
                    .as_object()
                    .unwrap()
                    .len(),
                2
            );
        } else {
            assert_eq!(
                read_json(&project.join(".git/info/plugin-agent-overlay.json"))
                    .as_object()
                    .unwrap()
                    .len(),
                6
            );
        }
        let again = preview_and_apply(root, "claude-code", flags);
        assert_eq!(again["written_files"], json!([]));
        assert_eq!(again["removed_files"], json!([]));
        let mut prune = flags.to_vec();
        prune.push("--prune");
        let cleanup = preview_and_apply(root, "codex", &prune);
        assert_eq!(cleanup["removed_files"].as_array().unwrap().len(), 2);
        assert!(
            cleanup["plan"]["changes"]
                .as_array()
                .unwrap()
                .iter()
                .any(|c| c["relative_path"] == ".mcp.json#/mcpServers/tools"
                    && c["action"] == "remove")
        );
        assert!(!project.join(CLAUDE).join("SKILL.md").exists());
        assert!(
            read_json(&project.join(".mcp.json"))["mcpServers"]
                .get("tools")
                .is_none()
        );
        assert!(project.join(CODEX).join("SKILL.md").exists());
    }
}

#[test]
fn inherited_and_nonlocal_constraints_do_not_become_unrestricted() {
    for platforms in [vec!["chatgpt-web"], vec!["unknown"], vec![]] {
        let tmp = fixture(&platforms);
        let root = tmp.path();
        if platforms.is_empty() {
            let path = root.join("source/plugin-source.json");
            let mut manifest = read_json(&path);
            manifest["supported_platforms"] = json!(["claude-code"]);
            fs::write(path, manifest.to_string()).unwrap();
        }
        let out = inject(root, "codex", &[], false);
        assert!(!out.status.success());
        assert!(String::from_utf8_lossy(&out.stderr).contains("codex"));
        assert!(!root.join("project/.agents").exists());
        assert!(!root.join("project/.codex").exists());
        assert!(!root.join("project").join(LOCK).exists());
    }
}

#[test]
fn refreshing_one_target_retires_only_its_stale_references() {
    let tmp = fixture(&["claude-code", "codex-local"]);
    let root = tmp.path();
    let project = root.join("project");
    preview_and_apply(root, "claude-code", &[]);
    preview_and_apply(root, "codex", &[]);
    fs::remove_file(root.join("source/skills/demo/references/example.md")).unwrap();
    let report = preview_and_apply(root, "codex", &[]);
    assert_eq!(
        report["removed_files"],
        json!([format!("{CODEX}/references/example.md")])
    );
    assert!(project.join(CLAUDE).join("references/example.md").exists());
    assert!(!project.join(CODEX).join("references/example.md").exists());
    assert_eq!(
        report["updated_lockfile"]["entries"]["demo"]["emitted_files"]
            .as_object()
            .unwrap()
            .len(),
        3
    );
}

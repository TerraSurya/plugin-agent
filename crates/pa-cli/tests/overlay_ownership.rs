use std::fs;
use std::path::Path;
use std::process::Command;

const SKILL: &str = ".claude/skills/demo/SKILL.md";
const CONFIG: &str = ".mcp.json";
const STATE: &str = ".git/info/plugin-agent-overlay.json";

fn git(project: &Path, args: &[&str]) -> std::process::Output {
    Command::new("git")
        .current_dir(project)
        .args(["-c", "core.excludesFile=/dev/null"])
        .args(args)
        .output()
        .unwrap()
}

fn check_visibility(project: &Path, path: &str, ignored: bool) {
    let check = git(project, &["check-ignore", "-q", "--", path]);
    assert_eq!(
        check.status.code(),
        Some(if ignored { 0 } else { 1 }),
        "{path}"
    );
    let status = git(
        project,
        &[
            "--literal-pathspecs",
            "status",
            "--porcelain",
            "-uall",
            "--",
            path,
        ],
    );
    assert!(status.status.success());
    let expected = if ignored {
        String::new()
    } else {
        format!("?? {path}\n")
    };
    assert_eq!(String::from_utf8(status.stdout).unwrap(), expected);
    let exclude = fs::read_to_string(project.join(".git/info/exclude")).unwrap();
    assert!(exclude.lines().any(|line| line == "*.local"));
}

fn hashes(project: &Path) -> serde_json::Value {
    serde_json::from_slice(&fs::read(project.join(STATE)).unwrap()).unwrap()
}

fn fixture() -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let src = root.join("source");
    let project = root.join("project");
    let original = "---\nname: demo\ndescription: Demo\n---\nOriginal\n";
    let config = r#"{"mcpServers":{"custom":{"command":"echo","args":[]}}}"#;
    for dir in ["skills/demo", "skills/other", "mcp"] {
        fs::create_dir_all(src.join(dir)).unwrap();
    }
    fs::write(src.join("skills/demo/SKILL.md"), original).unwrap();
    fs::write(
        src.join("skills/other/SKILL.md"),
        original.replace("demo", "other"),
    )
    .unwrap();
    fs::write(src.join("mcp/custom.json"), config).unwrap();
    let manifest = serde_json::json!({
        "name":"fixture", "version":"1.0.0", "description":"Fixture",
        "targets":{"claude-code":{}},
        "components":[
            {"id":"demo","kind":"skill","path":"skills/demo/SKILL.md"},
            {"id":"other","kind":"skill","path":"skills/other/SKILL.md"},
            {"id":"custom","kind":"mcp-server","path":"mcp/custom.json","platforms":["claude-code"]}
        ]
    });
    fs::write(src.join("plugin-source.json"), manifest.to_string()).unwrap();
    fs::create_dir_all(project.join(".claude/skills/demo")).unwrap();
    assert!(git(&project, &["init", "-q"]).status.success());
    fs::write(project.join(".git/info/exclude"), "*.local\n").unwrap();
    tmp
}

fn inject(project: &Path, args: &[&str], success: bool) -> serde_json::Value {
    let src = project.parent().unwrap().join("source");
    let out = Command::new(env!("CARGO_BIN_EXE_pa"))
        .arg("inject")
        .arg("--source")
        .arg(&src)
        .arg("--project")
        .arg(project)
        .args(["--target", "claude-code", "--overlay", "--json"])
        .args(args)
        .output()
        .unwrap();
    assert_eq!(out.status.success(), success, "{out:?}");
    serde_json::from_slice::<serde_json::Value>(&out.stdout)
        .unwrap_or_else(|err| panic!("{err}: {out:?}"))
}

#[test]
fn overlay_ownership_respects_existing_files_and_keys() {
    let tmp = fixture();
    let project = tmp.path().join("project");
    let original = fs::read_to_string(tmp.path().join("source/skills/demo/SKILL.md")).unwrap();
    let config = fs::read_to_string(tmp.path().join("source/mcp/custom.json")).unwrap();
    fs::write(project.join(SKILL), &original).unwrap();
    fs::write(project.join(CONFIG), &config).unwrap();
    assert!(git(&project, &["add", "-f", SKILL]).status.success());
    let src = tmp.path().join("source");
    let inject = |args: &[&str], success| inject(&project, args, success);
    let report = inject(&["--skill", "demo", "--skill", "custom"], false);
    assert!(report["written_files"].as_array().unwrap().is_empty());
    assert_eq!(
        report["skipped_conflicts"],
        serde_json::json!([".mcp.json#/mcpServers/custom"])
    );
    assert!(!project.join(STATE).exists());
    fs::write(
        src.join("skills/demo/SKILL.md"),
        original.replace("Original", "Changed"),
    )
    .unwrap();
    let updated = inject(&["--skill", "demo"], false);
    assert_eq!(updated["skipped_conflicts"], serde_json::json!([SKILL]));
    assert!(
        updated["excluded_overlay_paths"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    inject(&["--skill", "other", "--prune"], true);
    assert_eq!(fs::read_to_string(project.join(SKILL)).unwrap(), original);
    assert_eq!(
        fs::read_to_string(project.join(".mcp.json")).unwrap(),
        config
    );
}

#[test]
fn incremental_overlay_keeps_config_excluded_only_when_created_by_overlay() {
    let key = pa_core::encode_overlay_config_key(CONFIG, "/mcpServers/custom");
    for existing in [false, true] {
        let tmp = fixture();
        let project = tmp.path().join("project");
        if existing {
            fs::write(project.join(CONFIG), r#"{"user":true}"#).unwrap();
        }
        inject(&project, &["--skill", "custom"], true);
        let before = hashes(&project);
        assert!(before[&key].is_string());
        check_visibility(&project, CONFIG, !existing);
        fs::create_dir(project.join("nested")).unwrap();
        fs::write(project.join("nested/.mcp.json"), "{}").unwrap();
        check_visibility(&project, "nested/.mcp.json", false);
        let preview = inject(&project, &["--skill", "demo", "--dry-run"], true);
        assert_eq!(hashes(&project), before);
        assert!(!project.join(SKILL).exists());
        let result = inject(&project, &["--skill", "demo"], true);
        assert_eq!(
            preview["excluded_overlay_paths"],
            result["excluded_overlay_paths"]
        );
        assert_eq!(hashes(&project)[&key], before[&key]);
        check_visibility(&project, CONFIG, !existing);
        check_visibility(&project, SKILL, true);
        inject(&project, &["--skill", "custom"], true);
        check_visibility(&project, CONFIG, !existing);
        check_visibility(&project, SKILL, true);
        // A successful prune drops the last key and its exclusion.
        inject(&project, &["--skill", "demo", "--prune"], true);
        assert!(hashes(&project).get(&key).is_none());
        check_visibility(&project, CONFIG, false);
        assert!(!project.join(pa_core::LOCKFILE_REL_PATH).exists());
    }
}

#[test]
fn prune_conflicts_retain_exclusions_and_original_hashes_for_files_and_keys() {
    let tmp = fixture();
    let project = tmp.path().join("project");
    inject(&project, &["--skill", "custom", "--skill", "demo"], true);
    let original = hashes(&project);
    let key = pa_core::encode_overlay_config_key(CONFIG, "/mcpServers/custom");
    assert!(original[SKILL].is_string() && original[&key].is_string());
    fs::write(project.join(SKILL), "local edit").unwrap();
    let edited = r#"{"mcpServers":{"custom":{"command":"edited"}}}"#;
    fs::write(project.join(CONFIG), edited).unwrap();
    let result = inject(&project, &["--skill", "other", "--prune"], false);
    assert_eq!(result["skipped_conflicts"].as_array().unwrap().len(), 2);
    for path in [CONFIG, SKILL] {
        check_visibility(&project, path, true);
    }
    let after = hashes(&project);
    assert_eq!(after[SKILL], original[SKILL]);
    assert_eq!(after[&key], original[&key]);
    assert_eq!(
        fs::read_to_string(project.join(SKILL)).unwrap(),
        "local edit"
    );
    assert_eq!(fs::read_to_string(project.join(CONFIG)).unwrap(), edited);
    assert!(!project.join(pa_core::LOCKFILE_REL_PATH).exists());
}

#[test]
fn unmanaged_conflicts_remain_visible_and_unowned() {
    let tmp = fixture();
    let project = tmp.path().join("project");
    fs::write(project.join(SKILL), "personal skill").unwrap();
    fs::write(project.join(CONFIG), r#"{"mcpServers":{"custom":{}}}"#).unwrap();
    for path in [CONFIG, SKILL] {
        check_visibility(&project, path, false);
    }
    let result = inject(&project, &["--skill", "demo", "--skill", "custom"], false);
    assert_eq!(result["excluded_overlay_paths"], serde_json::json!([]));
    assert!(!project.join(STATE).exists());
    for path in [CONFIG, SKILL] {
        check_visibility(&project, path, false);
    }
}

#[test]
fn git_rules_match_literal_paths_and_preserve_unrelated_entries() {
    let tmp = fixture();
    let project = tmp.path().join("project");
    let exclude = project.join(".git/info/exclude");
    let unrelated = "# local settings\r\n*.local\r\n\r\n";
    fs::write(&exclude, unrelated).unwrap();
    for name in ["file[1].md", "file1.md"] {
        fs::write(project.join(name), "text").unwrap();
    }
    pa_core::sync_git_info_exclude(&project, &["file[1].md".into()]).unwrap();
    check_visibility(&project, "file[1].md", true);
    check_visibility(&project, "file1.md", false);
    pa_core::sync_git_info_exclude(&project, &[]).unwrap();
    assert_eq!(fs::read_to_string(&exclude).unwrap(), unrelated);
}

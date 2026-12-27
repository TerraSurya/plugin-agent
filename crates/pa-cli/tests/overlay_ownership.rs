use std::fs;
use std::process::Command;

#[test]
fn overlay_ownership_respects_existing_files_and_keys() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let src = root.join("source");
    let project = root.join("project");
    let skill = ".claude/skills/demo/SKILL.md";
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
    fs::write(project.join(skill), original).unwrap();
    fs::write(project.join(".mcp.json"), config).unwrap();
    for args in [&["init", "-q"][..], &["add", "-f", skill]] {
        assert!(
            Command::new("git")
                .current_dir(&project)
                .args(args)
                .status()
                .unwrap()
                .success()
        );
    }
    let inject = |args: &[&str], success| {
        let out = Command::new(env!("CARGO_BIN_EXE_pa"))
            .arg("inject")
            .arg("--source")
            .arg(&src)
            .arg("--project")
            .arg(&project)
            .args(["--target", "claude-code", "--overlay", "--json"])
            .args(args)
            .output()
            .unwrap();
        assert_eq!(out.status.success(), success, "{out:?}");
        serde_json::from_slice::<serde_json::Value>(&out.stdout)
            .unwrap_or_else(|err| panic!("{err}: {out:?}"))
    };
    let report = inject(&["--skill", "demo", "--skill", "custom"], false);
    assert!(report["written_files"].as_array().unwrap().is_empty());
    assert_eq!(
        report["skipped_conflicts"],
        serde_json::json!([".mcp.json#/mcpServers/custom"])
    );
    assert!(!project.join(".git/info/plugin-agent-overlay.json").exists());
    fs::write(
        src.join("skills/demo/SKILL.md"),
        original.replace("Original", "Changed"),
    )
    .unwrap();
    let updated = inject(&["--skill", "demo"], false);
    assert_eq!(updated["skipped_conflicts"], serde_json::json!([skill]));
    assert!(
        updated["excluded_overlay_paths"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    inject(&["--skill", "other", "--prune"], true);
    assert_eq!(fs::read_to_string(project.join(skill)).unwrap(), original);
    assert_eq!(
        fs::read_to_string(project.join(".mcp.json")).unwrap(),
        config
    );
}

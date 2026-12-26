use std::fs;
use std::path::PathBuf;

use pa_core::{ProviderKind, load_lockfile, parse_skill_markdown};

use crate::commands::inject::resolve_overlay_state_path;
use crate::commands::inspect::parse_provider_kind;
use crate::commands::skills::prepare_out_dir;
use crate::{Cli, Commands};
use clap::Parser;

use super::*;

#[test]
fn parses_all_provider_kinds() {
    assert_eq!(parse_provider_kind("git").unwrap(), ProviderKind::Git);
    assert_eq!(parse_provider_kind("local").unwrap(), ProviderKind::Local);
    assert_eq!(parse_provider_kind("npm").unwrap(), ProviderKind::Npm);
    assert_eq!(parse_provider_kind("pypi").unwrap(), ProviderKind::Pypi);
    assert_eq!(parse_provider_kind("cargo").unwrap(), ProviderKind::Cargo);
    assert_eq!(
        parse_provider_kind("homebrew").unwrap(),
        ProviderKind::Homebrew
    );
    assert_eq!(parse_provider_kind("brew").unwrap(), ProviderKind::Homebrew);
    assert_eq!(
        parse_provider_kind("release-asset").unwrap(),
        ProviderKind::ReleaseAsset
    );
    assert_eq!(
        parse_provider_kind("remote-http").unwrap(),
        ProviderKind::RemoteHttp
    );
    assert!(parse_provider_kind("proprietary-store").is_err());
}

#[test]
fn cli_runs_sniff_inspect_and_doctor_commands() {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("pa-cli-102-{}-{nanos}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("plugin-source.json"),
        r#"{"name":"cli-demo","version":"0.1.0","description":"CLI test","targets":{"antigravity":{}}}"#,
    )
    .unwrap();

    assert_eq!(
        run(Cli::parse_from([
            "pa",
            "--json",
            "sniff",
            dir.to_str().unwrap(),
        ]))
        .unwrap(),
        ExitCode::SUCCESS
    );
    assert_eq!(
        run(Cli::parse_from([
            "pa",
            "--json",
            "inspect",
            "--provider",
            "npm",
            "@example/mcp@1.0.0",
        ]))
        .unwrap(),
        ExitCode::SUCCESS
    );
    let code = run(Cli::parse_from([
        "pa",
        "--json",
        "doctor",
        dir.to_str().unwrap(),
    ]))
    .unwrap();
    assert_eq!(code, ExitCode::SUCCESS);

    // Missing required env var must return ExitCode::FAILURE while still printing JSON report
    let fail_dir = std::env::temp_dir().join(format!("pa-cli-122-{}-{nanos}", std::process::id()));
    fs::create_dir_all(&fail_dir).unwrap();
    fs::write(
        fail_dir.join("plugin-source.json"),
        r#"{"name":"cli-fail","version":"0.1.0","description":"CLI fail","targets":{"antigravity":{"mcp":{"api":{"type":"streamable-http","url":"https://api.example.invalid/mcp","headers":{"Authorization":"Bearer ${PA_MISSING_TEST_ENV_122}"}}}}}}"#,
    )
    .unwrap();
    let fail_code = run(Cli::parse_from([
        "pa",
        "--json",
        "doctor",
        fail_dir.to_str().unwrap(),
    ]))
    .unwrap();
    assert_eq!(fail_code, ExitCode::FAILURE);
    let _ = fs::remove_dir_all(&fail_dir);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn cli_runs_retrieve_command_with_dependencies() {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("pa-cli-108-{}-{nanos}", std::process::id()));
    let base_dir = dir.join("skills").join("base-rules");
    let async_dir = dir.join("skills").join("rust-async");
    fs::create_dir_all(&base_dir).unwrap();
    fs::create_dir_all(&async_dir).unwrap();
    fs::write(
        base_dir.join("SKILL.md"),
        "---\nname: base-rules\ndescription: Core coding baseline\n---\nFollow core rules.\n",
    )
    .unwrap();
    fs::write(
        async_dir.join("SKILL.md"),
        "---\nname: rust-async\ndescription: Async tokio runtime guide\ndepends_on:\n  - base-rules\n---\nUse async safely.\n",
    )
    .unwrap();

    assert_eq!(
        run(Cli::parse_from([
            "pa",
            "--json",
            "retrieve",
            dir.to_str().unwrap(),
            "--query",
            "tokio async",
            "--budget",
            "500",
        ]))
        .unwrap(),
        ExitCode::SUCCESS
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn cli_reduce_dry_run_out_dir_and_source_overwrite_guard() {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let root = std::env::temp_dir().join(format!("pa-cli-109-{}-{nanos}", std::process::id()));
    let src_dir = root.join("src-skill");
    let out_dir = root.join("out-skill");
    fs::create_dir_all(&src_dir).unwrap();
    let original = "\
---
name: sample-skill
description: \"First concise sentence. Second very verbose sentence with extra narrative.\"
---

## Background

A long historical explanation that should be dropped in aggressive mode.

<!-- remove this comment -->

## Steps

1. Run verification.
";
    let src_file = src_dir.join("SKILL.md");
    fs::write(&src_file, original).unwrap();

    // Dry run leaves source untouched.
    assert_eq!(
        run(Cli::parse_from([
            "pa",
            "--json",
            "reduce",
            src_dir.to_str().unwrap(),
            "--aggressive",
        ]))
        .unwrap(),
        ExitCode::SUCCESS
    );
    assert_eq!(fs::read_to_string(&src_file).unwrap(), original);
    assert!(!out_dir.exists());

    // Writing to a separate output directory succeeds and produces smaller output.
    assert_eq!(
        run(Cli::parse_from([
            "pa",
            "--json",
            "reduce",
            src_dir.to_str().unwrap(),
            "--out",
            out_dir.to_str().unwrap(),
            "--aggressive",
        ]))
        .unwrap(),
        ExitCode::SUCCESS
    );
    let written = fs::read_to_string(out_dir.join("SKILL.md")).unwrap();
    assert!(written.len() < original.len());
    assert!(!written.contains("historical explanation"));
    assert!(written.contains("1. Run verification."));

    // Refusing to overwrite the source directory in place.
    let err = run(Cli::parse_from([
        "pa",
        "reduce",
        src_dir.to_str().unwrap(),
        "--out",
        src_dir.to_str().unwrap(),
    ]))
    .unwrap_err();
    assert!(err.contains("refusing to write"));

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn cli_compile_router_split_hub_and_source_guard() {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let root = std::env::temp_dir().join(format!("pa-cli-110-{}-{nanos}", std::process::id()));
    let src_dir = root.join("src-mega");
    let out_dir = root.join("out-mega");
    fs::create_dir_all(src_dir.join("references")).unwrap();
    fs::write(
        src_dir.join("references").join("setup.md"),
        "existing ref\n",
    )
    .unwrap();

    let mut mega = String::from(
        "---\nname: mega-cli\ndescription: Oversized CLI skill.\n---\n\n## Setup\n\nSetup intro.\n",
    );
    for i in 1..=150 {
        mega.push_str(&format!("Setup line {i}.\n"));
    }
    mega.push_str("\n## Run\n\nRun intro.\n");
    for i in 1..=150 {
        mega.push_str(&format!("Run line {i}.\n"));
    }
    mega.push_str("\n## Verify\n\nVerify intro.\n");
    for i in 1..=150 {
        mega.push_str(&format!("Verify line {i}.\n"));
    }
    fs::write(src_dir.join("SKILL.md"), &mega).unwrap();

    assert_eq!(
        run(Cli::parse_from([
            "pa",
            "--json",
            "compile-router",
            src_dir.to_str().unwrap(),
            "--out",
            out_dir.to_str().unwrap(),
        ]))
        .unwrap(),
        ExitCode::SUCCESS
    );

    let router_md = fs::read_to_string(out_dir.join("SKILL.md")).unwrap();
    let parsed = parse_skill_markdown(&router_md).expect("router parses");
    assert_eq!(parsed.name, "mega-cli");
    assert!(out_dir.join("references").join("setup.md").exists());
    assert!(out_dir.join("references").join("setup-2.md").exists());
    assert!(out_dir.join("references").join("run.md").exists());
    assert!(out_dir.join("references").join("verify.md").exists());

    let err = run(Cli::parse_from([
        "pa",
        "compile-router",
        src_dir.to_str().unwrap(),
        "--out",
        src_dir.to_str().unwrap(),
    ]))
    .unwrap_err();
    assert!(err.contains("refusing to write"));

    // Hub mode
    let hub_root = root.join("hub-src");
    let hub_out = root.join("hub-out");
    fs::create_dir_all(hub_root.join("skills").join("alpha")).unwrap();
    fs::create_dir_all(hub_root.join("skills").join("beta")).unwrap();
    fs::write(
        hub_root.join("skills").join("alpha").join("SKILL.md"),
        "---\nname: alpha\ndescription: Alpha workflow.\n---\nBody.\n",
    )
    .unwrap();
    fs::write(
        hub_root.join("skills").join("beta").join("SKILL.md"),
        "---\nname: beta\ndescription: Beta workflow.\n---\nBody.\n",
    )
    .unwrap();

    assert_eq!(
        run(Cli::parse_from([
            "pa",
            "--json",
            "compile-router",
            hub_root.to_str().unwrap(),
            "--hub",
            "--out",
            hub_out.to_str().unwrap(),
        ]))
        .unwrap(),
        ExitCode::SUCCESS
    );

    let hub_md = fs::read_to_string(hub_out.join("SKILL.md")).unwrap();
    let hub_doc = parse_skill_markdown(&hub_md).expect("hub parses");
    assert_eq!(hub_doc.name, "skill-router");
    assert!(hub_md.contains("`alpha`"));
    assert!(hub_md.contains("`beta`"));

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn cli_parses_mcp_gateway_multiple_roots() {
    let parsed = Cli::parse_from(["pa", "mcp-gateway", "--root", "dir1", "--root", "dir2"]);
    match parsed.command {
        Commands::McpGateway { roots } => {
            assert_eq!(roots, vec![PathBuf::from("dir1"), PathBuf::from("dir2")]);
        }
        other => panic!("expected McpGateway command, got {other:?}"),
    }
}

#[test]
fn cli_inject_preserves_existing_locked_skills_and_persists_overlay_hashes() {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let root = std::env::temp_dir().join(format!("pa-cli-123-inj-{}-{nanos}", std::process::id()));
    let src = root.join("src");
    let project = root.join("project");
    fs::create_dir_all(project.join(".git/info")).unwrap();
    for (name, body) in [
        ("skill-a", "Alpha v1.\n"),
        ("skill-b", "Beta v1.\n"),
        ("skill-c", "Gamma v1.\n"),
    ] {
        let dir = src.join("skills").join(name);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("SKILL.md"),
            format!("---\nname: {name}\ndescription: Desc {name}.\n---\n{body}"),
        )
        .unwrap();
    }

    // 1. Inject skill-a, then skill-b (additive default preserves skill-a)
    assert_eq!(
        run(Cli::parse_from([
            "pa",
            "inject",
            "--project",
            project.to_str().unwrap(),
            "--source",
            src.to_str().unwrap(),
            "--skill",
            "skill-a",
        ]))
        .unwrap(),
        ExitCode::SUCCESS
    );
    assert_eq!(
        run(Cli::parse_from([
            "pa",
            "inject",
            "--project",
            project.to_str().unwrap(),
            "--source",
            src.to_str().unwrap(),
            "--skill",
            "skill-b",
        ]))
        .unwrap(),
        ExitCode::SUCCESS
    );
    assert!(project.join(".agents/skills/skill-a/SKILL.md").is_file());
    assert!(project.join(".agents/skills/skill-b/SKILL.md").is_file());
    let lock = load_lockfile(&project).unwrap();
    assert!(lock.entries.values().any(|e| e.component_id == "skill-a"));
    assert!(lock.entries.values().any(|e| e.component_id == "skill-b"));

    // 2. Inject skill-c as LocalOverlay: keeps skill-a/b and writes overlay hashes + exclude
    assert_eq!(
        run(Cli::parse_from([
            "pa",
            "inject",
            "--project",
            project.to_str().unwrap(),
            "--source",
            src.to_str().unwrap(),
            "--skill",
            "skill-c",
            "--overlay",
        ]))
        .unwrap(),
        ExitCode::SUCCESS
    );
    assert!(project.join(".agents/skills/skill-a/SKILL.md").is_file());
    assert!(project.join(".agents/skills/skill-b/SKILL.md").is_file());
    assert!(project.join(".agents/skills/skill-c/SKILL.md").is_file());
    let exclude = fs::read_to_string(project.join(".git/info/exclude")).unwrap();
    assert!(exclude.contains(".agents/skills/skill-c/SKILL.md"));
    assert!(resolve_overlay_state_path(&project).is_file());

    // 3. Update skill-c upstream and re-run --overlay (must update cleanly, no false conflict)
    fs::write(
        src.join("skills/skill-c/SKILL.md"),
        "---\nname: skill-c\ndescription: Desc skill-c.\n---\nGamma v2.\n",
    )
    .unwrap();
    assert_eq!(
        run(Cli::parse_from([
            "pa",
            "inject",
            "--project",
            project.to_str().unwrap(),
            "--source",
            src.to_str().unwrap(),
            "--skill",
            "skill-c",
            "--overlay",
        ]))
        .unwrap(),
        ExitCode::SUCCESS
    );
    assert!(
        fs::read_to_string(project.join(".agents/skills/skill-c/SKILL.md"))
            .unwrap()
            .contains("Gamma v2.")
    );

    // 4. Local edit conflict on skill-a returns ExitCode::FAILURE
    fs::write(
        project.join(".agents/skills/skill-a/SKILL.md"),
        "user local edit\n",
    )
    .unwrap();
    assert_eq!(
        run(Cli::parse_from([
            "pa",
            "inject",
            "--project",
            project.to_str().unwrap(),
            "--source",
            src.to_str().unwrap(),
            "--skill",
            "skill-a",
        ]))
        .unwrap(),
        ExitCode::FAILURE
    );

    // 5. Explicit --prune removes untouched locked & overlay entries cleanly
    // Restore skill-a first so prune removes it without conflict
    let _ = fs::remove_file(project.join(".agents/skills/skill-a/SKILL.md"));
    assert_eq!(
        run(Cli::parse_from([
            "pa",
            "inject",
            "--project",
            project.to_str().unwrap(),
            "--source",
            src.to_str().unwrap(),
            "--skill",
            "skill-b",
            "--prune",
        ]))
        .unwrap(),
        ExitCode::SUCCESS
    );
    assert!(!project.join(".agents/skills/skill-c/SKILL.md").exists());
    assert!(project.join(".agents/skills/skill-b/SKILL.md").is_file());
    let lock_after = load_lockfile(&project).unwrap();
    assert_eq!(lock_after.entries.len(), 1);
    assert!(
        lock_after
            .entries
            .values()
            .any(|e| e.component_id == "skill-b")
    );
    assert!(!resolve_overlay_state_path(&project).exists());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn cli_budget_returns_failure_exit_code_when_over_budget() {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let root = std::env::temp_dir().join(format!("pa-cli-123-bgt-{}-{nanos}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let skill = root.join("SKILL.md");
    fs::write(
        &skill,
        "---\nname: budget-demo\ndescription: Token budget test skill.\n---\nBody text with several tokens.\n",
    )
    .unwrap();

    assert_eq!(
        run(Cli::parse_from([
            "pa",
            "budget",
            "--limit",
            "1",
            skill.to_str().unwrap(),
        ]))
        .unwrap(),
        ExitCode::FAILURE
    );
    assert_eq!(
        run(Cli::parse_from([
            "pa",
            "budget",
            "--limit",
            "10000",
            skill.to_str().unwrap(),
        ]))
        .unwrap(),
        ExitCode::SUCCESS
    );

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn cli_prepare_out_dir_blocks_nested_inside_source_and_allows_parent_escape() {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let root = std::env::temp_dir().join(format!("pa-cli-123-out-{}-{nanos}", std::process::id()));
    let src = root.join("src");
    fs::create_dir_all(src.join("sub")).unwrap();

    // Non-existent nested subdir inside src must be rejected WITHOUT creating it
    let inside = src.join("new-dir").join("nested");
    let err = prepare_out_dir(&src, &inside).unwrap_err();
    assert!(err.contains("refusing to write"));
    assert!(!src.join("new-dir").exists());

    // Path traversing out of src via `..` must succeed instead of false-rejecting ancestor
    let outside = src.join("sub").join("..").join("..").join("escaped-out");
    let resolved = prepare_out_dir(&src, &outside).expect("outside path allowed");
    assert_eq!(
        resolved,
        fs::canonicalize(root.join("escaped-out")).unwrap()
    );

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn cli_compile_router_refuses_symlinked_references_and_copies_nested_refs() {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let root = std::env::temp_dir().join(format!("pa-cli-123-ref-{}-{nanos}", std::process::id()));
    let src = root.join("src-skill");
    let out_ok = root.join("out-ok");
    let out_bad = root.join("out-bad");
    let external = root.join("external");
    fs::create_dir_all(src.join("references/nested")).unwrap();
    fs::create_dir_all(&out_bad).unwrap();
    fs::create_dir_all(&external).unwrap();
    fs::write(
        src.join("SKILL.md"),
        "---\nname: nested-ref-skill\ndescription: Nested ref test.\n---\nBody.\n",
    )
    .unwrap();
    fs::write(src.join("references/nested/guide.md"), "nested guide\n").unwrap();

    assert_eq!(
        run(Cli::parse_from([
            "pa",
            "compile-router",
            src.to_str().unwrap(),
            "--out",
            out_ok.to_str().unwrap(),
        ]))
        .unwrap(),
        ExitCode::SUCCESS
    );
    assert_eq!(
        fs::read_to_string(out_ok.join("references/nested/guide.md")).unwrap(),
        "nested guide\n"
    );

    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&external, out_bad.join("references")).unwrap();
        let err = run(Cli::parse_from([
            "pa",
            "compile-router",
            src.to_str().unwrap(),
            "--out",
            out_bad.to_str().unwrap(),
        ]))
        .unwrap_err();
        assert!(err.contains("symlink"));
        assert!(!external.join("nested").exists());
    }

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn cli_inject_preserves_siblings_hash_paths_and_merges_hooks() {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let root = std::env::temp_dir().join(format!("pa-cli-143-{}-{nanos}", std::process::id()));
    let src = root.join("src");
    let proj = root.join("proj");
    fs::create_dir_all(src.join("mcp")).unwrap();
    fs::create_dir_all(src.join("hooks")).unwrap();
    fs::create_dir_all(src.join("skills/c#")).unwrap();
    fs::create_dir_all(proj.join(".git/info")).unwrap();

    fs::write(
        src.join("plugin-source.json"),
        r#"{
  "name": "cli-143",
  "version": "0.1.0",
  "description": "Regression fixture",
  "targets": { "claude-code": {}, "antigravity": {} },
  "components": [
    { "id": "mcp-a", "kind": "mcp-server", "path": "mcp/mcp-a.json", "platforms": ["claude-code"] },
    { "id": "mcp-b", "kind": "mcp-server", "path": "mcp/mcp-b.json", "platforms": ["claude-code"] },
    { "id": "hook-a", "kind": "hook", "path": "hooks/hook-a.json", "platforms": ["claude-code"] },
    { "id": "hook-b", "kind": "hook", "path": "hooks/hook-b.json", "platforms": ["claude-code"] }
  ]
}"#,
    )
    .unwrap();
    fs::write(
        src.join("mcp/mcp-a.json"),
        r#"{"mcpServers":{"mcp-a":{"command":"echo","args":["a"]}}}"#,
    )
    .unwrap();
    fs::write(
        src.join("mcp/mcp-b.json"),
        r#"{"mcpServers":{"mcp-b":{"command":"echo","args":["b"]}}}"#,
    )
    .unwrap();
    fs::write(
        src.join("hooks/hook-a.json"),
        r#"{"hooks":{"PreToolUse":[{"matcher":"Bash","hooks":[{"type":"command","command":"echo a"}]}]}}"#,
    )
    .unwrap();
    fs::write(
        src.join("hooks/hook-b.json"),
        r#"{"hooks":{"PreToolUse":[{"matcher":"Edit","hooks":[{"type":"command","command":"echo b"}]}]}}"#,
    )
    .unwrap();
    fs::write(
        src.join("skills/c#/SKILL.md"),
        "---\nname: csharp-guide\ndescription: C# skill\n---\nBody\n",
    )
    .unwrap();

    // 1. TeamCommitted: injecting mcp-b without --prune preserves mcp-a on disk and in lock.json.
    assert_eq!(
        run(Cli::parse_from([
            "pa",
            "inject",
            "--project",
            proj.to_str().unwrap(),
            "--source",
            src.to_str().unwrap(),
            "--source-id",
            "cli-143",
            "--target",
            "claude-code",
            "--skill",
            "mcp-a",
        ]))
        .unwrap(),
        ExitCode::SUCCESS
    );
    assert_eq!(
        run(Cli::parse_from([
            "pa",
            "inject",
            "--project",
            proj.to_str().unwrap(),
            "--source",
            src.to_str().unwrap(),
            "--source-id",
            "cli-143",
            "--target",
            "claude-code",
            "--skill",
            "mcp-b",
        ]))
        .unwrap(),
        ExitCode::SUCCESS
    );
    let team_mcp: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(proj.join(".mcp.json")).unwrap()).unwrap();
    assert!(team_mcp["mcpServers"].get("mcp-a").is_some());
    assert!(team_mcp["mcpServers"].get("mcp-b").is_some());
    let lock = load_lockfile(&proj).unwrap();
    assert!(lock.entries.contains_key("mcp-a"));
    assert!(lock.entries.contains_key("mcp-b"));

    // 2. Two Claude hooks on the same event combine cleanly without collision.
    assert_eq!(
        run(Cli::parse_from([
            "pa",
            "inject",
            "--project",
            proj.to_str().unwrap(),
            "--source",
            src.to_str().unwrap(),
            "--source-id",
            "cli-143",
            "--target",
            "claude-code",
            "--skill",
            "hook-a",
            "--skill",
            "hook-b",
        ]))
        .unwrap(),
        ExitCode::SUCCESS
    );
    let settings: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(proj.join(".claude/settings.json")).unwrap())
            .unwrap();
    assert_eq!(settings["hooks"]["PreToolUse"].as_array().unwrap().len(), 2);

    // 3. LocalOverlay: injecting mcp-b without --prune preserves mcp-a AND `#` skill path overlay.
    let proj_ov = root.join("proj-overlay");
    fs::create_dir_all(proj_ov.join(".git/info")).unwrap();
    // Seed a `#` whole-file overlay entry directly to verify decode_overlay_config_key preserves it.
    let hash_skill_rel = ".agents/skills/c#/SKILL.md";
    let hash_skill_full = proj_ov.join(hash_skill_rel);
    fs::create_dir_all(hash_skill_full.parent().unwrap()).unwrap();
    let hash_skill_bytes = b"---\nname: csharp\ndescription: C# overlay\n---\nBody\n";
    fs::write(&hash_skill_full, hash_skill_bytes).unwrap();
    let ov_state_path = resolve_overlay_state_path(&proj_ov);
    fs::write(
        &ov_state_path,
        serde_json::json!({
            hash_skill_rel: pa_core::sha256_hex(hash_skill_bytes)
        })
        .to_string(),
    )
    .unwrap();

    assert_eq!(
        run(Cli::parse_from([
            "pa",
            "inject",
            "--project",
            proj_ov.to_str().unwrap(),
            "--source",
            src.to_str().unwrap(),
            "--source-id",
            "cli-143",
            "--target",
            "claude-code",
            "--overlay",
            "--skill",
            "mcp-a",
        ]))
        .unwrap(),
        ExitCode::SUCCESS
    );
    assert_eq!(
        run(Cli::parse_from([
            "pa",
            "inject",
            "--project",
            proj_ov.to_str().unwrap(),
            "--source",
            src.to_str().unwrap(),
            "--source-id",
            "cli-143",
            "--target",
            "claude-code",
            "--overlay",
            "--skill",
            "mcp-b",
        ]))
        .unwrap(),
        ExitCode::SUCCESS
    );
    let ov_mcp: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(proj_ov.join(".mcp.json")).unwrap()).unwrap();
    assert!(ov_mcp["mcpServers"].get("mcp-a").is_some());
    assert!(ov_mcp["mcpServers"].get("mcp-b").is_some());
    let ov_state: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&ov_state_path).unwrap()).unwrap();
    let ov_obj = ov_state.as_object().unwrap();
    assert!(ov_obj.contains_key(hash_skill_rel));
    assert!(ov_obj.contains_key(".mcp.json\0/mcpServers/mcp-a"));
    assert!(ov_obj.contains_key(".mcp.json\0/mcpServers/mcp-b"));

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn skill_loader_resolves_directory_declared_skill_paths() {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let root = std::env::temp_dir().join(format!("pa-cli-143-dir-{}-{nanos}", std::process::id()));
    fs::create_dir_all(root.join("skills/dir-skill")).unwrap();
    fs::write(
        root.join("plugin-source.json"),
        r#"{
  "name": "dir-declared",
  "version": "0.1.0",
  "description": "Dir skill fixture",
  "targets": { "antigravity": {} },
  "components": [
    { "id": "dir-skill", "kind": "skill", "path": "skills/dir-skill", "platforms": ["antigravity"] }
  ]
}"#,
    )
    .unwrap();
    fs::write(
        root.join("skills/dir-skill/SKILL.md"),
        "---\nname: dir-skill\ndescription: Declared via directory.\n---\nBody.\n",
    )
    .unwrap();

    let loaded = crate::skill_loader::load_indexed_skills(&root, "dir-declared", true).unwrap();
    assert_eq!(loaded.len(), 1);
    assert_eq!(loaded[0].id, "dir-skill");
    assert_eq!(loaded[0].rel_path, "skills/dir-skill/SKILL.md");

    let _ = fs::remove_dir_all(&root);
}

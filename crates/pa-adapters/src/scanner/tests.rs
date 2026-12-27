use super::*;
use std::time::{SystemTime, UNIX_EPOCH};

use pa_core::{
    LockEntry, NativeCollisionKind, OwnedKeyEntry, encode_overlay_config_key, save_lockfile,
};

fn make_temp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let dir =
        std::env::temp_dir().join(format!("pa-scanner-{label}-{}-{nanos}", std::process::id()));
    fs::create_dir_all(&dir).expect("mkdir temp");
    dir
}

fn write_file(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("mkdir parent");
    }
    fs::write(path, content).expect("write file");
}

#[test]
fn scans_primary_subfolder_external_and_all_platforms() {
    let root = make_temp_dir("full-matrix");
    let primary = root.join("primary");
    let sub = primary.join("services/api");
    let external = root.join("sibling-repo");
    fs::create_dir_all(&sub).expect("mkdir sub");
    fs::create_dir_all(&external).expect("mkdir external");

    // Root instruction and non-empty config files
    write_file(&primary.join("AGENTS.md"), "# Workspace rules\n");
    write_file(&primary.join("CLAUDE.md"), "# Claude rules\n");
    write_file(
        &primary.join(".mcp.json"),
        r#"{"mcpServers":{"s":{"command":"npx"}}}"#,
    );
    write_file(
        &primary.join(".claude/settings.json"),
        r#"{"hooks":{"PreToolUse":[{"matcher":"Bash"}]}}"#,
    );
    write_file(
        &primary.join(".claude/.mcp.json"),
        r#"{"mcpServers":{"c":{"command":"uvx"}}}"#,
    );
    write_file(
        &primary.join(".codex/config.toml"),
        "[mcp_servers.cx]\ncommand = \"npx\"\n",
    );
    write_file(
        &primary.join(".opencode/opencode.json"),
        r#"{"mcp":{"servers":{"oc":{"type":"local","command":["npx"],"disabled":false}}}}"#,
    );

    // Antigravity managed team + native skill with scripts + local overlay rule + nested rule + cursor mdc
    write_file(
        &primary.join(".agents/skills/team-skill/SKILL.md"),
        "---\nname: team-skill\ndescription: Managed team skill\n---\nBody text\n",
    );
    write_file(
        &primary.join(".agents/skills/scripted/SKILL.md"),
        "---\nname: scripted\ndescription: Native skill with scripts\n---\nBody\n",
    );
    write_file(
        &primary.join(".agents/skills/scripted/scripts/run.sh"),
        "#!/bin/sh\n",
    );
    write_file(
        &primary.join(".agents/rules/local-rule.md"),
        "---\npaths:\n  - \"src/**\"\n---\nKeep functions small.\n",
    );
    write_file(
        &primary.join(".agents/rules/nested/sec.md"),
        "---\npaths: [\"crates/**\"]\n---\nNested security rule.\n",
    );
    write_file(
        &primary.join(".cursor/rules/ui.mdc"),
        "---\ndescription: UI rule\nglobs: apps/web/**, packages/ui/**\n---\nKeep UI clean.\n",
    );

    // Claude Code / Codex / OpenCode dirs
    write_file(&primary.join(".claude/commands/check.md"), "Run checks\n");
    write_file(
        &primary.join(".claude/hooks/guard.sh"),
        "#!/bin/sh\necho ok\n",
    );
    write_file(&primary.join(".codex/rules/style.md"), "Use rustfmt.\n");
    write_file(
        &primary.join(".opencode/agents/reviewer.md"),
        "Review PRs.\n",
    );
    write_file(
        &primary.join(".opencode/plugins/ext.js"),
        "export default {}\n",
    );

    // Monorepo subfolder overlapping AGENTS.md and defining its own unmanaged skill
    write_file(&sub.join("AGENTS.md"), "# API rules\n");
    write_file(
        &sub.join(".agents/skills/team-skill/SKILL.md"),
        "---\nname: team-skill\ndescription: Subfolder unmanaged copy\n---\nBody\n",
    );
    // External sibling repo
    write_file(
        &external.join(".agents/skills/ext-skill/SKILL.md"),
        "---\nname: ext-skill\ndescription: External skill\n---\nBody\n",
    );

    // Lockfile tracks team-skill AND owns a key in .mcp.json in primary only
    let mut lock = ProjectLockfile {
        schema_version: 1,
        entries: BTreeMap::new(),
    };
    let mut emitted = BTreeMap::new();
    emitted.insert(".agents/skills/team-skill/SKILL.md".into(), "hash".into());
    let mut owned_keys = BTreeMap::new();
    owned_keys.insert(
        ".mcp.json".into(),
        vec![OwnedKeyEntry {
            key_path: "/mcpServers/s".into(),
            value_hash: "kh".into(),
        }],
    );
    lock.entries.insert(
        "team-skill".into(),
        LockEntry {
            component_id: "team-skill".into(),
            source_id: "local".into(),
            source_url: "plugins".into(),
            commit_sha: None,
            content_hash: "hash".into(),
            risk_tier: RiskTier::Tier0Declarative,
            emitted_files: emitted,
            owned_config_keys: owned_keys,
            origin: None,
        },
    );
    save_lockfile(&primary, &lock).expect("save lockfile");

    // Overlay tracks local-rule.md and a key in .opencode/opencode.json via unnormalized path
    let mut overlay_map = BTreeMap::new();
    let mut prim_overlay = BTreeMap::new();
    prim_overlay.insert(".agents/rules/local-rule.md".into(), "ovhash".into());
    prim_overlay.insert(
        encode_overlay_config_key(".opencode/opencode.json", "/mcp/servers/oc"),
        "ochash".into(),
    );
    overlay_map.insert(
        primary.join(".").to_string_lossy().into_owned(),
        prim_overlay,
    );

    let desired = vec![(
        primary.clone(),
        "scripted".to_string(),
        ".agents/skills/scripted/SKILL.md".to_string(),
    )];

    let inv = scan_project_inventory(
        &primary,
        &[sub.clone(), external.clone()],
        &overlay_map,
        &desired,
    )
    .expect("scan succeeds");

    let find = |root_dir: &Path, rel: &str| {
        inv.components
            .iter()
            .find(|c| c.folder_root == root_dir && c.relative_path == rel)
            .unwrap_or_else(|| panic!("missing {rel} in {}", root_dir.display()))
    };

    assert_eq!(
        find(&primary, ".agents/skills/team-skill/SKILL.md").ownership,
        ComponentOwnership::ManagedTeam
    );
    // Shared `.agents/*` directories must stay platform-neutral instead of favoring Antigravity.
    assert_eq!(
        find(&primary, ".agents/skills/team-skill/SKILL.md").platform,
        None
    );
    assert_eq!(find(&primary, ".agents/rules/local-rule.md").platform, None);
    assert_eq!(
        find(&primary, ".codex/rules/style.md").platform,
        Some(PlatformTarget::Codex)
    );
    assert_eq!(
        find(&primary, ".mcp.json").ownership,
        ComponentOwnership::ManagedTeam
    );
    assert_eq!(
        find(&primary, ".opencode/opencode.json").ownership,
        ComponentOwnership::ManagedLocalOverlay
    );
    // Subfolder MUST NOT inherit primary lockfile ownership.
    assert_eq!(
        find(&sub, ".agents/skills/team-skill/SKILL.md").ownership,
        ComponentOwnership::NativeUnmanaged
    );
    assert_eq!(
        find(&primary, ".agents/rules/local-rule.md").ownership,
        ComponentOwnership::ManagedLocalOverlay
    );
    assert_eq!(
        find(&primary, ".agents/rules/nested/sec.md").id,
        "nested-sec"
    );
    assert_eq!(
        find(&primary, ".cursor/rules/ui.mdc").paths,
        vec!["apps/web/**".to_string(), "packages/ui/**".to_string()]
    );
    assert_eq!(
        find(&external, ".agents/skills/ext-skill/SKILL.md").folder_role,
        FolderRole::ExternalTarget {
            root: external.clone()
        }
    );
    assert!(
        inv.collisions
            .iter()
            .any(|w| w.kind == NativeCollisionKind::CatalogOverridesNative)
    );
    assert!(
        inv.collisions
            .iter()
            .any(|w| w.kind == NativeCollisionKind::MonorepoFolderOverlap)
    );

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn skips_config_files_without_mcp_or_hook_keys() {
    let root = make_temp_dir("empty-configs");
    write_file(&root.join(".codex/config.toml"), "model = \"gpt-5\"\n");
    write_file(&root.join(".claude/settings.json"), r#"{"theme":"dark"}"#);
    write_file(&root.join(".mcp.json"), r#"{"mcpServers":{}}"#);
    write_file(&root.join("opencode.json"), r#"{"model":"claude"}"#);

    let inv = scan_project_inventory(&root, &[], &BTreeMap::new(), &[]).expect("scan");
    assert!(inv.components.is_empty());

    let _ = fs::remove_dir_all(&root);
}

#[cfg(unix)]
#[test]
fn skips_symlinked_files_and_dirs() {
    let root = make_temp_dir("symlinks");
    let primary = root.join("primary");
    let secret = root.join("secret.md");
    write_file(&secret, "do not read");
    fs::create_dir_all(primary.join(".agents/rules")).expect("mkdir rules");
    std::os::unix::fs::symlink(&secret, primary.join(".agents/rules/linked.md"))
        .expect("symlink rule");

    let inv = scan_project_inventory(&primary, &[], &BTreeMap::new(), &[]).expect("scan succeeds");
    assert!(inv.components.is_empty());

    let _ = fs::remove_dir_all(&root);
}

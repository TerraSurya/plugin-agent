use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use pa_adapters::{
    AdapterError, DiscoveredComponent, PluginFormat, SupportLevel, adapter_for,
    collect_component_config_patch, collect_component_emitted_files, sniff_plugin_dir,
};
use pa_core::{ComponentKind, ConfigFormat, InjectionMode, PlatformTarget, RiskTier};

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(prefix: &str) -> Self {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "pa-adapters-accept-{prefix}-{}-{id}",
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

fn dummy_component(id: &str, kind: ComponentKind, rel_path: &str) -> DiscoveredComponent {
    DiscoveredComponent {
        id: id.to_string(),
        source_id: "test-src".to_string(),
        kind,
        risk_tier: match kind {
            ComponentKind::McpServer => RiskTier::Tier2Runtime,
            ComponentKind::Hook | ComponentKind::Command => RiskTier::Tier1Executable,
            _ => RiskTier::Tier0Declarative,
        },
        description: "acceptance fixture".to_string(),
        relative_path: PathBuf::from(rel_path),
        content_hash: "0000".to_string(),
        estimated_tokens: 10,
        references: Vec::new(),
        supported_platforms: Vec::new(),
        plugin_id: None,
        license: None,
        upstream: None,
    }
}

#[test]
fn cursor_adapter_and_five_platform_capability_matrix() {
    assert_eq!(
        PlatformTarget::ALL.len(),
        pa_adapters::ALL_PLATFORM_SPECS.len()
    );
    assert!("cursor".parse::<PlatformTarget>() == Ok(PlatformTarget::Cursor));

    let root = Path::new("/proj");
    let cursor = adapter_for(PlatformTarget::Cursor);
    assert_eq!(cursor.target(), PlatformTarget::Cursor);
    assert_eq!(
        cursor.target_path_for(root, ComponentKind::Skill, "my-skill"),
        Some(PathBuf::from("/proj/.cursor/skills/my-skill/SKILL.md"))
    );
    assert_eq!(
        cursor.target_path_for(root, ComponentKind::Rule, "sec-rule"),
        Some(PathBuf::from("/proj/.cursor/rules/sec-rule.mdc"))
    );
    assert_eq!(
        cursor.target_path_for(root, ComponentKind::McpServer, "srv"),
        None
    );
    assert_eq!(
        cursor.config_target_for(root, ComponentKind::McpServer),
        Some((PathBuf::from(".cursor/mcp.json"), ConfigFormat::Json))
    );

    // Table-driven capability checks across all 5 platforms x 6 component kinds.
    let expected: &[(PlatformTarget, ComponentKind, &str)] = &[
        // Antigravity
        (PlatformTarget::Antigravity, ComponentKind::Skill, "full"),
        (PlatformTarget::Antigravity, ComponentKind::Rule, "full"),
        (PlatformTarget::Antigravity, ComponentKind::Agent, "full"),
        (
            PlatformTarget::Antigravity,
            ComponentKind::Command,
            "incompatible",
        ),
        (
            PlatformTarget::Antigravity,
            ComponentKind::Hook,
            "incompatible",
        ),
        (
            PlatformTarget::Antigravity,
            ComponentKind::McpServer,
            "partial",
        ),
        // Claude Code
        (PlatformTarget::ClaudeCode, ComponentKind::Skill, "full"),
        (PlatformTarget::ClaudeCode, ComponentKind::Rule, "full"),
        (PlatformTarget::ClaudeCode, ComponentKind::Agent, "full"),
        (PlatformTarget::ClaudeCode, ComponentKind::Command, "full"),
        (PlatformTarget::ClaudeCode, ComponentKind::Hook, "partial"),
        (
            PlatformTarget::ClaudeCode,
            ComponentKind::McpServer,
            "partial",
        ),
        // Codex
        (PlatformTarget::Codex, ComponentKind::Skill, "full"),
        (PlatformTarget::Codex, ComponentKind::Rule, "full"),
        (PlatformTarget::Codex, ComponentKind::Agent, "incompatible"),
        (
            PlatformTarget::Codex,
            ComponentKind::Command,
            "incompatible",
        ),
        (PlatformTarget::Codex, ComponentKind::Hook, "incompatible"),
        (PlatformTarget::Codex, ComponentKind::McpServer, "partial"),
        // OpenCode
        (PlatformTarget::OpenCode, ComponentKind::Skill, "full"),
        (PlatformTarget::OpenCode, ComponentKind::Rule, "full"),
        (PlatformTarget::OpenCode, ComponentKind::Agent, "full"),
        (PlatformTarget::OpenCode, ComponentKind::Command, "full"),
        (
            PlatformTarget::OpenCode,
            ComponentKind::Hook,
            "incompatible",
        ),
        (
            PlatformTarget::OpenCode,
            ComponentKind::McpServer,
            "partial",
        ),
        // Cursor
        (PlatformTarget::Cursor, ComponentKind::Skill, "full"),
        (PlatformTarget::Cursor, ComponentKind::Rule, "full"),
        (PlatformTarget::Cursor, ComponentKind::Agent, "incompatible"),
        (
            PlatformTarget::Cursor,
            ComponentKind::Command,
            "incompatible",
        ),
        (PlatformTarget::Cursor, ComponentKind::Hook, "incompatible"),
        (PlatformTarget::Cursor, ComponentKind::McpServer, "partial"),
    ];

    for &(platform, kind, expect_lvl) in expected {
        let adapter = adapter_for(platform);
        let lvl = adapter.capability_level(kind);
        match expect_lvl {
            "full" => {
                assert_eq!(lvl, SupportLevel::Full, "{platform:?} {kind:?}");
                assert!(adapter.unsupported_reason(kind).is_none());
                assert!(adapter.config_target_for(root, kind).is_none());
            }
            "partial" => {
                assert!(
                    matches!(lvl, SupportLevel::Partial { .. }),
                    "expected Partial for {platform:?} {kind:?}, got {lvl:?}"
                );
                assert!(adapter.unsupported_reason(kind).is_none());
                assert!(adapter.config_target_for(root, kind).is_some());
                assert!(adapter.target_path_for(root, kind, "sample").is_none());
            }
            "incompatible" => {
                assert!(
                    matches!(lvl, SupportLevel::Incompatible { .. }),
                    "expected Incompatible for {platform:?} {kind:?}, got {lvl:?}"
                );
                assert!(adapter.unsupported_reason(kind).is_some());
                assert!(adapter.config_target_for(root, kind).is_none());
                assert!(adapter.target_path_for(root, kind, "sample").is_none());
            }
            other => unreachable!("unexpected expectation {other}"),
        }
    }

    // OpenCode prefers `.opencode/opencode.json` when it already exists on disk, else `opencode.json`.
    let dir = TempDir::new("opencode-path");
    let opencode = adapter_for(PlatformTarget::OpenCode);
    assert_eq!(
        opencode.config_target_for(dir.path(), ComponentKind::McpServer),
        Some((PathBuf::from("opencode.json"), ConfigFormat::Json))
    );
    fs::create_dir_all(dir.path().join(".opencode")).unwrap();
    fs::write(dir.path().join(".opencode/opencode.json"), "{}").unwrap();
    assert_eq!(
        opencode.config_target_for(dir.path(), ComponentKind::McpServer),
        Some((PathBuf::from(".opencode/opencode.json"), ConfigFormat::Json))
    );
}

#[test]
fn whole_file_emission_rejects_config_merged_kinds_and_patch_collector_emits_patches() {
    let dir = TempDir::new("patch-guard");
    let root = dir.path();

    let mcp_src = root.join("mcp.json");
    fs::write(
        &mcp_src,
        r#"{"mcpServers":{"demo":{"command":"npx","args":["demo-mcp"]}}}"#,
    )
    .unwrap();

    let hook_src = root.join("hooks.json");
    fs::write(
        &hook_src,
        r#"{"hooks":{"PreToolUse":[{"matcher":"Bash","hooks":[]}]}}"#,
    )
    .unwrap();

    let rule_src = root.join("rule.md");
    fs::write(&rule_src, "# Keep code clean\n").unwrap();

    let mcp_comp = dummy_component("demo", ComponentKind::McpServer, "mcp.json");
    let hook_comp = dummy_component("bash-guard", ComponentKind::Hook, "hooks.json");
    let rule_comp = dummy_component("clean", ComponentKind::Rule, "rule.md");

    let mcp_cases: &[(PlatformTarget, &str, ConfigFormat, &str)] = &[
        (
            PlatformTarget::Antigravity,
            ".agents/mcp_config.json",
            ConfigFormat::Json,
            "/mcpServers/demo",
        ),
        (
            PlatformTarget::ClaudeCode,
            ".mcp.json",
            ConfigFormat::Json,
            "/mcpServers/demo",
        ),
        (
            PlatformTarget::Codex,
            ".codex/config.toml",
            ConfigFormat::Toml,
            "mcp_servers.demo",
        ),
        (
            PlatformTarget::OpenCode,
            "opencode.json",
            ConfigFormat::Json,
            "/mcp/servers/demo",
        ),
        (
            PlatformTarget::Cursor,
            ".cursor/mcp.json",
            ConfigFormat::Json,
            "/mcpServers/demo",
        ),
    ];

    for &(platform, expected_rel, expected_fmt, expected_key) in mcp_cases {
        let adapter = adapter_for(platform);

        // Whole-file emission must refuse config-merged MCPServer.
        let whole_err = collect_component_emitted_files(
            adapter.as_ref(),
            ComponentKind::McpServer,
            "demo",
            &mcp_src,
            false,
        )
        .expect_err("collect_component_emitted_files must reject McpServer");
        assert!(matches!(whole_err, AdapterError::Unavailable { .. }));

        // Config patch collector emits DesiredConfigPatch.
        let patch = collect_component_config_patch(
            adapter.as_ref(),
            root,
            &mcp_comp,
            &mcp_src,
            InjectionMode::TeamCommitted,
        )
        .expect("config patch succeeds")
        .expect("McpServer produces Some(DesiredConfigPatch)");
        assert_eq!(patch.target_rel_path, expected_rel);
        assert_eq!(patch.format, expected_fmt);
        assert_eq!(patch.patches.len(), 1);
        assert_eq!(patch.patches[0].key_path, expected_key);
    }

    // Claude Code Hook: whole-file rejected, config patch emits /hooks/PreToolUse into .claude/settings.json.
    let claude = adapter_for(PlatformTarget::ClaudeCode);
    let hook_whole_err = collect_component_emitted_files(
        claude.as_ref(),
        ComponentKind::Hook,
        "bash-guard",
        &hook_src,
        false,
    )
    .expect_err("collect_component_emitted_files must reject Hook");
    assert!(matches!(hook_whole_err, AdapterError::Unavailable { .. }));

    let hook_patch = collect_component_config_patch(
        claude.as_ref(),
        root,
        &hook_comp,
        &hook_src,
        InjectionMode::LocalOverlay,
    )
    .expect("hook patch succeeds")
    .expect("Hook produces Some(DesiredConfigPatch)");
    assert_eq!(hook_patch.target_rel_path, ".claude/settings.json");
    assert_eq!(hook_patch.format, ConfigFormat::Json);
    assert_eq!(hook_patch.patches[0].key_path, "/hooks/PreToolUse");

    // Whole-file Rule returns Ok(None) from config patch collector and succeeds via emitted files.
    let cursor = adapter_for(PlatformTarget::Cursor);
    assert_eq!(
        collect_component_config_patch(
            cursor.as_ref(),
            root,
            &rule_comp,
            &rule_src,
            InjectionMode::TeamCommitted,
        )
        .unwrap(),
        None
    );
    let rule_files = collect_component_emitted_files(
        cursor.as_ref(),
        ComponentKind::Rule,
        "clean",
        &rule_src,
        false,
    )
    .unwrap();
    assert_eq!(rule_files[0].0, ".cursor/rules/clean.mdc");
}

#[test]
fn sniff_plugin_dir_classifies_all_formats_read_only_and_symlink_safe() {
    let dir = TempDir::new("sniffer");
    let base = dir.path();

    // 1. plugin-source.json
    let p_src = base.join("pkg-source");
    fs::create_dir_all(&p_src).unwrap();
    fs::write(
        p_src.join("plugin-source.json"),
        r#"{"name":"my-pa-pkg","components":[{"kind":"mcp-server"}]}"#,
    )
    .unwrap();
    let res = sniff_plugin_dir(&p_src).unwrap();
    assert_eq!(res.format, PluginFormat::PluginSourceJson);
    assert_eq!(res.name.as_deref(), Some("my-pa-pkg"));
    assert!(res.has_mcp);
    assert!(!res.has_hooks);

    // 2. .claude-plugin/plugin.json
    let p_claude = base.join("pkg-claude");
    fs::create_dir_all(p_claude.join(".claude-plugin")).unwrap();
    fs::write(
        p_claude.join(".claude-plugin/plugin.json"),
        r#"{"name":"claude-ext","mcpServers":{"srv":{"command":"npx"}},"hooks":{"PreToolUse":[{"matcher":"Bash"}]}}"#,
    )
    .unwrap();
    let res = sniff_plugin_dir(&p_claude).unwrap();
    assert_eq!(res.format, PluginFormat::ClaudePlugin);
    assert_eq!(res.name.as_deref(), Some("claude-ext"));
    assert!(res.has_mcp);
    assert!(res.has_hooks);

    // 3. .antigravity-plugin/plugin.json
    let p_agy = base.join("pkg-agy");
    fs::create_dir_all(p_agy.join(".antigravity-plugin")).unwrap();
    fs::write(
        p_agy.join(".antigravity-plugin/plugin.json"),
        r#"{"name":"agy-ext"}"#,
    )
    .unwrap();
    let res = sniff_plugin_dir(&p_agy).unwrap();
    assert_eq!(res.format, PluginFormat::AntigravityPlugin);
    assert_eq!(res.name.as_deref(), Some("agy-ext"));

    // 4. .agents/plugins/marketplace.json
    let p_codex = base.join("pkg-codex");
    fs::create_dir_all(p_codex.join(".agents/plugins")).unwrap();
    fs::write(
        p_codex.join(".agents/plugins/marketplace.json"),
        r#"{"name":"codex-mkt"}"#,
    )
    .unwrap();
    let res = sniff_plugin_dir(&p_codex).unwrap();
    assert_eq!(res.format, PluginFormat::CodexMarketplace);
    assert_eq!(res.name.as_deref(), Some("codex-mkt"));

    // 5. opencode.json
    let p_open = base.join("pkg-opencode");
    fs::create_dir_all(&p_open).unwrap();
    fs::write(
        p_open.join("opencode.json"),
        r#"{"name":"open-ext","mcp":{"srv":{"type":"local"}}}"#,
    )
    .unwrap();
    let res = sniff_plugin_dir(&p_open).unwrap();
    assert_eq!(res.format, PluginFormat::OpenCodePlugin);
    assert_eq!(res.name.as_deref(), Some("open-ext"));
    assert!(res.has_mcp);

    // 6. .cursor/
    let p_cursor = base.join("pkg-cursor");
    fs::create_dir_all(p_cursor.join(".cursor/rules")).unwrap();
    fs::write(p_cursor.join(".cursor/rules/style.mdc"), "# style\n").unwrap();
    fs::write(
        p_cursor.join(".cursor/mcp.json"),
        r#"{"mcpServers":{"srv":{"command":"npx"}}}"#,
    )
    .unwrap();
    let res = sniff_plugin_dir(&p_cursor).unwrap();
    assert_eq!(res.format, PluginFormat::CursorPlugin);
    assert!(res.has_mcp);

    // 7. Raw SKILL.md dir
    let p_raw = base.join("pkg-raw");
    fs::create_dir_all(&p_raw).unwrap();
    fs::write(
        p_raw.join("SKILL.md"),
        "---\nname: raw-skill\ndescription: A standalone skill\n---\nBody\n",
    )
    .unwrap();
    let res = sniff_plugin_dir(&p_raw).unwrap();
    assert_eq!(res.format, PluginFormat::RawSkillsDir);
    assert_eq!(res.name.as_deref(), Some("raw-skill"));

    // 8. Unknown empty dir (read-only)
    let p_empty = base.join("pkg-empty");
    fs::create_dir_all(&p_empty).unwrap();
    let res = sniff_plugin_dir(&p_empty).unwrap();
    assert_eq!(res.format, PluginFormat::Unknown);
    assert_eq!(
        fs::read_dir(&p_empty).unwrap().count(),
        0,
        "sniffing must remain strictly read-only"
    );

    // 9. Symlink safety (Unix): symlinked root rejected; symlinked manifest file ignored
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;

        let sym_root = base.join("sym-root");
        symlink(&p_raw, &sym_root).unwrap();
        let err = sniff_plugin_dir(&sym_root).expect_err("symlinked root must be rejected");
        assert!(matches!(err, AdapterError::Unavailable { .. }));

        let sym_inner = base.join("sym-inner");
        fs::create_dir_all(&sym_inner).unwrap();
        symlink(
            p_src.join("plugin-source.json"),
            sym_inner.join("plugin-source.json"),
        )
        .unwrap();
        let inner_res = sniff_plugin_dir(&sym_inner).unwrap();
        assert_eq!(
            inner_res.format,
            PluginFormat::Unknown,
            "symlinked manifest inside dir must not be followed"
        );
    }
}

#[test]
fn boundary_malformed_mcp_files_and_sniffer_scanner_edge_cases() {
    use pa_adapters::scan_project_inventory;
    use std::collections::BTreeMap;

    let dir = TempDir::new("adapters-boundary");
    let root = dir.path();

    // 1. Malformed JSON and TOML MCP component files return Unavailable cleanly.
    let bad_json = root.join("bad.json");
    fs::write(&bad_json, "{not valid json").unwrap();
    let bad_json_comp = dummy_component("bad-json", ComponentKind::McpServer, "bad.json");
    assert!(matches!(
        collect_component_config_patch(
            adapter_for(PlatformTarget::ClaudeCode).as_ref(),
            root,
            &bad_json_comp,
            &bad_json,
            InjectionMode::TeamCommitted,
        ),
        Err(AdapterError::Unavailable { .. })
    ));

    let bad_toml = root.join("bad.toml");
    fs::write(&bad_toml, "[mcp_servers.demo]\ncommand = [unclosed").unwrap();
    let bad_toml_comp = dummy_component("bad-toml", ComponentKind::McpServer, "bad.toml");
    assert!(matches!(
        collect_component_config_patch(
            adapter_for(PlatformTarget::Codex).as_ref(),
            root,
            &bad_toml_comp,
            &bad_toml,
            InjectionMode::TeamCommitted,
        ),
        Err(AdapterError::Unavailable { .. })
    ));

    // 2. Non-existent dir in sniffer returns Io error; scanner returns empty inventory cleanly.
    let missing = root.join("does-not-exist");
    assert!(matches!(
        sniff_plugin_dir(&missing),
        Err(AdapterError::Io { .. })
    ));
    let inv_missing = scan_project_inventory(&missing, &[], &BTreeMap::new(), &[]).unwrap();
    assert!(inv_missing.components.is_empty());

    // 3. Symlinked leaf files & direct skill subdirs in sniffer & scanner are ignored safely.
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;

        let outside = root.join("outside-plugin");
        fs::create_dir_all(outside.join("rules")).unwrap();
        fs::write(outside.join("rules/secret.mdc"), "# Secret\n").unwrap();
        fs::write(
            outside.join("SKILL.md"),
            "---\nname: ext\ndescription: d\n---\n",
        )
        .unwrap();

        let proj = root.join("proj-direct");
        fs::create_dir_all(proj.join(".agents/skills")).unwrap();
        symlink(&outside, proj.join(".agents/skills/linked-skill")).unwrap();

        let sniffed = sniff_plugin_dir(&proj).unwrap();
        assert_eq!(sniffed.format, PluginFormat::Unknown);

        let inv = scan_project_inventory(&proj, &[], &BTreeMap::new(), &[]).unwrap();
        assert!(inv.components.is_empty());
    }
}

#[cfg(unix)]
#[test]
fn regression_sniffer_and_scanner_do_not_follow_symlinked_intermediate_platform_dir() {
    use pa_adapters::scan_project_inventory;
    use std::collections::BTreeMap;
    use std::os::unix::fs::symlink;

    let dir = TempDir::new("symlink-intermediate");
    let root = dir.path();

    let outside = root.join("outside-plugin");
    fs::create_dir_all(outside.join("rules")).unwrap();
    fs::write(outside.join("rules/secret.mdc"), "# Secret\n").unwrap();

    let proj = root.join("proj");
    fs::create_dir_all(&proj).unwrap();
    // Intermediate directory `.cursor` is a symlink escaping `proj`
    symlink(&outside, proj.join(".cursor")).unwrap();

    let sniffed = sniff_plugin_dir(&proj).unwrap();
    assert_eq!(
        sniffed.format,
        PluginFormat::Unknown,
        "sniffer must not follow symlinked intermediate directory `.cursor` to `.cursor/rules`"
    );

    let inv = scan_project_inventory(&proj, &[], &BTreeMap::new(), &[]).unwrap();
    assert!(
        inv.components.is_empty(),
        "scanner must not follow symlinked intermediate directory `.cursor` to `.cursor/rules/secret.mdc`, found: {:?}",
        inv.components
    );
}

#[test]
fn regression_collect_component_config_patch_preserves_nested_codex_toml_env_table() {
    let dir = TempDir::new("codex-nested-toml");
    let root = dir.path();

    let mcp_toml = root.join("github.toml");
    fs::write(
        &mcp_toml,
        r#"[mcp_servers.github]
command = "npx"
args = ["-y", "@modelcontextprotocol/server-github"]

[mcp_servers.github.env]
GITHUB_TOKEN = "placeholder"
"#,
    )
    .unwrap();

    let comp = dummy_component("github", ComponentKind::McpServer, "github.toml");
    let patch = collect_component_config_patch(
        adapter_for(PlatformTarget::Codex).as_ref(),
        root,
        &comp,
        &mcp_toml,
        InjectionMode::TeamCommitted,
    )
    .expect("codex nested env table should parse")
    .expect("should emit patch");

    assert_eq!(
        patch.patches.len(),
        1,
        "nested [mcp_servers.github.env] must stay under mcp_servers.github, got: {:?}",
        patch.patches
    );
    assert_eq!(patch.patches[0].key_path, "mcp_servers.github");

    let merged = pa_core::merge_config_file(
        root,
        ".codex/config.toml",
        ConfigFormat::Toml,
        &[],
        &[&patch],
        false,
    )
    .expect("merge nested codex table");
    assert!(merged.wrote_file);
    let raw_toml = fs::read_to_string(root.join(".codex/config.toml")).unwrap();
    assert!(
        raw_toml.contains("[mcp_servers.github.env]"),
        "expected nested [mcp_servers.github.env], got:\n{raw_toml}"
    );
}

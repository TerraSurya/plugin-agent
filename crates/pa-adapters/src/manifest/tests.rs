use super::*;
use crate::git::index_upstream_tree;
use crate::local::LocalPluginsSource;
use crate::source::SourceProvider;

fn unique_temp_dir(prefix: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("{prefix}_{}_{nanos}", std::process::id()));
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
fn parses_extended_manifest_in_local_and_git_sources() {
    let root = unique_temp_dir("pa_manifest_test");
    let plugin_dir = root.join("demo-plugin");
    write_file(
        &plugin_dir.join("plugin-source.json"),
        r#"{
  "name": "demo-plugin",
  "version": "0.2.0",
  "description": "Demo plugin with full handoff contract",
  "license": "MIT OR Apache-2.0",
  "supported_platforms": ["antigravity", "claude-code", "codex-local"],
  "upstream": {
    "provider": "git",
    "url": "https://example.invalid/demo.git",
    "ref": "main",
    "mode": "pinned-ref",
    "riskTier": 1
  },
  "components": [
    {
      "id": "demo-skill",
      "kind": "skill",
      "path": "skills/demo-skill/SKILL.md",
      "platforms": ["antigravity", "claude-code"]
    },
    {
      "id": "demo-hook",
      "kind": "hook",
      "path": "hooks/check.sh",
      "platforms": ["claude-code"],
      "riskTier": "tier1-executable"
    },
    {
      "id": "demo-mcp",
      "kind": "mcp-server",
      "path": "mcp/server.json",
      "platforms": ["antigravity", "codex"]
    }
  ],
  "targets": {
    "antigravity": {},
    "claude-code": {},
    "codex-local": {}
  }
}"#,
    );
    write_file(
        &plugin_dir.join("skills/demo-skill/SKILL.md"),
        "---\nname: demo-skill\ndescription: Demo skill description\n---\n\nBody.\n",
    );
    write_file(&plugin_dir.join("hooks/check.sh"), "#!/bin/sh\nexit 0\n");
    write_file(&plugin_dir.join("mcp/server.json"), r#"{"command":"demo"}"#);

    // LocalPluginsSource picks up declared components + metadata
    let local = LocalPluginsSource::new("local", &root);
    let local_items = local.discover().expect("local discover");
    assert_eq!(local_items.len(), 3);
    let skill = local_items.iter().find(|c| c.id == "demo-skill").unwrap();
    assert_eq!(skill.plugin_id.as_deref(), Some("demo-plugin"));
    assert_eq!(skill.license.as_deref(), Some("MIT OR Apache-2.0"));
    assert_eq!(
        skill.supported_platforms,
        vec![PlatformTarget::Antigravity, PlatformTarget::ClaudeCode]
    );
    assert_eq!(
        skill.upstream.as_ref().map(|u| u.provider),
        Some(ProviderKind::Git)
    );
    let hook = local_items.iter().find(|c| c.id == "demo-hook").unwrap();
    assert_eq!(hook.kind, ComponentKind::Hook);
    assert_eq!(hook.risk_tier, RiskTier::Tier1Executable);
    assert_eq!(hook.supported_platforms, vec![PlatformTarget::ClaudeCode]);
    let mcp = local_items.iter().find(|c| c.id == "demo-mcp").unwrap();
    assert_eq!(mcp.kind, ComponentKind::McpServer);
    assert_eq!(mcp.risk_tier, RiskTier::Tier1Executable);

    // Git/upstream indexer also honors plugin-source.json
    let index = index_upstream_tree(
        "demo-git",
        "https://example.invalid/demo.git",
        "main",
        Some("abc1234".into()),
        &root,
    )
    .expect("index upstream");
    assert_eq!(index.components.len(), 3);
    assert!(index.components.iter().all(|c| {
        c.plugin_id.as_deref() == Some("demo-plugin")
            && c.license.as_deref() == Some("MIT OR Apache-2.0")
    }));

    // Legacy index JSON without new fields still deserializes cleanly
    let legacy_json = r#"{
  "id": "old-skill",
  "source_id": "ecc",
  "kind": "skill",
  "risk_tier": "tier0-declarative",
  "description": "Legacy entry",
  "relative_path": "skills/old-skill/SKILL.md",
  "content_hash": "deadbeef",
  "estimated_tokens": 42
}"#;
    let legacy: DiscoveredComponent =
        serde_json::from_str(legacy_json).expect("legacy deserialize");
    assert!(legacy.supported_platforms.is_empty());
    assert!(legacy.plugin_id.is_none());
    assert!(legacy.license.is_none());
    assert!(legacy.upstream.is_none());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn attaches_plugin_level_meta_when_components_array_absent() {
    let root = unique_temp_dir("pa_manifest_fallback_test");
    let plugin_dir = root.join("simple-plugin");
    write_file(
        &plugin_dir.join("plugin-source.json"),
        r#"{
  "name": "simple-plugin",
  "version": "1.0.0",
  "description": "Legacy manifest",
  "targets": {
    "antigravity": {},
    "codex-local": {},
    "chatgpt-web": {}
  }
}"#,
    );
    write_file(
        &plugin_dir.join("skills/simple-skill/SKILL.md"),
        "---\nname: simple-skill\ndescription: Simple\n---\n\nBody.\n",
    );

    let local = LocalPluginsSource::new("local", &root);
    let items = local.discover().expect("discover");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].plugin_id.as_deref(), Some("simple-plugin"));
    assert_eq!(
        items[0].supported_platforms,
        vec![PlatformTarget::Antigravity, PlatformTarget::Codex]
    );

    let idx = index_upstream_tree("git", "local", "main", None, &root).expect("index");
    assert_eq!(idx.components.len(), 1);
    assert_eq!(
        idx.components[0].plugin_id.as_deref(),
        Some("simple-plugin")
    );
    assert_eq!(
        idx.components[0].supported_platforms,
        vec![PlatformTarget::Antigravity, PlatformTarget::Codex]
    );

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn parses_multi_upstream_homebrew_runner_and_rejects_invalid_refs() {
    let root = unique_temp_dir("pa_multi_upstream_test");
    let plugin_dir = root.join("combo-plugin");
    write_file(
        &plugin_dir.join("plugin-source.json"),
        r#"{
  "name": "combo-plugin",
  "version": "0.1.0",
  "description": "Multi-upstream Augment & Wrap plugin",
  "supported_platforms": ["antigravity", "cursor"],
  "upstreams": [
    {
      "id": "brew-cli",
      "provider": "homebrew",
      "url": "homebrew/core/jq",
      "ref": "1.7.1",
      "mode": "package",
      "runner": "brew",
      "riskTier": 2
    },
    {
      "id": "npm-mcp",
      "provider": "npm",
      "url": "@example/server",
      "runner": "npx",
      "riskTier": 2
    }
  ],
  "components": [
    {
      "id": "jq-mcp",
      "kind": "mcp-server",
      "path": "mcp/jq.json",
      "platforms": ["antigravity", "cursor"],
      "upstream": "brew-cli"
    },
    {
      "id": "inline-skill",
      "kind": "skill",
      "path": "skills/inline-skill/SKILL.md",
      "platforms": ["antigravity", "cursor"],
      "upstream": {
        "provider": "pypi",
        "url": "example-tool",
        "runner": "uvx",
        "riskTier": 1
      }
    }
  ],
  "targets": {
    "antigravity": {},
    "cursor": {}
  }
}"#,
    );
    write_file(&plugin_dir.join("mcp/jq.json"), r#"{"command":"jq"}"#);
    write_file(
        &plugin_dir.join("skills/inline-skill/SKILL.md"),
        "---\nname: inline-skill\ndescription: Inline upstream skill\n---\n\nBody.\n",
    );

    let meta = ParsedPluginMeta::load(&plugin_dir.join("plugin-source.json")).expect("parse");
    assert_eq!(meta.upstreams.len(), 2);
    assert_eq!(meta.upstreams[0].provider, ProviderKind::Homebrew);
    assert_eq!(meta.upstreams[0].runner.as_deref(), Some("brew"));

    let comps = meta
        .build_declared_components("local", &root, &plugin_dir)
        .expect("components");
    let mcp = comps.iter().find(|c| c.id == "jq-mcp").unwrap();
    assert_eq!(
        mcp.upstream.as_ref().and_then(|u| u.id.as_deref()),
        Some("brew-cli")
    );
    assert_eq!(
        mcp.upstream.as_ref().map(|u| u.provider),
        Some(ProviderKind::Homebrew)
    );
    assert_eq!(
        mcp.upstream.as_ref().and_then(|u| u.runner.as_deref()),
        Some("brew")
    );
    assert_eq!(mcp.risk_tier, RiskTier::Tier2Runtime);
    assert_eq!(
        mcp.supported_platforms,
        vec![PlatformTarget::Antigravity, PlatformTarget::Cursor]
    );

    let skill = comps.iter().find(|c| c.id == "inline-skill").unwrap();
    assert_eq!(
        skill.upstream.as_ref().map(|u| u.provider),
        Some(ProviderKind::Pypi)
    );
    assert_eq!(
        skill.upstream.as_ref().and_then(|u| u.runner.as_deref()),
        Some("uvx")
    );

    // Duplicate upstream ID rejected
    let dup_json = r#"{
  "name": "dup",
  "upstreams": [
    {"id": "a", "provider": "npm", "url": "pkg-a", "riskTier": 2},
    {"id": "a", "provider": "homebrew", "url": "pkg-b", "riskTier": 2}
  ]
}"#;
    assert!(ParsedPluginMeta::parse_json(dup_json, "dup").is_err());

    // Dangling upstream reference rejected
    let dangling_json = r#"{
  "name": "dangling",
  "upstreams": [{"id": "a", "provider": "npm", "url": "pkg-a", "riskTier": 2}],
  "components": [{"id": "c", "kind": "mcp-server", "path": "mcp.json", "upstream": "missing"}]
}"#;
    assert!(ParsedPluginMeta::parse_json(dangling_json, "dangling").is_err());

    // Invalid runner rejected
    let bad_runner_json = r#"{
  "name": "bad-runner",
  "upstream": {"provider": "npm", "url": "pkg-a", "runner": "curl", "riskTier": 2}
}"#;
    assert!(ParsedPluginMeta::parse_json(bad_runner_json, "bad-runner").is_err());

    // Invalid component kind / unsafe path / missing path rejected (not silently skipped)
    let bad_kind = r#"{
  "name": "bad-kind",
  "components": [{"id": "c", "kind": "unknown-kind", "path": "x.md"}]
}"#;
    assert!(ParsedPluginMeta::parse_json(bad_kind, "bad-kind").is_err());

    let bad_comp_tier = r#"{
  "name": "bad-comp-tier",
  "components": [{"id": "c", "kind": "rule", "path": "x.md", "riskTier": 99}]
}"#;
    assert!(ParsedPluginMeta::parse_json(bad_comp_tier, "bad-comp-tier").is_err());

    let bad_path = r#"{
  "name": "bad-path",
  "components": [{"id": "c", "kind": "rule", "path": "../escape.md"}]
}"#;
    assert!(ParsedPluginMeta::parse_json(bad_path, "bad-path").is_err());

    let missing_comp = ParsedPluginMeta::parse_json(
        r#"{"name":"miss","components":[{"id":"c","kind":"rule","path":"missing.md"}]}"#,
        "miss",
    )
    .unwrap();
    assert!(
        missing_comp
            .build_declared_components("local", &root, &plugin_dir)
            .is_err()
    );

    let _ = fs::remove_dir_all(&root);
}

//! Parser for the extended `plugin-source.json` handoff contract (Issue #80).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

use pa_core::{
    ComponentKind, PlatformTarget, ProviderKind, RiskTier, estimate_skill_tokens,
    estimate_text_tokens, parse_skill_markdown, sha256_hex,
};
use serde::Deserialize;

use crate::source::{AdapterError, AdapterResult, DiscoveredComponent, PluginUpstreamMeta};

/// Raw upstream metadata object inside `plugin-source.json`.
#[derive(Debug, Clone, Deserialize)]
pub struct PluginUpstreamDecl {
    pub provider: ProviderKind,
    pub url: String,
    #[serde(default, rename = "ref")]
    pub git_ref: Option<String>,
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(rename = "riskTier")]
    pub risk_tier: serde_json::Value,
}

/// Raw component entry inside `plugin-source.json` `components[]`.
#[derive(Debug, Clone, Deserialize)]
pub struct PluginComponentDecl {
    pub id: String,
    pub kind: String,
    pub path: String,
    #[serde(default)]
    pub platforms: Vec<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default, rename = "riskTier")]
    pub risk_tier: Option<serde_json::Value>,
    #[serde(default, rename = "dependsOn")]
    pub depends_on: Vec<String>,
}

/// Subset of `plugin-source.json` relevant to catalog discovery and compatibility checks.
#[derive(Debug, Clone, Deserialize)]
pub struct PluginSourceManifest {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub license: Option<String>,
    #[serde(default)]
    pub supported_platforms: Vec<String>,
    #[serde(default)]
    pub targets: BTreeMap<String, serde_json::Value>,
    #[serde(default)]
    pub upstream: Option<PluginUpstreamDecl>,
    #[serde(default)]
    pub components: Vec<PluginComponentDecl>,
}

/// Normalized plugin-level metadata extracted from `plugin-source.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedPluginMeta {
    pub plugin_id: String,
    pub description: String,
    pub license: Option<String>,
    pub supported_platforms: Vec<PlatformTarget>,
    pub upstream: Option<PluginUpstreamMeta>,
    pub declared_components: Vec<ParsedComponentSpec>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedComponentSpec {
    pub id: String,
    pub kind: ComponentKind,
    pub path: String,
    pub platforms: Vec<PlatformTarget>,
    pub description: Option<String>,
    pub risk_tier: Option<RiskTier>,
    pub depends_on: Vec<String>,
}

impl ParsedPluginMeta {
    /// Parses a `plugin-source.json` file safely (skipping symlinks).
    pub fn load(descriptor_path: &Path) -> AdapterResult<Self> {
        let meta = fs::symlink_metadata(descriptor_path).map_err(|source| AdapterError::Io {
            path: descriptor_path.to_path_buf(),
            source,
        })?;
        if meta.file_type().is_symlink() || !meta.is_file() {
            return Err(AdapterError::Unavailable {
                id: descriptor_path.display().to_string(),
                reason: "plugin-source.json must be a regular non-symlink file".into(),
            });
        }
        let raw = fs::read_to_string(descriptor_path).map_err(|source| AdapterError::Io {
            path: descriptor_path.to_path_buf(),
            source,
        })?;
        Self::parse_json(&raw, &descriptor_path.display().to_string())
    }

    /// Parses a `plugin-source.json` payload string.
    pub fn parse_json(raw: &str, source_label: &str) -> AdapterResult<Self> {
        let manifest: PluginSourceManifest =
            serde_json::from_str(raw).map_err(|e| AdapterError::Unavailable {
                id: source_label.to_string(),
                reason: format!("invalid plugin-source.json: {e}"),
            })?;

        let plugin_id = manifest.name.trim().to_string();
        if plugin_id.is_empty() {
            return Err(AdapterError::Unavailable {
                id: source_label.to_string(),
                reason: "plugin-source.json `name` must be non-empty".into(),
            });
        }

        let license = manifest
            .license
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        let supported_platforms = if !manifest.supported_platforms.is_empty() {
            parse_platforms(&manifest.supported_platforms)
        } else {
            let target_keys: Vec<String> = manifest.targets.keys().cloned().collect();
            parse_platforms(&target_keys)
        };

        let upstream = if let Some(u) = manifest.upstream {
            let risk_tier =
                parse_risk_tier(&u.risk_tier).ok_or_else(|| AdapterError::Unavailable {
                    id: plugin_id.clone(),
                    reason: "invalid upstream.riskTier in plugin-source.json".into(),
                })?;
            let url = u.url.trim().to_string();
            if url.is_empty() {
                return Err(AdapterError::Unavailable {
                    id: plugin_id.clone(),
                    reason: "upstream.url must be non-empty in plugin-source.json".into(),
                });
            }
            Some(PluginUpstreamMeta {
                provider: u.provider,
                url,
                git_ref: u
                    .git_ref
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty()),
                mode: u
                    .mode
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty()),
                risk_tier,
            })
        } else {
            None
        };

        let mut declared_components = Vec::with_capacity(manifest.components.len());
        for comp in manifest.components {
            let Some(kind) = parse_component_kind(&comp.kind) else {
                continue;
            };
            if !is_safe_relative_posix_path(&comp.path) {
                continue;
            }
            let platforms = if comp.platforms.is_empty() {
                supported_platforms.clone()
            } else {
                parse_platforms(&comp.platforms)
            };
            let risk_tier = comp.risk_tier.as_ref().and_then(parse_risk_tier);
            declared_components.push(ParsedComponentSpec {
                id: comp.id,
                kind,
                path: comp.path,
                platforms,
                description: comp
                    .description
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty()),
                risk_tier,
                depends_on: comp.depends_on,
            });
        }

        Ok(Self {
            plugin_id,
            description: manifest.description,
            license,
            supported_platforms,
            upstream,
            declared_components,
        })
    }

    /// Materializes `DiscoveredComponent` descriptors for all declared `components[]` entries
    /// inside `plugin_dir`, resolving relative paths against `source_root`.
    pub fn build_declared_components(
        &self,
        source_id: &str,
        source_root: &Path,
        plugin_dir: &Path,
    ) -> AdapterResult<Vec<DiscoveredComponent>> {
        let mut out = Vec::with_capacity(self.declared_components.len());
        for spec in &self.declared_components {
            let candidate = plugin_dir.join(&spec.path);
            let rel_path = candidate
                .strip_prefix(source_root)
                .unwrap_or(candidate.as_path())
                .to_path_buf();

            let (description, content_hash, estimated_tokens, inferred_risk, mut refs) =
                inspect_declared_path(&candidate, spec, &self.description)?;

            let risk_tier = spec
                .risk_tier
                .or_else(|| {
                    if spec.kind == ComponentKind::McpServer {
                        self.upstream.as_ref().map(|u| u.risk_tier)
                    } else {
                        None
                    }
                })
                .unwrap_or(inferred_risk);

            for dep in &spec.depends_on {
                if !refs.contains(dep) {
                    refs.push(dep.clone());
                }
            }

            out.push(DiscoveredComponent {
                id: spec.id.clone(),
                source_id: source_id.to_string(),
                kind: spec.kind,
                risk_tier,
                description,
                relative_path: rel_path,
                content_hash,
                estimated_tokens,
                references: refs,
                supported_platforms: spec.platforms.clone(),
                plugin_id: Some(self.plugin_id.clone()),
                license: self.license.clone(),
                upstream: self.upstream.clone(),
            });
        }
        Ok(out)
    }

    /// Attaches plugin-level contract metadata onto an auto-discovered component
    /// when `plugin-source.json` exists without an explicit `components[]` list.
    pub fn apply_to(&self, comp: &mut DiscoveredComponent) {
        if comp.plugin_id.is_none() {
            comp.plugin_id = Some(self.plugin_id.clone());
        }
        if comp.license.is_none() {
            comp.license = self.license.clone();
        }
        if comp.upstream.is_none() {
            comp.upstream = self.upstream.clone();
        }
        if comp.supported_platforms.is_empty() {
            comp.supported_platforms = self.supported_platforms.clone();
        }
    }
}

fn inspect_declared_path(
    path: &Path,
    spec: &ParsedComponentSpec,
    plugin_desc: &str,
) -> AdapterResult<(String, String, usize, RiskTier, Vec<String>)> {
    let default_risk = match spec.kind {
        ComponentKind::Skill | ComponentKind::Rule | ComponentKind::Agent => {
            RiskTier::Tier0Declarative
        }
        ComponentKind::Command | ComponentKind::Hook => RiskTier::Tier1Executable,
        ComponentKind::McpServer => RiskTier::Tier2Runtime,
    };
    let fallback_desc = spec
        .description
        .clone()
        .or_else(|| {
            if plugin_desc.trim().is_empty() {
                None
            } else {
                Some(plugin_desc.trim().to_string())
            }
        })
        .unwrap_or_else(|| spec.path.clone());

    let Ok(meta) = fs::symlink_metadata(path) else {
        let hash = sha256_hex(spec.path.as_bytes());
        let tok = estimate_text_tokens(&fallback_desc);
        return Ok((fallback_desc, hash, tok, default_risk, Vec::new()));
    };

    if meta.file_type().is_symlink() {
        let hash = sha256_hex(spec.path.as_bytes());
        let tok = estimate_text_tokens(&fallback_desc);
        return Ok((fallback_desc, hash, tok, default_risk, Vec::new()));
    }

    if meta.is_dir() {
        let skill_md = path.join("SKILL.md");
        if spec.kind == ComponentKind::Skill && skill_md.is_file() {
            let raw = fs::read_to_string(&skill_md).map_err(|source| AdapterError::Io {
                path: skill_md.clone(),
                source,
            })?;
            let has_scripts = fs::symlink_metadata(path.join("scripts"))
                .is_ok_and(|m| !m.file_type().is_symlink() && m.is_dir());
            let risk = if has_scripts {
                RiskTier::Tier1Executable
            } else {
                RiskTier::Tier0Declarative
            };
            if let Ok(doc) = parse_skill_markdown(&raw) {
                let tok = estimate_skill_tokens(&doc).total_tokens;
                let desc = spec.description.clone().unwrap_or(doc.description);
                return Ok((desc, sha256_hex(raw.as_bytes()), tok, risk, doc.depends_on));
            }
            let tok = estimate_text_tokens(&raw);
            return Ok((
                fallback_desc,
                sha256_hex(raw.as_bytes()),
                tok,
                risk,
                Vec::new(),
            ));
        }
        let hash = sha256_hex(format!("{}:{}", spec.id, spec.path).as_bytes());
        let tok = estimate_text_tokens(&fallback_desc);
        return Ok((fallback_desc, hash, tok, default_risk, Vec::new()));
    }

    let bytes = fs::read(path).map_err(|source| AdapterError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    let text = String::from_utf8_lossy(&bytes);
    if spec.kind == ComponentKind::Skill
        && path.file_name().and_then(|n| n.to_str()) == Some("SKILL.md")
    {
        let has_scripts = path.parent().is_some_and(|parent| {
            fs::symlink_metadata(parent.join("scripts"))
                .is_ok_and(|m| !m.file_type().is_symlink() && m.is_dir())
        });
        let risk = if has_scripts {
            RiskTier::Tier1Executable
        } else {
            RiskTier::Tier0Declarative
        };
        if let Ok(doc) = parse_skill_markdown(&text) {
            let tok = estimate_skill_tokens(&doc).total_tokens;
            let desc = spec.description.clone().unwrap_or(doc.description);
            return Ok((desc, sha256_hex(&bytes), tok, risk, doc.depends_on));
        }
    }

    Ok((
        fallback_desc,
        sha256_hex(&bytes),
        estimate_text_tokens(&text),
        default_risk,
        Vec::new(),
    ))
}

/// Converts platform strings from `plugin-source.json` into deduplicated [`PlatformTarget`] values.
/// Web-only targets like `chatgpt-web` are ignored since `PlatformTarget` covers local IDE/CLI targets.
pub fn parse_platforms(raw: &[String]) -> Vec<PlatformTarget> {
    let mut out = Vec::new();
    for item in raw {
        let target = match item.as_str() {
            "antigravity" => Some(PlatformTarget::Antigravity),
            "claude-code" => Some(PlatformTarget::ClaudeCode),
            "codex" | "codex-local" => Some(PlatformTarget::Codex),
            "opencode" => Some(PlatformTarget::OpenCode),
            "cursor" => Some(PlatformTarget::Cursor),
            _ => None,
        };
        if let Some(t) = target
            && !out.contains(&t)
        {
            out.push(t);
        }
    }
    out
}

pub fn parse_component_kind(kind: &str) -> Option<ComponentKind> {
    match kind {
        "skill" => Some(ComponentKind::Skill),
        "rule" => Some(ComponentKind::Rule),
        "agent" => Some(ComponentKind::Agent),
        "command" | "cli" => Some(ComponentKind::Command),
        "hook" => Some(ComponentKind::Hook),
        "mcp-server" => Some(ComponentKind::McpServer),
        _ => None,
    }
}

pub fn parse_risk_tier(value: &serde_json::Value) -> Option<RiskTier> {
    if let Some(num) = value.as_u64() {
        return match num {
            0 => Some(RiskTier::Tier0Declarative),
            1 => Some(RiskTier::Tier1Executable),
            2 => Some(RiskTier::Tier2Runtime),
            _ => None,
        };
    }
    if let Some(s) = value.as_str() {
        return match s {
            "tier0-declarative" => Some(RiskTier::Tier0Declarative),
            "tier1-executable" => Some(RiskTier::Tier1Executable),
            "tier2-runtime" => Some(RiskTier::Tier2Runtime),
            _ => None,
        };
    }
    None
}

fn is_safe_relative_posix_path(rel: &str) -> bool {
    if rel.trim().is_empty() || rel.starts_with('/') || rel.contains('\\') || rel.contains('\0') {
        return false;
    }
    let path = Path::new(rel);
    if path.is_absolute() {
        return false;
    }
    path.components().all(|c| matches!(c, Component::Normal(_)))
}

/// Finds the nearest enclosing `plugin-source.json` directory between `path` and `root`.
pub(crate) fn nearest_plugin_dir(root: &Path, path: &Path) -> Option<PathBuf> {
    let mut cur = if path.is_dir() { path } else { path.parent()? };
    while cur.starts_with(root) {
        let descriptor = cur.join("plugin-source.json");
        if fs::symlink_metadata(&descriptor)
            .is_ok_and(|m| !m.file_type().is_symlink() && m.is_file())
        {
            return Some(cur.to_path_buf());
        }
        if cur == root {
            break;
        }
        cur = cur.parent()?;
    }
    None
}

#[cfg(test)]
mod tests {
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
}

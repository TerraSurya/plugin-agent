//! Parser for the extended `plugin-source.json` handoff contract (Issue #80).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

use pa_core::{
    ComponentKind, PlatformTarget, ProviderKind, RiskTier, estimate_skill_tokens,
    estimate_text_tokens, parse_skill_markdown, sha256_hex, validate_relative_path,
};
use serde::Deserialize;

use crate::indexer::hash_directory_deterministic;
use crate::inspector::ALLOWED_RUNNERS;
use crate::source::{AdapterError, AdapterResult, DiscoveredComponent, PluginUpstreamMeta};

/// Raw upstream metadata object inside `plugin-source.json`.
#[derive(Debug, Clone, Deserialize)]
pub struct PluginUpstreamDecl {
    #[serde(default)]
    pub id: Option<String>,
    pub provider: ProviderKind,
    pub url: String,
    #[serde(default, rename = "ref")]
    pub git_ref: Option<String>,
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub runner: Option<String>,
    #[serde(rename = "riskTier")]
    pub risk_tier: serde_json::Value,
}

/// Per-component upstream reference: either an ID pointing into top-level `upstreams[]`
/// or an inline upstream metadata object.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum ComponentUpstreamRef {
    ById(String),
    Inline(PluginUpstreamDecl),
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
    #[serde(default)]
    pub upstream: Option<ComponentUpstreamRef>,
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
    pub upstreams: Vec<PluginUpstreamDecl>,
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
    pub upstreams: Vec<PluginUpstreamMeta>,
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
    pub upstream: Option<PluginUpstreamMeta>,
}

impl PluginSourceManifest {
    fn load(descriptor_path: &Path) -> AdapterResult<Self> {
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

    fn parse_json(raw: &str, source_label: &str) -> AdapterResult<Self> {
        serde_json::from_str(raw).map_err(|e| AdapterError::Unavailable {
            id: source_label.to_string(),
            reason: format!("invalid plugin-source.json: {e}"),
        })
    }
}

impl DiscoveredComponent {
    /// An empty local index list can also mean that every declared platform
    /// was web-only or unknown. Only an unrestricted source can use any target.
    pub fn supports_injection_target(
        &self,
        root: &Path,
        target: PlatformTarget,
    ) -> AdapterResult<bool> {
        if !self.supported_platforms.is_empty() {
            return Ok(self.supported_platforms.contains(&target));
        }
        let Some(dir) = nearest_plugin_dir(root, &root.join(&self.relative_path)) else {
            return Ok(true);
        };
        let manifest = PluginSourceManifest::load(&dir.join("plugin-source.json"))?;
        Ok(manifest.supported_platforms.is_empty()
            && manifest.targets.is_empty()
            && !manifest
                .components
                .iter()
                .any(|c| c.id == self.id && !c.platforms.is_empty()))
    }
}

impl ParsedPluginMeta {
    /// Parses a `plugin-source.json` file safely (skipping symlinks).
    pub fn load(descriptor_path: &Path) -> AdapterResult<Self> {
        let manifest = PluginSourceManifest::load(descriptor_path)?;
        Self::from_manifest(manifest, &descriptor_path.display().to_string())
    }

    /// Parses a `plugin-source.json` payload string.
    pub fn parse_json(raw: &str, source_label: &str) -> AdapterResult<Self> {
        Self::from_manifest(
            PluginSourceManifest::parse_json(raw, source_label)?,
            source_label,
        )
    }

    fn from_manifest(manifest: PluginSourceManifest, source_label: &str) -> AdapterResult<Self> {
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

        let upstream = manifest
            .upstream
            .map(|u| parse_upstream_decl(u, &plugin_id, false))
            .transpose()?;

        let mut upstreams = Vec::with_capacity(manifest.upstreams.len());
        let mut upstream_by_id: BTreeMap<String, PluginUpstreamMeta> = BTreeMap::new();
        for decl in manifest.upstreams {
            let parsed = parse_upstream_decl(decl, &plugin_id, true)?;
            let id = parsed.id.clone().ok_or_else(|| AdapterError::Unavailable {
                id: plugin_id.clone(),
                reason: "upstreams[] entry requires a non-empty `id` in plugin-source.json".into(),
            })?;
            if upstream_by_id.contains_key(&id) {
                return Err(AdapterError::Unavailable {
                    id: plugin_id.clone(),
                    reason: format!("duplicate upstream id `{id}` in plugin-source.json"),
                });
            }
            upstream_by_id.insert(id, parsed.clone());
            upstreams.push(parsed);
        }

        let mut declared_components = Vec::with_capacity(manifest.components.len());
        for comp in manifest.components {
            if comp.id.trim().is_empty() {
                return Err(AdapterError::Unavailable {
                    id: plugin_id.clone(),
                    reason: "component entry in plugin-source.json requires a non-empty `id`"
                        .into(),
                });
            }
            let kind =
                parse_component_kind(&comp.kind).ok_or_else(|| AdapterError::Unavailable {
                    id: plugin_id.clone(),
                    reason: format!(
                        "component `{}` has unknown kind `{}` in plugin-source.json",
                        comp.id, comp.kind
                    ),
                })?;
            if !is_safe_relative_posix_path(&comp.path) {
                return Err(AdapterError::Unavailable {
                    id: plugin_id.clone(),
                    reason: format!(
                        "component `{}` has unsafe path `{}` in plugin-source.json",
                        comp.id, comp.path
                    ),
                });
            }
            let platforms = if comp.platforms.is_empty() {
                supported_platforms.clone()
            } else {
                parse_platforms(&comp.platforms)
            };
            let risk_tier = match comp.risk_tier.as_ref() {
                None => None,
                Some(val) => {
                    Some(
                        parse_risk_tier(val).ok_or_else(|| AdapterError::Unavailable {
                            id: plugin_id.clone(),
                            reason: format!(
                                "component `{}` has invalid riskTier in plugin-source.json",
                                comp.id
                            ),
                        })?,
                    )
                }
            };
            let comp_upstream = match comp.upstream {
                None => None,
                Some(ComponentUpstreamRef::ById(ref_id)) => {
                    let trimmed = ref_id.trim();
                    Some(upstream_by_id.get(trimmed).cloned().ok_or_else(|| {
                        AdapterError::Unavailable {
                            id: plugin_id.clone(),
                            reason: format!(
                                "component `{}` references unknown upstream id `{trimmed}`",
                                comp.id
                            ),
                        }
                    })?)
                }
                Some(ComponentUpstreamRef::Inline(decl)) => {
                    Some(parse_upstream_decl(decl, &plugin_id, false)?)
                }
            };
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
                upstream: comp_upstream,
            });
        }

        Ok(Self {
            plugin_id,
            description: manifest.description,
            license,
            supported_platforms,
            upstream,
            upstreams,
            declared_components,
        })
    }

    fn default_upstream(&self) -> Option<PluginUpstreamMeta> {
        self.upstream
            .clone()
            .or_else(|| (self.upstreams.len() == 1).then(|| self.upstreams[0].clone()))
    }

    /// Materializes `DiscoveredComponent` descriptors for all declared `components[]` entries
    /// inside `plugin_dir`, resolving relative paths against `source_root`.
    pub fn build_declared_components(
        &self,
        source_id: &str,
        source_root: &Path,
        plugin_dir: &Path,
    ) -> AdapterResult<Vec<DiscoveredComponent>> {
        let fallback_upstream = self.default_upstream();
        let mut out = Vec::with_capacity(self.declared_components.len());
        for spec in &self.declared_components {
            let candidate = validate_relative_path(plugin_dir, &spec.path).map_err(|err| {
                AdapterError::Unavailable {
                    id: spec.id.clone(),
                    reason: format!("unsafe declared component path `{}`: {err}", spec.path),
                }
            })?;
            let rel_path = candidate
                .strip_prefix(source_root)
                .unwrap_or(candidate.as_path())
                .to_path_buf();

            let (description, content_hash, estimated_tokens, inferred_risk, mut refs) =
                inspect_declared_path(&candidate, spec, &self.description)?;

            let effective_upstream = spec.upstream.clone().or_else(|| fallback_upstream.clone());
            let risk_tier = spec
                .risk_tier
                .or_else(|| {
                    if spec.kind == ComponentKind::McpServer {
                        effective_upstream.as_ref().map(|u| u.risk_tier)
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
                upstream: effective_upstream,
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
            comp.upstream = self.default_upstream();
        }
        if comp.supported_platforms.is_empty() {
            comp.supported_platforms = self.supported_platforms.clone();
        }
    }
}

fn parse_upstream_decl(
    decl: PluginUpstreamDecl,
    plugin_id: &str,
    require_id: bool,
) -> AdapterResult<PluginUpstreamMeta> {
    let risk_tier = parse_risk_tier(&decl.risk_tier).ok_or_else(|| AdapterError::Unavailable {
        id: plugin_id.to_string(),
        reason: "invalid upstream.riskTier in plugin-source.json".into(),
    })?;
    let url = decl.url.trim().to_string();
    if url.is_empty() {
        return Err(AdapterError::Unavailable {
            id: plugin_id.to_string(),
            reason: "upstream.url must be non-empty in plugin-source.json".into(),
        });
    }
    let id = decl
        .id
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    if require_id && id.is_none() {
        return Err(AdapterError::Unavailable {
            id: plugin_id.to_string(),
            reason: "upstreams[] entry requires a non-empty `id` in plugin-source.json".into(),
        });
    }
    let runner = match decl
        .runner
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    {
        Some(r) if ALLOWED_RUNNERS.contains(&r.as_str()) => Some(r),
        Some(r) => {
            return Err(AdapterError::Unavailable {
                id: plugin_id.to_string(),
                reason: format!(
                    "invalid upstream.runner `{r}` in plugin-source.json (expected one of {})",
                    ALLOWED_RUNNERS.join(", ")
                ),
            });
        }
        None => None,
    };
    Ok(PluginUpstreamMeta {
        id,
        provider: decl.provider,
        url,
        git_ref: decl
            .git_ref
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
        mode: decl
            .mode
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
        runner,
        risk_tier,
    })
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

    let meta = fs::symlink_metadata(path).map_err(|err| AdapterError::Unavailable {
        id: spec.id.clone(),
        reason: format!(
            "declared component path `{}` is unavailable: {err}",
            spec.path
        ),
    })?;

    if meta.file_type().is_symlink() {
        return Err(AdapterError::Unavailable {
            id: spec.id.clone(),
            reason: format!(
                "declared component path `{}` must not be a symlink",
                spec.path
            ),
        });
    }

    if meta.is_dir() {
        let skill_md = path.join("SKILL.md");
        if spec.kind == ComponentKind::Skill
            && fs::symlink_metadata(&skill_md)
                .is_ok_and(|m| !m.file_type().is_symlink() && m.is_file())
        {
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
            let dir_hash = hash_directory_deterministic(path)?;
            if let Ok(doc) = parse_skill_markdown(&raw) {
                let tok = estimate_skill_tokens(&doc).total_tokens;
                let desc = spec.description.clone().unwrap_or(doc.description);
                return Ok((desc, dir_hash, tok, risk, doc.depends_on));
            }
            let tok = estimate_text_tokens(&raw);
            return Ok((fallback_desc, dir_hash, tok, risk, Vec::new()));
        }
        let dir_hash = hash_directory_deterministic(path)?;
        let tok = estimate_text_tokens(&fallback_desc);
        return Ok((fallback_desc, dir_hash, tok, default_risk, Vec::new()));
    }

    let bytes = fs::read(path).map_err(|source| AdapterError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    let text = String::from_utf8_lossy(&bytes);
    if spec.kind == ComponentKind::Skill
        && path.file_name().and_then(|n| n.to_str()) == Some("SKILL.md")
        && let Some(parent) = path.parent()
    {
        let has_scripts = fs::symlink_metadata(parent.join("scripts"))
            .is_ok_and(|m| !m.file_type().is_symlink() && m.is_dir());
        let risk = if has_scripts {
            RiskTier::Tier1Executable
        } else {
            RiskTier::Tier0Declarative
        };
        let dir_hash = hash_directory_deterministic(parent)?;
        if let Ok(doc) = parse_skill_markdown(&text) {
            let tok = estimate_skill_tokens(&doc).total_tokens;
            let desc = spec.description.clone().unwrap_or(doc.description);
            return Ok((desc, dir_hash, tok, risk, doc.depends_on));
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
        let target = crate::ALL_PLATFORM_SPECS
            .iter()
            .find(|spec| spec.id == item || spec.target.as_str() == item)
            .map(|spec| spec.target);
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
}

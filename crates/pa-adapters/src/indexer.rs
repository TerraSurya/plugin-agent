use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use pa_core::{
    ComponentKind, RiskTier, SkillGraph, atomic_write_bytes, estimate_skill_tokens,
    estimate_text_tokens, parse_skill_markdown, sha256_hex, walk_files_no_symlinks,
};
use serde::{Deserialize, Serialize};

use crate::manifest::{ParsedPluginMeta, nearest_plugin_dir};
use crate::sniffer::{PluginFormat, sniff_plugin_dir};
use crate::source::{AdapterError, AdapterResult, DiscoveredComponent};

/// Grouped view of components belonging to a sub-plugin or folder category.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComponentGroup {
    pub group_id: String,
    pub label: String,
    pub source_id: String,
    pub component_ids: Vec<String>,
    pub total_tokens: usize,
    pub has_tier1_or_higher: bool,
}

/// Infers a logical sub-plugin or folder category label for grouping large indexed sources.
pub fn infer_component_group_label(comp: &DiscoveredComponent) -> String {
    if let Some(pid) = comp.plugin_id.as_deref().map(str::trim)
        && !pid.is_empty()
    {
        return pid.to_string();
    }
    let rel = comp.relative_path.to_string_lossy().replace('\\', "/");
    let parts: Vec<&str> = rel.split('/').filter(|s| !s.is_empty()).collect();
    if parts.len() >= 2 && parts[0] == "plugins" {
        return parts[1].to_string();
    }
    if parts.len() >= 4
        && matches!(
            parts[0],
            "skills" | "rules" | "agents" | "commands" | "hooks"
        )
    {
        return format!("{}/{}", parts[0], parts[1]);
    }
    if parts.len() >= 2
        && matches!(
            parts[0],
            "skills" | "rules" | "agents" | "commands" | "hooks"
        )
    {
        return parts[0].to_string();
    }
    "general".to_string()
}

/// Pinned index generated for an upstream Git repository checkout.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpstreamIndex {
    pub schema_version: u32,
    pub source_id: String,
    pub source_url: String,
    pub git_ref: String,
    pub commit_sha: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detected_format: Option<PluginFormat>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub catalog_plugins: Vec<String>,
    pub components: Vec<DiscoveredComponent>,
}

impl UpstreamIndex {
    /// Groups indexed components deterministically by `(source_id, group_label)`.
    pub fn component_groups(&self) -> Vec<ComponentGroup> {
        let mut map: BTreeMap<(String, String), ComponentGroup> = BTreeMap::new();
        for comp in &self.components {
            let label = infer_component_group_label(comp);
            let group_id = format!("{}::{label}", comp.source_id);
            let entry = map
                .entry((comp.source_id.clone(), label.clone()))
                .or_insert_with(|| ComponentGroup {
                    group_id,
                    label,
                    source_id: comp.source_id.clone(),
                    component_ids: Vec::new(),
                    total_tokens: 0,
                    has_tier1_or_higher: false,
                });
            entry.component_ids.push(comp.id.clone());
            entry.total_tokens += comp.estimated_tokens;
            if comp.risk_tier != RiskTier::Tier0Declarative {
                entry.has_tier1_or_higher = true;
            }
        }
        map.into_values().collect()
    }

    /// Builds a [`SkillGraph`] from all indexed `Skill` components and their
    /// explicit + detected cross-skill references (filtered to known skill IDs).
    pub fn to_skill_graph(&self) -> SkillGraph {
        let known_skills: BTreeSet<&str> = self
            .components
            .iter()
            .filter(|c| c.kind == ComponentKind::Skill)
            .map(|c| c.id.as_str())
            .collect();

        let mut graph = SkillGraph::new();
        for comp in &self.components {
            if comp.kind != ComponentKind::Skill {
                continue;
            }
            let deps: Vec<String> = comp
                .references
                .iter()
                .filter(|r| r.as_str() != comp.id && known_skills.contains(r.as_str()))
                .cloned()
                .collect();
            graph.add_skill(comp.id.clone(), deps);
        }
        graph
    }

    pub fn save_json(&self, path: &Path) -> AdapterResult<()> {
        let body = serde_json::to_string_pretty(self).map_err(|e| AdapterError::Unavailable {
            id: self.source_id.clone(),
            reason: format!("failed serializing upstream index: {e}"),
        })?;
        atomic_write_bytes(path, body.as_bytes()).map_err(|err| AdapterError::Unavailable {
            id: self.source_id.clone(),
            reason: err.to_string(),
        })
    }

    pub fn load_json(path: &Path) -> AdapterResult<Self> {
        let raw = fs::read_to_string(path).map_err(|source| AdapterError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        serde_json::from_str(&raw).map_err(|e| AdapterError::Unavailable {
            id: path.display().to_string(),
            reason: format!("failed parsing upstream index: {e}"),
        })
    }
}

/// Shared `SKILL.md` parser and deterministic directory hasher used across
/// `indexer.rs`, `local.rs`, and `manifest.rs`.
pub(crate) fn build_discovered_skill(
    source_id: &str,
    root: &Path,
    skill_md_path: &Path,
) -> AdapterResult<Option<(DiscoveredComponent, String)>> {
    let meta = fs::symlink_metadata(skill_md_path).map_err(|source| AdapterError::Io {
        path: skill_md_path.to_path_buf(),
        source,
    })?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Ok(None);
    }
    let raw = read_text(skill_md_path)?;
    let Ok(doc) = parse_skill_markdown(&raw) else {
        return Ok(None);
    };
    let skill_dir = skill_md_path.parent().unwrap_or(root);
    let has_scripts = fs::symlink_metadata(skill_dir.join("scripts"))
        .is_ok_and(|m| !m.file_type().is_symlink() && m.is_dir());
    let hash = hash_directory_deterministic(skill_dir)?;
    let tokens = estimate_skill_tokens(&doc);
    let rel = skill_md_path
        .strip_prefix(root)
        .unwrap_or(skill_md_path)
        .to_path_buf();
    let comp = DiscoveredComponent {
        id: doc.name,
        source_id: source_id.to_string(),
        kind: ComponentKind::Skill,
        risk_tier: if has_scripts {
            RiskTier::Tier1Executable
        } else {
            RiskTier::Tier0Declarative
        },
        description: doc.description,
        relative_path: rel,
        content_hash: hash,
        estimated_tokens: tokens.total_tokens,
        references: doc.depends_on,
        supported_platforms: Vec::new(),
        plugin_id: None,
        license: None,
        upstream: None,
    };
    Ok(Some((comp, doc.body)))
}

/// Deterministic SHA-256 content hash over all non-symlink files inside `dir`.
pub(crate) fn hash_directory_deterministic(dir: &Path) -> AdapterResult<String> {
    let files = collect_filtered_files(dir)?;
    let mut manifest = String::new();
    for file in files {
        let rel = file
            .strip_prefix(dir)
            .unwrap_or(&file)
            .to_string_lossy()
            .replace('\\', "/");
        let bytes = fs::read(&file).map_err(|source| AdapterError::Io {
            path: file.clone(),
            source,
        })?;
        manifest.push_str(&rel);
        manifest.push(':');
        manifest.push_str(&sha256_hex(&bytes));
        manifest.push('\n');
    }
    Ok(sha256_hex(manifest.as_bytes()))
}

fn collect_filtered_files(root: &Path) -> AdapterResult<Vec<PathBuf>> {
    let all = walk_files_no_symlinks(root).map_err(|err| AdapterError::Unavailable {
        id: root.display().to_string(),
        reason: err.to_string(),
    })?;
    Ok(all
        .into_iter()
        .filter(|path| {
            let Ok(rel) = path.strip_prefix(root) else {
                return false;
            };
            !rel.components().any(|c| {
                c.as_os_str().to_str().is_some_and(|name| {
                    matches!(name, ".git" | "target" | "node_modules" | "__pycache__")
                })
            })
        })
        .collect())
}

/// Indexes skills (`**/SKILL.md`), rules (`rules/**/*.md`), agents (`agents/**/*.md`),
/// commands (`commands/**/*.md`), and hooks (`hooks/**/*`) under `root`.
///
/// Computes deterministic SHA-256 content hashes, assigns `RiskTier` per Discussion #37,
/// uses path-qualified IDs for nested auxiliary components, skips non-hook docs under
/// `hooks/`, and detects cross-skill references.
pub fn index_upstream_tree(
    source_id: &str,
    source_url: &str,
    git_ref: &str,
    commit_sha: Option<String>,
    root: &Path,
) -> AdapterResult<UpstreamIndex> {
    if !root.exists() {
        return Err(AdapterError::Unavailable {
            id: source_id.to_string(),
            reason: format!("source root `{}` does not exist", root.display()),
        });
    }

    let files = collect_filtered_files(root)?;

    let mut components = Vec::new();
    let mut skill_bodies: BTreeMap<String, String> = BTreeMap::new();
    let mut plugin_manifests: BTreeMap<PathBuf, ParsedPluginMeta> = BTreeMap::new();
    let mut declared_plugin_dirs: BTreeSet<PathBuf> = BTreeSet::new();

    // First pass: load any plugin-source.json manifests and materialize declared components[].
    for path in &files {
        if path.file_name().and_then(|n| n.to_str()) != Some("plugin-source.json") {
            continue;
        }
        let Some(plugin_dir) = path.parent() else {
            continue;
        };
        if let Ok(meta) = ParsedPluginMeta::load(path) {
            if !meta.declared_components.is_empty() {
                let declared = meta.build_declared_components(source_id, root, plugin_dir)?;
                for comp in declared {
                    if comp.kind == ComponentKind::Skill {
                        let abs = root.join(&comp.relative_path);
                        let skill_md = if abs.is_dir() {
                            abs.join("SKILL.md")
                        } else {
                            abs
                        };
                        if let Ok(raw) = read_text(&skill_md)
                            && let Ok(doc) = parse_skill_markdown(&raw)
                        {
                            skill_bodies.insert(comp.id.clone(), doc.body);
                        }
                    }
                    components.push(comp);
                }
                declared_plugin_dirs.insert(plugin_dir.to_path_buf());
            }
            plugin_manifests.insert(plugin_dir.to_path_buf(), meta);
        }
    }

    for path in files {
        let rel = match path.strip_prefix(root) {
            Ok(r) => r,
            Err(_) => continue,
        };
        if declared_plugin_dirs
            .iter()
            .any(|plugin_dir| path.starts_with(plugin_dir))
        {
            continue;
        }
        let enclosing_meta = nearest_plugin_dir(root, &path).and_then(|d| plugin_manifests.get(&d));
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");

        if file_name == "SKILL.md" {
            if let Some((mut comp, body)) = build_discovered_skill(source_id, root, &path)? {
                skill_bodies.insert(comp.id.clone(), body);
                if let Some(meta) = enclosing_meta {
                    meta.apply_to(&mut comp);
                }
                components.push(comp);
            }
            continue;
        }

        if let Some((kind, risk_tier, inner_rel)) = classify_auxiliary_component(&rel_str) {
            let bytes = fs::read(&path).map_err(|source| AdapterError::Io {
                path: path.clone(),
                source,
            })?;
            let text = String::from_utf8_lossy(&bytes);
            let id = format_auxiliary_component_id(kind, &inner_rel, file_name);
            let description = first_summary_line(&text, &rel_str);
            let mut comp = DiscoveredComponent {
                id,
                source_id: source_id.to_string(),
                kind,
                risk_tier,
                description,
                relative_path: rel.to_path_buf(),
                content_hash: sha256_hex(&bytes),
                estimated_tokens: estimate_text_tokens(&text),
                references: Vec::new(),
                supported_platforms: Vec::new(),
                plugin_id: None,
                license: None,
                upstream: None,
            };
            if let Some(meta) = enclosing_meta {
                meta.apply_to(&mut comp);
            }
            components.push(comp);
        }
    }

    // Cross-reference pass: detect mentions of other known skill IDs in each skill body.
    let skill_ids: Vec<String> = skill_bodies.keys().cloned().collect();
    for comp in &mut components {
        if comp.kind != ComponentKind::Skill {
            continue;
        }
        if let Some(body) = skill_bodies.get(&comp.id) {
            let mut refs: BTreeSet<String> = comp.references.iter().cloned().collect();
            for candidate in &skill_ids {
                if candidate == &comp.id {
                    continue;
                }
                if contains_token_reference(body, candidate) {
                    refs.insert(candidate.clone());
                }
            }
            comp.references = refs.into_iter().collect();
        }
    }

    components.sort_by(|a, b| a.id.cmp(&b.id).then(a.relative_path.cmp(&b.relative_path)));

    let sniffed = sniff_plugin_dir(root).ok();
    let detected_format = sniffed.as_ref().map(|s| s.format);
    let catalog_plugins = sniffed
        .as_ref()
        .map(|s| s.catalog_plugins.clone())
        .unwrap_or_default();

    let marketplace_dirs = load_marketplace_plugin_dirs(root);
    if !marketplace_dirs.is_empty() {
        for comp in &mut components {
            if comp.plugin_id.is_some() {
                continue;
            }
            let rel_posix = comp.relative_path.to_string_lossy().replace('\\', "/");
            if let Some((_, plugin_name)) = marketplace_dirs.iter().find(|(prefix, _)| {
                rel_posix == *prefix || rel_posix.starts_with(&format!("{prefix}/"))
            }) {
                comp.plugin_id = Some(plugin_name.clone());
            }
        }
    }

    Ok(UpstreamIndex {
        schema_version: 1,
        source_id: source_id.to_string(),
        source_url: source_url.to_string(),
        git_ref: git_ref.to_string(),
        commit_sha,
        detected_format,
        catalog_plugins,
        components,
    })
}

fn load_marketplace_plugin_dirs(root: &Path) -> Vec<(String, String)> {
    let mut mappings = Vec::new();
    for rel in [
        ".claude-plugin/marketplace.json",
        ".agents/plugins/marketplace.json",
    ] {
        let candidate = root.join(rel);
        let ok = fs::symlink_metadata(&candidate)
            .is_ok_and(|m| !m.file_type().is_symlink() && m.is_file());
        if !ok {
            continue;
        }
        let Ok(raw) = fs::read_to_string(&candidate) else {
            continue;
        };
        let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) else {
            continue;
        };
        let Some(entries) = val.get("plugins").and_then(|p| p.as_array()) else {
            continue;
        };
        for entry in entries {
            let Some(name) = entry
                .get("name")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let raw_src = match entry.get("source") {
                Some(serde_json::Value::String(s)) => Some(s.as_str()),
                Some(serde_json::Value::Object(obj)) => obj.get("path").and_then(|p| p.as_str()),
                _ => None,
            };
            let dir_rel = raw_src
                .unwrap_or(name)
                .trim()
                .trim_start_matches("./")
                .trim_end_matches('/')
                .replace('\\', "/");
            if !dir_rel.is_empty() && !dir_rel.starts_with('/') && !dir_rel.contains("..") {
                mappings.push((dir_rel, name.to_string()));
            }
        }
    }
    mappings.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then(a.0.cmp(&b.0)));
    mappings
}

fn is_non_hook_doc_file(file_name: &str) -> bool {
    let lower = file_name.to_ascii_lowercase();
    lower.ends_with(".md")
        || lower.ends_with(".txt")
        || lower.starts_with("readme")
        || lower.starts_with("license")
}

fn classify_auxiliary_component(rel_posix: &str) -> Option<(ComponentKind, RiskTier, String)> {
    let effective = if let Some(rest) = rel_posix.strip_prefix("plugins/") {
        rest.split_once('/')
            .map(|(_, tail)| tail)
            .unwrap_or(rel_posix)
    } else {
        rel_posix
    };
    let lower = effective.to_ascii_lowercase();
    if lower.starts_with("rules/") && lower.ends_with(".md") {
        Some((
            ComponentKind::Rule,
            RiskTier::Tier0Declarative,
            effective["rules/".len()..].to_string(),
        ))
    } else if lower.starts_with("agents/") && lower.ends_with(".md") {
        Some((
            ComponentKind::Agent,
            RiskTier::Tier0Declarative,
            effective["agents/".len()..].to_string(),
        ))
    } else if lower.starts_with("commands/") && lower.ends_with(".md") {
        Some((
            ComponentKind::Command,
            RiskTier::Tier1Executable,
            effective["commands/".len()..].to_string(),
        ))
    } else if lower.starts_with("hooks/") {
        let inner = &effective["hooks/".len()..];
        let fname = Path::new(inner)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(inner);
        if is_non_hook_doc_file(fname) {
            return None;
        }
        Some((
            ComponentKind::Hook,
            RiskTier::Tier1Executable,
            inner.to_string(),
        ))
    } else {
        None
    }
}

fn format_auxiliary_component_id(
    kind: ComponentKind,
    inner_rel: &str,
    fallback_name: &str,
) -> String {
    let prefix = match kind {
        ComponentKind::Rule => "rule",
        ComponentKind::Agent => "agent",
        ComponentKind::Command => "command",
        ComponentKind::Hook => "hook",
        _ => "item",
    };
    let path = Path::new(inner_rel);
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(fallback_name);
    let dir_parts: Vec<&str> = path
        .parent()
        .into_iter()
        .flat_map(|p| p.components())
        .filter_map(|c| c.as_os_str().to_str())
        .filter(|s| !s.is_empty() && *s != ".")
        .collect();
    if dir_parts.is_empty() {
        format!("{prefix}:{stem}")
    } else {
        format!("{prefix}:{}-{stem}", dir_parts.join("-"))
    }
}

fn first_summary_line(text: &str, fallback: &str) -> String {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with("---") && !line.starts_with('#'))
        .map(|s| s.chars().take(120).collect())
        .unwrap_or_else(|| fallback.to_string())
}

pub(crate) fn contains_token_reference(body: &str, skill_id: &str) -> bool {
    if skill_id.chars().count() < 3 {
        return false;
    }
    let bytes = body.as_bytes();
    let needle = skill_id.as_bytes();
    let mut start = 0;
    while let Some(pos) = body[start..].find(skill_id) {
        let abs = start + pos;
        let end = abs + needle.len();
        let left_ok = abs == 0 || !is_slug_char(bytes[abs - 1]);
        let right_ok = end == bytes.len() || !is_slug_char(bytes[end]);
        if left_ok && right_ok {
            return true;
        }
        let step = body[abs..].chars().next().map_or(1, char::len_utf8);
        start = abs + step;
    }
    false
}

fn is_slug_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'-' || b == b'_'
}

fn read_text(path: &Path) -> AdapterResult<String> {
    fs::read_to_string(path).map_err(|source| AdapterError::Io {
        path: path.to_path_buf(),
        source,
    })
}

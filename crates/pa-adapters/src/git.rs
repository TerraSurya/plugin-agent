use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use pa_core::{
    ComponentKind, ProviderKind, RiskTier, SkillGraph, estimate_skill_tokens, estimate_text_tokens,
    parse_skill_markdown, sha256_hex,
};
use serde::{Deserialize, Serialize};

use crate::manifest::{ParsedPluginMeta, nearest_plugin_dir};
use crate::sniffer::{PluginFormat, sniff_plugin_dir};
use crate::source::{AdapterError, AdapterResult, DiscoveredComponent, SourceProvider};

/// Resolves the XDG cache root for upstream source checkouts:
/// `$XDG_CACHE_HOME/plugin-agent/sources` (falling back to `$HOME/.cache/plugin-agent/sources`).
pub fn xdg_sources_cache_dir() -> AdapterResult<PathBuf> {
    if let Ok(xdg) = std::env::var("XDG_CACHE_HOME")
        && !xdg.trim().is_empty()
    {
        return Ok(PathBuf::from(xdg).join("plugin-agent").join("sources"));
    }
    if let Ok(home) = std::env::var("HOME")
        && !home.trim().is_empty()
    {
        return Ok(PathBuf::from(home)
            .join(".cache")
            .join("plugin-agent")
            .join("sources"));
    }
    Err(AdapterError::Unavailable {
        id: "xdg-cache".into(),
        reason: "neither XDG_CACHE_HOME nor HOME is set".into(),
    })
}

/// Validates that a source identifier is safe for use as a single cache directory name.
pub fn validate_source_id(id: &str) -> AdapterResult<()> {
    let valid = !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_');
    if valid {
        Ok(())
    } else {
        Err(AdapterError::InvalidSourceId(id.to_string()))
    }
}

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
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|source| AdapterError::Io {
                path: parent.to_path_buf(),
                source,
            })?;
        }
        let body = serde_json::to_string_pretty(self).map_err(|e| AdapterError::Unavailable {
            id: self.source_id.clone(),
            reason: format!("failed serializing upstream index: {e}"),
        })?;
        fs::write(path, body).map_err(|source| AdapterError::Io {
            path: path.to_path_buf(),
            source,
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

/// Read-only upstream Git source provider backed by the system `git` CLI (zero Node/npm).
#[derive(Debug, Clone)]
pub struct GitSource {
    id: String,
    repo_url: String,
    git_ref: String,
    cache_root: PathBuf,
}

fn validate_git_repo_url(url: &str) -> AdapterResult<()> {
    let trimmed = url.trim();
    if trimmed.is_empty()
        || trimmed.starts_with('-')
        || url.starts_with('-')
        || url.bytes().any(|b| b == 0 || b == b'\r' || b == b'\n')
    {
        return Err(AdapterError::Unavailable {
            id: url.to_string(),
            reason: "invalid git repository URL or path".to_string(),
        });
    }
    Ok(())
}

fn validate_git_ref(git_ref: &str) -> AdapterResult<()> {
    if git_ref.is_empty()
        || git_ref.starts_with('-')
        || git_ref
            .bytes()
            .any(|b| b == 0 || b == b'\r' || b == b'\n' || b.is_ascii_whitespace())
    {
        return Err(AdapterError::Unavailable {
            id: git_ref.to_string(),
            reason: "invalid git ref".to_string(),
        });
    }
    Ok(())
}

impl GitSource {
    pub fn new(
        id: impl Into<String>,
        repo_url: impl Into<String>,
        git_ref: impl Into<String>,
        cache_root: impl Into<PathBuf>,
    ) -> AdapterResult<Self> {
        let id = id.into();
        let repo_url = repo_url.into();
        let git_ref = git_ref.into();
        validate_source_id(&id)?;
        validate_git_repo_url(&repo_url)?;
        validate_git_ref(&git_ref)?;
        Ok(Self {
            id,
            repo_url,
            git_ref,
            cache_root: cache_root.into(),
        })
    }

    pub fn from_xdg(
        id: impl Into<String>,
        repo_url: impl Into<String>,
        git_ref: impl Into<String>,
    ) -> AdapterResult<Self> {
        let cache_root = xdg_sources_cache_dir()?;
        Self::new(id, repo_url, git_ref, cache_root)
    }

    pub fn repo_url(&self) -> &str {
        &self.repo_url
    }

    pub fn git_ref(&self) -> &str {
        &self.git_ref
    }

    pub fn checkout_dir(&self) -> PathBuf {
        self.cache_root.join(&self.id).join("repo")
    }

    pub fn index_path(&self) -> PathBuf {
        self.cache_root.join(&self.id).join("index.json")
    }

    /// Performs a shallow clone on first fetch or shallow fetch + detached checkout on update,
    /// returning the exact resolved `HEAD` commit SHA.
    pub fn fetch_shallow(&self) -> AdapterResult<String> {
        let checkout = self.checkout_dir();
        if checkout.join(".git").exists() {
            run_git(
                &[
                    "-C",
                    &checkout.to_string_lossy(),
                    "fetch",
                    "--depth",
                    "1",
                    "--",
                    "origin",
                    &self.git_ref,
                ],
                "git fetch",
            )?;
            run_git(
                &[
                    "-C",
                    &checkout.to_string_lossy(),
                    "checkout",
                    "--detach",
                    "FETCH_HEAD",
                ],
                "git checkout FETCH_HEAD",
            )?;
        } else {
            if let Some(parent) = checkout.parent() {
                fs::create_dir_all(parent).map_err(|source| AdapterError::Io {
                    path: parent.to_path_buf(),
                    source,
                })?;
            }
            run_git(
                &[
                    "clone",
                    "--depth",
                    "1",
                    "--branch",
                    &self.git_ref,
                    "--single-branch",
                    "--",
                    &self.repo_url,
                    &checkout.to_string_lossy(),
                ],
                "git clone --depth 1",
            )?;
        }

        resolve_head_sha(&checkout)
    }

    /// Indexes the cached checkout (skills, rules, agents, commands, hooks) with exact SHA
    /// and saves `index.json` alongside the cache entry.
    pub fn build_and_save_index(&self) -> AdapterResult<UpstreamIndex> {
        let checkout = self.checkout_dir();
        if !checkout.exists() {
            return Err(AdapterError::Unavailable {
                id: self.id.clone(),
                reason: format!("git cache `{}` not fetched yet", checkout.display()),
            });
        }
        let commit_sha = resolve_head_sha(&checkout).ok();
        let index = index_upstream_tree(
            &self.id,
            &self.repo_url,
            &self.git_ref,
            commit_sha,
            &checkout,
        )?;
        index.save_json(&self.index_path())?;
        Ok(index)
    }
}

impl SourceProvider for GitSource {
    fn source_id(&self) -> &str {
        &self.id
    }

    fn provider_kind(&self) -> ProviderKind {
        ProviderKind::Git
    }

    fn discover(&self) -> AdapterResult<Vec<DiscoveredComponent>> {
        let index = self.build_and_save_index()?;
        Ok(index.components)
    }
}

/// Resolves the current `HEAD` commit SHA of a Git checkout.
pub fn resolve_head_sha(repo_dir: &Path) -> AdapterResult<String> {
    let out = run_git(
        &["-C", &repo_dir.to_string_lossy(), "rev-parse", "HEAD"],
        "git rev-parse HEAD",
    )?;
    Ok(out.trim().to_string())
}

/// Indexes skills (`**/SKILL.md`), rules (`rules/**/*.md`), agents (`agents/**/*.md`),
/// commands (`commands/**/*.md`), and hooks (`hooks/**/*`) under `root`.
///
/// Computes deterministic SHA-256 content hashes, assigns `RiskTier` per Discussion #37,
/// and detects cross-skill references (both explicit `depends_on` and body mentions).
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

    let mut files = Vec::new();
    collect_files(root, &mut files)?;
    files.sort();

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
            let raw = read_text(&path)?;
            if let Ok(doc) = parse_skill_markdown(&raw) {
                let skill_dir = path.parent().unwrap_or(root);
                let has_scripts = fs::symlink_metadata(skill_dir.join("scripts"))
                    .is_ok_and(|m| !m.file_type().is_symlink() && m.is_dir());
                let hash = hash_directory_deterministic(skill_dir)?;
                let tokens = estimate_skill_tokens(&doc);
                skill_bodies.insert(doc.name.clone(), doc.body.clone());
                let mut comp = DiscoveredComponent {
                    id: doc.name,
                    source_id: source_id.to_string(),
                    kind: ComponentKind::Skill,
                    risk_tier: if has_scripts {
                        RiskTier::Tier1Executable
                    } else {
                        RiskTier::Tier0Declarative
                    },
                    description: doc.description,
                    relative_path: rel.to_path_buf(),
                    content_hash: hash,
                    estimated_tokens: tokens.total_tokens,
                    references: doc.depends_on,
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
            continue;
        }

        if let Some((kind, risk_tier)) = classify_auxiliary_component(&rel_str) {
            let bytes = fs::read(&path).map_err(|source| AdapterError::Io {
                path: path.clone(),
                source,
            })?;
            let text = String::from_utf8_lossy(&bytes);
            let stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(file_name);
            let id = format!(
                "{}:{}",
                match kind {
                    ComponentKind::Rule => "rule",
                    ComponentKind::Agent => "agent",
                    ComponentKind::Command => "command",
                    ComponentKind::Hook => "hook",
                    _ => "item",
                },
                stem
            );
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
    // Match longest directory prefix first.
    mappings.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then(a.0.cmp(&b.0)));
    mappings
}

fn classify_auxiliary_component(rel_posix: &str) -> Option<(ComponentKind, RiskTier)> {
    let lower = rel_posix.to_ascii_lowercase();
    let effective = if let Some(rest) = lower.strip_prefix("plugins/") {
        rest.split_once('/').map(|(_, tail)| tail).unwrap_or(&lower)
    } else {
        lower.as_str()
    };
    if effective.starts_with("rules/") && effective.ends_with(".md") {
        Some((ComponentKind::Rule, RiskTier::Tier0Declarative))
    } else if effective.starts_with("agents/") && effective.ends_with(".md") {
        Some((ComponentKind::Agent, RiskTier::Tier0Declarative))
    } else if effective.starts_with("commands/") && effective.ends_with(".md") {
        Some((ComponentKind::Command, RiskTier::Tier1Executable))
    } else if effective.starts_with("hooks/") {
        Some((ComponentKind::Hook, RiskTier::Tier1Executable))
    } else {
        None
    }
}

fn first_summary_line(text: &str, fallback: &str) -> String {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with("---") && !line.starts_with('#'))
        .map(|s| s.chars().take(120).collect())
        .unwrap_or_else(|| fallback.to_string())
}

fn contains_token_reference(body: &str, skill_id: &str) -> bool {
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

fn hash_directory_deterministic(dir: &Path) -> AdapterResult<String> {
    let mut files = Vec::new();
    collect_files(dir, &mut files)?;
    files.sort();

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

fn collect_files(dir: &Path, out: &mut Vec<PathBuf>) -> AdapterResult<()> {
    let entries = fs::read_dir(dir).map_err(|source| AdapterError::Io {
        path: dir.to_path_buf(),
        source,
    })?;
    for entry in entries.flatten() {
        let path = entry.path();
        let meta = match fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
            Err(source) => {
                return Err(AdapterError::Io { path, source });
            }
        };
        let file_type = meta.file_type();
        if file_type.is_symlink() {
            continue;
        }
        if file_type.is_dir() {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if matches!(name, ".git" | "target" | "node_modules" | "__pycache__") {
                continue;
            }
            collect_files(&path, out)?;
        } else if file_type.is_file() {
            out.push(path);
        }
    }
    Ok(())
}

fn read_text(path: &Path) -> AdapterResult<String> {
    fs::read_to_string(path).map_err(|source| AdapterError::Io {
        path: path.to_path_buf(),
        source,
    })
}

fn run_git(args: &[&str], label: &str) -> AdapterResult<String> {
    let output = Command::new("git")
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(std::process::Stdio::null())
        .args(args)
        .output()
        .map_err(|e| AdapterError::GitCommand {
            command: label.to_string(),
            stderr: e.to_string(),
        })?;
    if !output.status.success() {
        return Err(AdapterError::GitCommand {
            command: label.to_string(),
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_string(),
        });
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unique_temp_dir(prefix: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("{prefix}_{nanos}"));
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    fn write_file(path: &Path, content: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("mkdir");
        }
        fs::write(path, content).expect("write");
    }

    #[test]
    fn rejects_unsafe_source_ids() {
        assert!(validate_source_id("ecc").is_ok());
        assert!(validate_source_id("team_skills-2").is_ok());
        assert!(validate_source_id("../escape").is_err());
        assert!(validate_source_id("UPPER").is_err());
        assert!(validate_source_id("").is_err());
    }

    #[test]
    fn indexes_skills_rules_agents_commands_hooks_and_references() {
        let root = unique_temp_dir("pa_index_test");
        write_file(
            &root.join("skills/base-rules/SKILL.md"),
            "---\nname: base-rules\ndescription: Core coding rules\n---\nAlways handle errors.\n",
        );
        write_file(
            &root.join("skills/rust-patterns/SKILL.md"),
            "---\nname: rust-patterns\ndescription: Rust idioms\n---\nCombine with `base-rules` before editing.\n",
        );
        write_file(
            &root.join("skills/rust-patterns/scripts/check.sh"),
            "#!/bin/sh\necho ok\n",
        );
        write_file(&root.join("rules/security.md"), "Never commit secrets.\n");
        write_file(
            &root.join("agents/reviewer.md"),
            "Focus on correctness first.\n",
        );
        write_file(&root.join("commands/audit.md"), "Run audit checks.\n");
        write_file(&root.join("hooks/pre-commit.sh"), "#!/bin/sh\nexit 0\n");

        let index = index_upstream_tree(
            "ecc",
            "https://example.invalid/ecc",
            "main",
            Some("deadbeef".into()),
            &root,
        )
        .expect("index");

        let by_id: BTreeMap<_, _> = index
            .components
            .iter()
            .map(|c| (c.id.as_str(), c))
            .collect();
        assert_eq!(by_id["base-rules"].risk_tier, RiskTier::Tier0Declarative);
        assert_eq!(by_id["rust-patterns"].risk_tier, RiskTier::Tier1Executable);
        assert_eq!(by_id["rust-patterns"].references, vec!["base-rules"]);
        assert_eq!(by_id["rule:security"].kind, ComponentKind::Rule);
        assert_eq!(by_id["agent:reviewer"].kind, ComponentKind::Agent);
        assert_eq!(by_id["command:audit"].risk_tier, RiskTier::Tier1Executable);
        assert_eq!(
            by_id["hook:pre-commit"].risk_tier,
            RiskTier::Tier1Executable
        );

        let graph = index.to_skill_graph();
        let closure = graph
            .resolve_closure(&["rust-patterns".into()])
            .expect("closure");
        assert_eq!(closure, vec!["base-rules", "rust-patterns"]);

        let idx_file = root.join("index.json");
        index.save_json(&idx_file).expect("save");
        let loaded = UpstreamIndex::load_json(&idx_file).expect("load");
        assert_eq!(loaded, index);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn git_source_shallow_clones_and_pins_commit_sha() {
        let work = unique_temp_dir("pa_git_source_test");
        let origin = work.join("origin");
        let cache = work.join("cache");
        fs::create_dir_all(&origin).expect("origin dir");

        write_file(
            &origin.join("skills/demo-skill/SKILL.md"),
            "---\nname: demo-skill\ndescription: Demo upstream skill\n---\nHello v1.\n",
        );

        run_git(
            &["-C", &origin.to_string_lossy(), "init", "-b", "main"],
            "git init",
        )
        .expect("init");
        run_git(
            &[
                "-C",
                &origin.to_string_lossy(),
                "config",
                "user.email",
                "test@example.invalid",
            ],
            "git config email",
        )
        .expect("email");
        run_git(
            &[
                "-C",
                &origin.to_string_lossy(),
                "config",
                "user.name",
                "Test User",
            ],
            "git config name",
        )
        .expect("name");
        run_git(&["-C", &origin.to_string_lossy(), "add", "."], "git add").expect("add");
        run_git(
            &["-C", &origin.to_string_lossy(), "commit", "-m", "v1"],
            "git commit",
        )
        .expect("commit");
        let sha_v1 = resolve_head_sha(&origin).expect("sha v1");

        let source =
            GitSource::new("demo", origin.to_string_lossy(), "main", &cache).expect("git source");
        let fetched_sha = source.fetch_shallow().expect("shallow clone");
        assert_eq!(fetched_sha, sha_v1);

        let index_v1 = source.build_and_save_index().expect("index v1");
        assert_eq!(index_v1.commit_sha.as_deref(), Some(sha_v1.as_str()));
        assert_eq!(index_v1.components.len(), 1);
        assert!(source.index_path().exists());

        // Advance origin and ensure shallow fetch updates pinned SHA & content hash.
        write_file(
            &origin.join("skills/demo-skill/SKILL.md"),
            "---\nname: demo-skill\ndescription: Demo upstream skill\n---\nHello v2 updated.\n",
        );
        run_git(&["-C", &origin.to_string_lossy(), "add", "."], "git add v2").expect("add v2");
        run_git(
            &["-C", &origin.to_string_lossy(), "commit", "-m", "v2"],
            "git commit v2",
        )
        .expect("commit v2");
        let sha_v2 = resolve_head_sha(&origin).expect("sha v2");

        let fetched_v2 = source.fetch_shallow().expect("shallow fetch v2");
        assert_eq!(fetched_v2, sha_v2);
        let index_v2 = source.build_and_save_index().expect("index v2");
        assert_ne!(
            index_v1.components[0].content_hash,
            index_v2.components[0].content_hash
        );

        let _ = fs::remove_dir_all(&work);
    }

    #[cfg(unix)]
    #[test]
    fn index_upstream_tree_skips_symlinks() {
        let work = unique_temp_dir("pa_git_symlink_escape");
        let root = work.join("source");
        let outside = work.join("outside");
        write_file(
            &outside.join("skills/escaped/SKILL.md"),
            "---\nname: escaped\ndescription: Secret outside\n---\nSecret\n",
        );
        write_file(&outside.join("rule-secret.md"), "# Secret Rule\n");
        write_file(
            &root.join("skills/legit/SKILL.md"),
            "---\nname: legit\ndescription: Safe skill\n---\nSafe body\n",
        );
        fs::create_dir_all(root.join("rules")).expect("mkdir rules");
        fs::create_dir_all(root.join("skills/linked-file")).expect("mkdir linked-file");
        std::os::unix::fs::symlink(
            outside.join("skills/escaped"),
            root.join("skills/linked-dir"),
        )
        .expect("symlink dir");
        std::os::unix::fs::symlink(
            outside.join("skills/escaped/SKILL.md"),
            root.join("skills/linked-file/SKILL.md"),
        )
        .expect("symlink SKILL.md");
        std::os::unix::fs::symlink(outside.join("rule-secret.md"), root.join("rules/secret.md"))
            .expect("symlink rule");

        let index =
            index_upstream_tree("demo", "local", "main", None, &root).expect("index upstream");
        let ids: Vec<&str> = index.components.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, vec!["legit"]);

        let _ = fs::remove_dir_all(&work);
    }

    #[test]
    fn groups_marketplace_subplugins_and_folder_categories() {
        let root = unique_temp_dir("pa_git_grouping");
        write_file(
            &root.join(".claude-plugin/marketplace.json"),
            r#"{
  "name": "mega-pack",
  "plugins": [
    {"name": "pack-rust", "source": "./plugins/rust"},
    {"name": "pack-web", "source": {"source": "local", "path": "./plugins/web"}}
  ]
}"#,
        );
        write_file(
            &root.join("plugins/rust/skills/cargo-check/SKILL.md"),
            "---\nname: cargo-check\ndescription: Rust check\n---\nBody\n",
        );
        write_file(
            &root.join("plugins/rust/skills/clippy-fix/SKILL.md"),
            "---\nname: clippy-fix\ndescription: Clippy fix\n---\nBody\n",
        );
        write_file(
            &root.join("plugins/web/skills/css-grid/SKILL.md"),
            "---\nname: css-grid\ndescription: CSS grid\n---\nBody\n",
        );
        // Ungrouped skills fall back to folder category grouping
        write_file(
            &root.join("skills/security/audit-a/SKILL.md"),
            "---\nname: audit-a\ndescription: Sec A\n---\nBody\n",
        );
        write_file(
            &root.join("skills/security/audit-b/SKILL.md"),
            "---\nname: audit-b\ndescription: Sec B\n---\nBody\n",
        );

        let idx = index_upstream_tree("mega", "local", "main", None, &root).expect("index");
        assert_eq!(idx.catalog_plugins, vec!["pack-rust", "pack-web"]);

        let rust_comp = idx
            .components
            .iter()
            .find(|c| c.id == "cargo-check")
            .expect("cargo-check");
        assert_eq!(rust_comp.plugin_id.as_deref(), Some("pack-rust"));

        let web_comp = idx
            .components
            .iter()
            .find(|c| c.id == "css-grid")
            .expect("css-grid");
        assert_eq!(web_comp.plugin_id.as_deref(), Some("pack-web"));

        let groups = idx.component_groups();
        let group_labels: Vec<&str> = groups.iter().map(|g| g.label.as_str()).collect();
        assert!(group_labels.contains(&"pack-rust"));
        assert!(group_labels.contains(&"pack-web"));
        assert!(group_labels.contains(&"skills/security"));

        let rust_group = groups.iter().find(|g| g.label == "pack-rust").unwrap();
        assert_eq!(rust_group.component_ids.len(), 2);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn git_source_rejects_option_injection_and_handles_utf8_refs() {
        let tmp = unique_temp_dir("git_sec");
        assert!(
            GitSource::new("bad", "--upload-pack=sh -c id", "main", &tmp).is_err(),
            "leading dash URL must be rejected"
        );
        assert!(
            GitSource::new("bad", "https://example.invalid/repo.git", "--option", &tmp).is_err(),
            "leading dash ref must be rejected"
        );
        assert!(
            GitSource::new("bad", "https://example.invalid/repo.git", "bad ref", &tmp).is_err(),
            "whitespace in ref must be rejected"
        );

        // Must not panic when advancing past multi-byte UTF-8 boundary matches
        assert!(contains_token_reference("xélan élan", "élan"));
        assert!(!contains_token_reference("x日本語", "日本語"));
        assert!(contains_token_reference("x日本語 日本語", "日本語"));
        assert!(!contains_token_reference("xélan", "élan"));
        let _ = fs::remove_dir_all(&tmp);
    }
}

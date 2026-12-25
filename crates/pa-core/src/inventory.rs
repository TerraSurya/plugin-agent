//! Read-only project component inventory, ownership classification, and collision detection
//! (Discussion #71 Phase 1 / Issue #72).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::model::{ComponentKind, PlatformTarget, ProjectLockfile, RiskTier};
use crate::tokens::TokenEstimate;

/// Role of a scanned folder inside a multi-folder project workspace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "role", rename_all = "kebab-case")]
pub enum FolderRole {
    Primary,
    MonorepoSubfolder { rel_glob: String },
    ExternalTarget { root: PathBuf },
}

/// Ownership classification of a discovered file inside a project folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ComponentOwnership {
    /// Tracked in `.plugin-agent/lock.json` (`emitted_files`).
    ManagedTeam,
    /// Tracked in caller-supplied local overlay hashes (`.git/info/exclude` mode).
    ManagedLocalOverlay,
    /// Pre-existing native file not managed by Plugin Agent.
    NativeUnmanaged,
}

/// Single component discovered during a read-only native project scan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NativeComponentEntry {
    pub id: String,
    pub kind: ComponentKind,
    /// Target platform owning this path convention (`None` for shared root files like `AGENTS.md`).
    pub platform: Option<PlatformTarget>,
    pub folder_role: FolderRole,
    pub folder_root: PathBuf,
    /// POSIX-style path relative to `folder_root`.
    pub relative_path: String,
    pub ownership: ComponentOwnership,
    pub risk_tier: RiskTier,
    pub token_estimate: TokenEstimate,
    #[serde(default)]
    pub paths: Vec<String>,
    pub content_hash: String,
}

/// Kind of collision detected against pre-existing native project components.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum NativeCollisionKind {
    /// A desired catalog injection collides with a `NativeUnmanaged` component on the same target root.
    CatalogOverridesNative,
    /// `primary_folder` and a `MonorepoSubfolder` define conflicting native components or root instructions.
    MonorepoFolderOverlap,
}

/// Structured warning emitted when native components collide with desired injections or sibling scopes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NativeCollisionWarning {
    pub kind: NativeCollisionKind,
    pub component_id: String,
    pub target_root: PathBuf,
    pub relative_path: String,
    pub other_path: Option<String>,
    pub message: String,
}

/// Aggregated read-only inventory across a primary folder and its registered member folders.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectInventory {
    pub components: Vec<NativeComponentEntry>,
    #[serde(default)]
    pub collisions: Vec<NativeCollisionWarning>,
}

impl ProjectInventory {
    pub fn total_tokens(&self) -> usize {
        self.components
            .iter()
            .map(|c| c.token_estimate.total_tokens)
            .sum()
    }

    pub fn native_unmanaged_count(&self) -> usize {
        self.components
            .iter()
            .filter(|c| c.ownership == ComponentOwnership::NativeUnmanaged)
            .count()
    }
}

/// Resolution strategy when two distinct sources declare the same `(kind, slug)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SlugCollisionStrategy {
    /// Block sync and surface the collision until the user resolves it explicitly.
    #[default]
    FailOnCollision,
    /// Prefix colliding slugs deterministically as `<source_id>--<slug>`.
    PrefixWithSourceId,
}

/// Warning describing a slug collision across two or more distinct upstream sources.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrossSourceSlugCollision {
    pub kind: ComponentKind,
    pub slug: String,
    pub sources: Vec<String>,
    pub namespaced_slugs: Vec<(String, String)>,
    pub message: String,
}

/// Detects `(kind, slug)` collisions across distinct `source_id`s.
/// Input tuples are `(source_id, kind, slug)`.
pub fn detect_cross_source_slug_collisions(
    selections: &[(String, ComponentKind, String)],
) -> Vec<CrossSourceSlugCollision> {
    let mut grouped: BTreeMap<(ComponentKind, String), BTreeSet<String>> = BTreeMap::new();
    for (source_id, kind, slug) in selections {
        grouped
            .entry((*kind, slug.clone()))
            .or_default()
            .insert(source_id.clone());
    }

    let mut out = Vec::new();
    for ((kind, slug), sources_set) in grouped {
        if sources_set.len() < 2 {
            continue;
        }
        let sources: Vec<String> = sources_set.into_iter().collect();
        let namespaced_slugs: Vec<(String, String)> = sources
            .iter()
            .map(|src| (src.clone(), format!("{src}--{slug}")))
            .collect();
        let message = format!(
            "{kind:?} slug `{slug}` collides across sources: {}",
            sources.join(", ")
        );
        out.push(CrossSourceSlugCollision {
            kind,
            slug,
            sources,
            namespaced_slugs,
            message,
        });
    }
    out
}

/// Computes the effective emitted slug under the chosen [`SlugCollisionStrategy`].
pub fn resolve_effective_slug(
    source_id: &str,
    slug: &str,
    colliding: bool,
    strategy: SlugCollisionStrategy,
) -> String {
    if colliding && strategy == SlugCollisionStrategy::PrefixWithSourceId {
        format!("{source_id}--{slug}")
    } else {
        slug.to_string()
    }
}

/// Classifies a project-relative POSIX path against `.plugin-agent/lock.json` and overlay hashes.
pub fn classify_ownership(
    relative_path: &str,
    lockfile: Option<&ProjectLockfile>,
    overlay_hashes: Option<&BTreeMap<String, String>>,
) -> ComponentOwnership {
    if let Some(lock) = lockfile
        && lock
            .entries
            .values()
            .any(|entry| entry.emitted_files.contains_key(relative_path))
    {
        return ComponentOwnership::ManagedTeam;
    }

    if let Some(overlay) = overlay_hashes
        && overlay.contains_key(relative_path)
    {
        return ComponentOwnership::ManagedLocalOverlay;
    }

    ComponentOwnership::NativeUnmanaged
}

/// Extracts optional `paths:` globs from `---`-delimited YAML-subset frontmatter.
/// Returns an empty list if no frontmatter or `paths:` key is present.
pub fn extract_frontmatter_paths(input: &str) -> Vec<String> {
    let trimmed = input.trim_start_matches('\u{feff}');
    let mut lines = trimmed.lines();
    if !matches!(lines.next(), Some(line) if line.trim() == "---") {
        return Vec::new();
    }

    let mut in_paths = false;
    let mut out = Vec::new();
    for line in lines {
        let t = line.trim();
        if t == "---" {
            break;
        }
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        if in_paths {
            if let Some(item) = t.strip_prefix("- ") {
                let cleaned = unquote_simple(item.trim());
                if !cleaned.is_empty() {
                    out.push(cleaned);
                }
                continue;
            }
            if line.contains(':') {
                in_paths = false;
            } else {
                continue;
            }
        }
        if let Some((key, val)) = line.split_once(':')
            && key.trim() == "paths"
        {
            let v = val.trim();
            if v.is_empty() {
                in_paths = true;
            } else if v.starts_with('[') && v.ends_with(']') {
                for item in v[1..v.len() - 1].split(',') {
                    let cleaned = unquote_simple(item.trim());
                    if !cleaned.is_empty() {
                        out.push(cleaned);
                    }
                }
                break;
            } else {
                let cleaned = unquote_simple(v);
                if !cleaned.is_empty() {
                    out.push(cleaned);
                }
                break;
            }
        }
    }
    out
}

fn unquote_simple(value: &str) -> String {
    if value.len() >= 2
        && ((value.starts_with('"') && value.ends_with('"'))
            || (value.starts_with('\'') && value.ends_with('\'')))
    {
        value[1..value.len() - 1].to_string()
    } else {
        value.to_string()
    }
}

/// Detects collisions between:
/// 1. Desired catalog injections (`(target_root, component_id, relative_path)`) and `NativeUnmanaged` entries.
/// 2. `Primary` folder native components/root instructions and `MonorepoSubfolder` entries defining the same identity.
pub fn detect_native_collisions(
    components: &[NativeComponentEntry],
    desired_targets: &[(PathBuf, String, String)],
) -> Vec<NativeCollisionWarning> {
    let mut warnings = Vec::new();
    let mut seen_keys = BTreeSet::new();

    // 1. Desired catalog injection vs. NativeUnmanaged on the same target root.
    for (target_root, desired_id, desired_rel) in desired_targets {
        let norm_rel = desired_rel.replace('\\', "/");
        for comp in components {
            if comp.ownership != ComponentOwnership::NativeUnmanaged {
                continue;
            }
            if comp.folder_root != *target_root {
                continue;
            }
            let exact_path = comp.relative_path == norm_rel;
            let same_slug_same_dir = comp.id == *desired_id
                && parent_posix(&comp.relative_path) == parent_posix(&norm_rel);
            if exact_path || same_slug_same_dir {
                let dedup = (
                    "catalog".to_string(),
                    target_root.to_string_lossy().into_owned(),
                    comp.relative_path.clone(),
                    norm_rel.clone(),
                );
                if seen_keys.insert(dedup) {
                    warnings.push(NativeCollisionWarning {
                        kind: NativeCollisionKind::CatalogOverridesNative,
                        component_id: desired_id.clone(),
                        target_root: target_root.clone(),
                        relative_path: norm_rel.clone(),
                        other_path: Some(comp.relative_path.clone()),
                        message: format!(
                            "Desired component '{desired_id}' ({norm_rel}) collides with unmanaged native file '{}'.",
                            comp.relative_path
                        ),
                    });
                }
            }
        }
    }

    // 2. Primary vs. MonorepoSubfolder overlap (same id+kind or same root instruction filename).
    let primary_items: Vec<&NativeComponentEntry> = components
        .iter()
        .filter(|c| matches!(c.folder_role, FolderRole::Primary))
        .collect();

    for sub in components {
        let FolderRole::MonorepoSubfolder { rel_glob } = &sub.folder_role else {
            continue;
        };
        for prim in &primary_items {
            if prim.kind != sub.kind {
                continue;
            }
            let same_platform = prim.platform == sub.platform;
            let same_id = prim.id.eq_ignore_ascii_case(&sub.id);
            let same_rel = prim.relative_path == sub.relative_path;
            if (same_platform && same_id) || same_rel {
                let dedup = (
                    "monorepo".to_string(),
                    sub.folder_root.to_string_lossy().into_owned(),
                    prim.relative_path.clone(),
                    sub.relative_path.clone(),
                );
                if seen_keys.insert(dedup) {
                    warnings.push(NativeCollisionWarning {
                        kind: NativeCollisionKind::MonorepoFolderOverlap,
                        component_id: sub.id.clone(),
                        target_root: sub.folder_root.clone(),
                        relative_path: sub.relative_path.clone(),
                        other_path: Some(prim.relative_path.clone()),
                        message: format!(
                            "Subfolder ({rel_glob}) '{}' overlaps with primary '{}'.",
                            sub.relative_path, prim.relative_path
                        ),
                    });
                }
            }
        }
    }

    warnings
}

fn parent_posix(rel: &str) -> &str {
    Path::new(rel)
        .parent()
        .and_then(|p| p.to_str())
        .unwrap_or("")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::LockEntry;

    fn sample_entry(
        id: &str,
        kind: ComponentKind,
        platform: Option<PlatformTarget>,
        role: FolderRole,
        root: &str,
        rel: &str,
        ownership: ComponentOwnership,
    ) -> NativeComponentEntry {
        NativeComponentEntry {
            id: id.into(),
            kind,
            platform,
            folder_role: role,
            folder_root: PathBuf::from(root),
            relative_path: rel.into(),
            ownership,
            risk_tier: RiskTier::Tier0Declarative,
            token_estimate: TokenEstimate {
                tier1_metadata_tokens: 10,
                tier2_body_tokens: 40,
                tier3_references_tokens: 0,
                body_lines: 5,
                total_tokens: 50,
            },
            paths: Vec::new(),
            content_hash: "abc".into(),
        }
    }

    #[test]
    fn classifies_team_overlay_and_unmanaged_ownership() {
        let mut lock = ProjectLockfile {
            schema_version: 1,
            entries: BTreeMap::new(),
        };
        let mut emitted = BTreeMap::new();
        emitted.insert(".agents/skills/team-skill/SKILL.md".into(), "h1".into());
        lock.entries.insert(
            "team-skill".into(),
            LockEntry {
                component_id: "team-skill".into(),
                source_id: "local".into(),
                source_url: "plugins".into(),
                commit_sha: None,
                content_hash: "h1".into(),
                risk_tier: RiskTier::Tier0Declarative,
                emitted_files: emitted,
                owned_config_keys: Default::default(),
                origin: None,
            },
        );

        let mut overlay = BTreeMap::new();
        overlay.insert(".agents/skills/local-skill/SKILL.md".into(), "h2".into());

        assert_eq!(
            classify_ownership(
                ".agents/skills/team-skill/SKILL.md",
                Some(&lock),
                Some(&overlay)
            ),
            ComponentOwnership::ManagedTeam
        );
        assert_eq!(
            classify_ownership(
                ".agents/skills/local-skill/SKILL.md",
                Some(&lock),
                Some(&overlay)
            ),
            ComponentOwnership::ManagedLocalOverlay
        );
        assert_eq!(
            classify_ownership(
                ".agents/skills/native-skill/SKILL.md",
                Some(&lock),
                Some(&overlay)
            ),
            ComponentOwnership::NativeUnmanaged
        );
    }

    #[test]
    fn extracts_yaml_frontmatter_paths_block_and_inline() {
        let block = "---\nname: rule-a\npaths:\n  - \"src/**\"\n  - 'crates/**'\n---\nBody\n";
        assert_eq!(
            extract_frontmatter_paths(block),
            vec!["src/**".to_string(), "crates/**".to_string()]
        );

        let inline = "---\npaths: [\"docs/**\", \"*.md\"]\n---\nBody\n";
        assert_eq!(
            extract_frontmatter_paths(inline),
            vec!["docs/**".to_string(), "*.md".to_string()]
        );

        assert!(extract_frontmatter_paths("# Plain markdown without frontmatter\n").is_empty());
    }

    #[test]
    fn detects_catalog_and_monorepo_collisions() {
        let components = vec![
            sample_entry(
                "review",
                ComponentKind::Skill,
                Some(PlatformTarget::Antigravity),
                FolderRole::Primary,
                "/repo",
                ".agents/skills/review/SKILL.md",
                ComponentOwnership::NativeUnmanaged,
            ),
            sample_entry(
                "AGENTS.md",
                ComponentKind::Rule,
                None,
                FolderRole::Primary,
                "/repo",
                "AGENTS.md",
                ComponentOwnership::NativeUnmanaged,
            ),
            sample_entry(
                "AGENTS.md",
                ComponentKind::Rule,
                None,
                FolderRole::MonorepoSubfolder {
                    rel_glob: "services/api/**".into(),
                },
                "/repo/services/api",
                "AGENTS.md",
                ComponentOwnership::NativeUnmanaged,
            ),
        ];

        let desired = vec![(
            PathBuf::from("/repo"),
            "review".to_string(),
            ".agents/skills/review/SKILL.md".to_string(),
        )];

        let warnings = detect_native_collisions(&components, &desired);
        assert_eq!(warnings.len(), 2);
        assert!(
            warnings
                .iter()
                .any(|w| w.kind == NativeCollisionKind::CatalogOverridesNative)
        );
        assert!(
            warnings
                .iter()
                .any(|w| w.kind == NativeCollisionKind::MonorepoFolderOverlap)
        );
    }

    #[test]
    fn detects_cross_source_slug_collisions_and_namespaces_deterministically() {
        let selections = vec![
            (
                "ecc".to_string(),
                ComponentKind::Skill,
                "review".to_string(),
            ),
            (
                "team".to_string(),
                ComponentKind::Skill,
                "review".to_string(),
            ),
            // Same slug, different kind -> no collision
            ("ecc".to_string(), ComponentKind::Rule, "review".to_string()),
            // Same source duplicate -> no collision
            (
                "ecc".to_string(),
                ComponentKind::Skill,
                "unique-a".to_string(),
            ),
            (
                "ecc".to_string(),
                ComponentKind::Skill,
                "unique-a".to_string(),
            ),
            // Hooks colliding across two sources
            (
                "alpha".to_string(),
                ComponentKind::Hook,
                "pre-check".to_string(),
            ),
            (
                "beta".to_string(),
                ComponentKind::Hook,
                "pre-check".to_string(),
            ),
        ];

        let collisions = detect_cross_source_slug_collisions(&selections);
        assert_eq!(collisions.len(), 2);

        let skill_col = collisions
            .iter()
            .find(|c| c.kind == ComponentKind::Skill && c.slug == "review")
            .expect("skill collision");
        assert_eq!(skill_col.sources, vec!["ecc", "team"]);
        assert_eq!(
            skill_col.namespaced_slugs,
            vec![
                ("ecc".into(), "ecc--review".into()),
                ("team".into(), "team--review".into()),
            ]
        );

        assert_eq!(
            resolve_effective_slug(
                "ecc",
                "review",
                true,
                SlugCollisionStrategy::FailOnCollision
            ),
            "review"
        );
        assert_eq!(
            resolve_effective_slug(
                "ecc",
                "review",
                true,
                SlugCollisionStrategy::PrefixWithSourceId
            ),
            "ecc--review"
        );
        assert_eq!(
            resolve_effective_slug(
                "ecc",
                "unique-a",
                false,
                SlugCollisionStrategy::PrefixWithSourceId
            ),
            "unique-a"
        );
    }
}

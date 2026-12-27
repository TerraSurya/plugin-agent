mod batch;
use batch::FileBatch;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{CoreError, CoreResult};
use crate::frontmatter::{
    format_yaml_double_quoted, format_yaml_scalar, split_frontmatter_optional, strip_top_level_key,
};
use crate::fs_guard::{atomic_write_bytes, normalize_lexical, validate_relative_path};
use crate::merge::{DesiredConfigPatch, infer_config_format, parse_toml_path, prepare_config_file};
use crate::model::{
    ComponentOrigin, ComponentSelection, InjectionMode, LockEntry, OwnedKeyEntry, ProjectLockfile,
    ProjectManifest, RiskTier, UpstreamSpec,
};
use crate::sync::{PlannedFileChange, SyncActionKind, SyncPlan, plan_file_sync, sha256_hex};

pub const MANIFEST_REL_PATH: &str = ".plugin-agent/manifest.toml";
pub const LOCKFILE_REL_PATH: &str = ".plugin-agent/lock.json";
const EXCLUDE_BEGIN: &str = "# BEGIN plugin-agent local overlay (managed)";
const EXCLUDE_END: &str = "# END plugin-agent local overlay";
const OVERLAY_KEY_SEP: char = '\0';

/// Encodes a `(target_rel_path, key_path)` config-key overlay entry using a NUL
/// delimiter that cannot appear in filesystem paths (eliminates `#` collisions).
pub fn encode_overlay_config_key(rel_path: &str, key_path: &str) -> String {
    format!("{rel_path}{OVERLAY_KEY_SEP}{key_path}")
}

/// Decodes a config-key overlay entry into `(target_rel_path, key_path)`.
/// Supports the canonical `\0` delimiter and falls back to legacy `#` only for
/// syntactically valid `.json#/pointer` or `.toml#dotted.key` entries so file
/// paths containing `#` (e.g. `.agents/skills/c#/SKILL.md`) are never misclassified.
pub fn decode_overlay_config_key(entry: &str) -> Option<(&str, &str)> {
    if let Some(pair) = entry.split_once(OVERLAY_KEY_SEP) {
        return Some(pair);
    }
    if let Some((rel, key_path)) = entry.split_once('#') {
        let lower = rel.to_ascii_lowercase();
        let is_json = lower.ends_with(".json") && key_path.starts_with('/');
        let is_toml = lower.ends_with(".toml") && parse_toml_path(key_path).is_ok();
        if is_json || is_toml {
            return Some((rel, key_path));
        }
    }
    None
}

/// A single resolved file ready to be injected into a project's primary folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesiredInjection {
    pub component_id: String,
    pub source_id: String,
    pub source_url: String,
    pub commit_sha: Option<String>,
    pub risk_tier: RiskTier,
    pub mode: InjectionMode,
    /// Relative path inside `primary_folder` (POSIX-style, e.g. `.agents/skills/foo/SKILL.md`).
    pub target_rel_path: String,
    /// File bytes to emit (UTF-8 text for `SKILL.md`, rules, agents, etc.).
    pub content: Vec<u8>,
    /// Optional `paths:` glob scopes injected into `SKILL.md` frontmatter.
    #[serde(default)]
    pub scope_paths: Vec<String>,
}

impl DesiredInjection {
    /// Returns the final bytes that will be written to disk, injecting `paths:` for `.md`
    /// or `globs:` for Cursor `.mdc` rules into frontmatter when `scope_paths` is non-empty.
    pub fn rendered_bytes(&self) -> Vec<u8> {
        if self.scope_paths.is_empty() {
            return self.content.clone();
        }
        if self.target_rel_path.ends_with(".mdc") {
            return match std::str::from_utf8(&self.content) {
                Ok(text) => inject_cursor_mdc_globs(text, &self.scope_paths).into_bytes(),
                Err(_) => self.content.clone(),
            };
        }
        if self.target_rel_path.ends_with(".md") {
            return match std::str::from_utf8(&self.content) {
                Ok(text) => inject_paths_frontmatter(text, &self.scope_paths).into_bytes(),
                Err(_) => self.content.clone(),
            };
        }
        self.content.clone()
    }
}

/// Result returned after planning or applying a project injection sync.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InjectionReport {
    pub dry_run: bool,
    pub plan: SyncPlan,
    pub written_files: Vec<String>,
    pub removed_files: Vec<String>,
    pub skipped_conflicts: Vec<String>,
    pub excluded_overlay_paths: Vec<String>,
    pub updated_lockfile: ProjectLockfile,
}

impl InjectionReport {
    /// Whole-file ownership for this target after a successful overlay sync.
    /// The plan contains the hashes of the actual scoped bytes for this target.
    /// Config keys are handled separately by the key-level merge.
    pub fn overlay_file_hashes(&self, desired: &[DesiredInjection]) -> BTreeMap<String, String> {
        let paths: BTreeSet<_> = desired
            .iter()
            .filter(|item| item.mode == InjectionMode::LocalOverlay)
            .map(|item| item.target_rel_path.as_str())
            .collect();
        self.plan
            .changes
            .iter()
            .filter(|change| paths.contains(change.relative_path.as_str()))
            .filter_map(|change| {
                let hash = match change.action {
                    SyncActionKind::Create | SyncActionKind::Update => change.desired_hash.as_ref(),
                    SyncActionKind::Unchanged if change.previous_hash.is_some() => {
                        change.desired_hash.as_ref()
                    }
                    // Matching user files stay unmanaged. The caller retains any
                    // existing overlay record for conflicts, including failed removals.
                    _ => None,
                }?;
                Some((change.relative_path.clone(), hash.clone()))
            })
            .collect()
    }
}

/// Option B2 hybrid classification of a member folder relative to `primary_folder`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum MemberFolderKind {
    /// Directory strictly inside `primary_folder`; scoped via `paths:` frontmatter globs.
    MonorepoSubfolder { rel_glob: String },
    /// Sibling or external directory synced as its own independent target.
    ExternalTarget { root: PathBuf, is_git_repo: bool },
}

/// Per-target sync outcome produced by [`apply_multi_target_injection`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TargetSyncResult {
    pub target_root: PathBuf,
    pub is_primary: bool,
    pub effective_scopes: Vec<String>,
    pub report: InjectionReport,
}

/// Aggregated sync outcome across `primary_folder` and all external member targets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MultiTargetInjectionReport {
    pub dry_run: bool,
    pub targets: Vec<TargetSyncResult>,
}

fn resolve_for_comparison(primary: &Path, member: &Path) -> (PathBuf, PathBuf) {
    if let (Ok(canon_primary), Ok(canon_member)) =
        (fs::canonicalize(primary), fs::canonicalize(member))
    {
        return (canon_primary, canon_member);
    }
    (normalize_lexical(primary), normalize_lexical(member))
}

fn path_to_posix(path: &Path) -> String {
    path.components()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

fn dedup_trimmed_scopes(scopes: &[String], extra: &[String]) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for raw in scopes.iter().chain(extra.iter()) {
        let trimmed = raw.trim();
        if !trimmed.is_empty() && seen.insert(trimmed.to_string()) {
            out.push(trimmed.to_string());
        }
    }
    out
}

/// Classifies member folders as either [`MemberFolderKind::MonorepoSubfolder`] (emitting a
/// POSIX `<rel>/**` scope glob) or [`MemberFolderKind::ExternalTarget`].
///
/// Empty paths, paths resolving to `primary_folder`, and duplicates are skipped while
/// preserving first-seen order. Prefers `fs::canonicalize` when both `primary_folder` and
/// a member exist on disk, falling back to lexical normalization otherwise.
pub fn classify_member_folders(
    primary_folder: &Path,
    member_folders: &[PathBuf],
) -> Vec<(PathBuf, MemberFolderKind)> {
    let mut out = Vec::new();
    let mut seen_resolved = BTreeSet::new();

    for member in member_folders {
        if member.as_os_str().is_empty() {
            continue;
        }
        let (resolved_primary, resolved_member) = resolve_for_comparison(primary_folder, member);
        if resolved_member == resolved_primary {
            continue;
        }
        if !seen_resolved.insert(resolved_member.clone()) {
            continue;
        }

        if let Ok(rel) = resolved_member.strip_prefix(&resolved_primary) {
            let rel_posix = path_to_posix(rel);
            if !rel_posix.is_empty() {
                out.push((
                    member.to_path_buf(),
                    MemberFolderKind::MonorepoSubfolder {
                        rel_glob: format!("{rel_posix}/**"),
                    },
                ));
                continue;
            }
        }

        out.push((
            member.to_path_buf(),
            MemberFolderKind::ExternalTarget {
                root: member.to_path_buf(),
                is_git_repo: member.join(".git").exists(),
            },
        ));
    }

    out
}

/// Builds a schema-v1 [`ProjectManifest`].
pub fn build_project_manifest(
    token_budget: Option<usize>,
    upstreams: Vec<UpstreamSpec>,
    components: Vec<ComponentSelection>,
) -> ProjectManifest {
    ProjectManifest {
        schema_version: 1,
        token_budget,
        upstreams,
        components,
    }
}

/// Applies (or previews when `dry_run = true`) a hybrid multi-folder sync across
/// `primary_folder` and any external sibling member folders.
///
/// - Monorepo subfolders fold their `<rel>/**` globs into `primary_folder`'s effective scopes.
/// - External sibling targets receive only `explicit_scopes` (monorepo globs do not leak).
/// - `overlay_hashes_by_target` is keyed by `target_root.to_string_lossy().as_ref()` (with a
///   lexically normalized path string fallback).
/// - When `!dry_run`, updates `lock.json` (and `manifest.toml` when `manifest_template` is
///   provided) for each target that has desired `TeamCommitted` entries or previously had any.
pub fn apply_multi_target_injection(
    primary_folder: &Path,
    member_folders: &[PathBuf],
    explicit_scopes: &[String],
    base_desired: &[DesiredInjection],
    overlay_hashes_by_target: &BTreeMap<String, BTreeMap<String, String>>,
    manifest_template: Option<&ProjectManifest>,
    dry_run: bool,
) -> CoreResult<MultiTargetInjectionReport> {
    apply_multi_target_injection_with_patches(
        primary_folder,
        member_folders,
        explicit_scopes,
        base_desired,
        &[],
        overlay_hashes_by_target,
        manifest_template,
        dry_run,
    )
}

/// Applies (or previews when `dry_run = true`) a hybrid multi-folder sync across
/// `primary_folder` and external sibling targets, including key-level config patches.
#[allow(clippy::too_many_arguments)]
pub fn apply_multi_target_injection_with_patches(
    primary_folder: &Path,
    member_folders: &[PathBuf],
    explicit_scopes: &[String],
    base_desired: &[DesiredInjection],
    base_patches: &[DesiredConfigPatch],
    overlay_hashes_by_target: &BTreeMap<String, BTreeMap<String, String>>,
    manifest_template: Option<&ProjectManifest>,
    dry_run: bool,
) -> CoreResult<MultiTargetInjectionReport> {
    prepare_multi_target_injection(
        primary_folder,
        member_folders,
        explicit_scopes,
        base_desired,
        base_patches,
        overlay_hashes_by_target,
        manifest_template,
        dry_run,
    )?
    .commit_with(|_| Ok(()))
}

/// All targets have been planned, but no files have been changed yet.
#[must_use]
pub struct PreparedMultiTargetInjection {
    batch: FileBatch,
    report: MultiTargetInjectionReport,
    overlay_hashes: BTreeMap<String, BTreeMap<String, String>>,
}

impl PreparedMultiTargetInjection {
    /// Per-target ownership used to stage Git exclusions. Persist only on commit.
    pub fn overlay_hashes(&self) -> &BTreeMap<String, BTreeMap<String, String>> {
        &self.overlay_hashes
    }

    /// Keep the undo records through the caller's final atomic settings save.
    /// The callback must leave its own state unchanged on error. Previews skip it.
    pub fn commit_with(
        self,
        save: impl FnOnce(&MultiTargetInjectionReport) -> CoreResult<()>,
    ) -> CoreResult<MultiTargetInjectionReport> {
        if !self.report.dry_run {
            self.batch.commit(|| save(&self.report))?;
        }
        Ok(self.report)
    }
}

/// Validate all targets and stage their changes in memory for a single sync.
#[allow(clippy::too_many_arguments)]
pub fn prepare_multi_target_injection(
    primary_folder: &Path,
    member_folders: &[PathBuf],
    explicit_scopes: &[String],
    base_desired: &[DesiredInjection],
    base_patches: &[DesiredConfigPatch],
    overlay_hashes_by_target: &BTreeMap<String, BTreeMap<String, String>>,
    manifest_template: Option<&ProjectManifest>,
    dry_run: bool,
) -> CoreResult<PreparedMultiTargetInjection> {
    let classified = classify_member_folders(primary_folder, member_folders);

    let mut monorepo_globs = Vec::new();
    let mut external_targets = Vec::new();
    for (_raw, kind) in classified {
        match kind {
            MemberFolderKind::MonorepoSubfolder { rel_glob } => monorepo_globs.push(rel_glob),
            MemberFolderKind::ExternalTarget { root, .. } => external_targets.push(root),
        }
    }

    let primary_scopes = dedup_trimmed_scopes(explicit_scopes, &monorepo_globs);
    let external_scopes = dedup_trimmed_scopes(explicit_scopes, &[]);

    let mut target_specs = Vec::with_capacity(1 + external_targets.len());
    target_specs.push((primary_folder.to_path_buf(), true, primary_scopes));
    for root in external_targets {
        target_specs.push((root, false, external_scopes.clone()));
    }

    let empty_overlay = BTreeMap::new();
    let mut overlay_hashes = BTreeMap::new();
    let mut targets = Vec::with_capacity(target_specs.len());
    let mut batch = FileBatch::default();

    for (target_root, is_primary, effective_scopes) in target_specs {
        let target_desired: Vec<DesiredInjection> = base_desired
            .iter()
            .cloned()
            .map(|mut item| {
                item.scope_paths = effective_scopes.clone();
                item
            })
            .collect();

        let prev_lock = load_lockfile(&target_root)?;
        let target_key = target_root.to_string_lossy();
        let norm_key = normalize_lexical(&target_root);
        let norm_key_str = norm_key.to_string_lossy();
        let prev_overlay = overlay_hashes_by_target
            .get(target_key.as_ref())
            .or_else(|| overlay_hashes_by_target.get(norm_key_str.as_ref()))
            .unwrap_or(&empty_overlay);

        let mut next_overlay = BTreeMap::new();
        let report = stage_project_injection(
            &target_root,
            &prev_lock,
            prev_overlay,
            &target_desired,
            base_patches,
            dry_run,
            &mut batch,
            &mut next_overlay,
        )?;
        if !next_overlay.is_empty() {
            overlay_hashes.insert(target_key.into_owned(), next_overlay);
        }

        let has_team_desired = target_desired
            .iter()
            .any(|d| d.mode == InjectionMode::TeamCommitted)
            || base_patches
                .iter()
                .any(|p| p.mode == InjectionMode::TeamCommitted);
        let had_team_prev = !prev_lock.entries.is_empty();
        if has_team_desired || had_team_prev {
            let lock_path = validate_relative_path(&target_root, LOCKFILE_REL_PATH)?;
            batch.stage(
                lock_path,
                Some(serde_json::to_vec_pretty(&report.updated_lockfile)?),
            )?;
            if let Some(tmpl) = manifest_template {
                let team_components: Vec<ComponentSelection> = tmpl
                    .components
                    .iter()
                    .filter(|c| c.mode == InjectionMode::TeamCommitted)
                    .cloned()
                    .map(|mut c| {
                        c.paths = effective_scopes.clone();
                        c
                    })
                    .collect();
                let referenced_sources: BTreeSet<&str> = team_components
                    .iter()
                    .map(|c| c.source_id.as_str())
                    .collect();
                let referenced_upstreams: Vec<UpstreamSpec> = tmpl
                    .upstreams
                    .iter()
                    .filter(|u| referenced_sources.contains(u.id.as_str()))
                    .cloned()
                    .collect();
                let per_target_manifest = build_project_manifest(
                    tmpl.token_budget,
                    referenced_upstreams,
                    team_components,
                );
                let manifest_path = validate_relative_path(&target_root, MANIFEST_REL_PATH)?;
                batch.stage(manifest_path, Some(manifest_bytes(&per_target_manifest)?))?;
            }
        }

        targets.push(TargetSyncResult {
            target_root,
            is_primary,
            effective_scopes,
            report,
        });
    }

    Ok(PreparedMultiTargetInjection {
        batch,
        overlay_hashes,
        report: MultiTargetInjectionReport { dry_run, targets },
    })
}

/// Inserts or updates a `paths:` block inside YAML frontmatter so member-folder
/// skills stay scoped to the intended subfolder glob(s).
pub fn inject_paths_frontmatter(markdown: &str, scope_paths: &[String]) -> String {
    if scope_paths.is_empty() {
        return markdown.to_string();
    }
    let Some(split) = split_frontmatter_optional(markdown) else {
        return markdown.to_string();
    };

    let mut kept = strip_top_level_key(&split.frontmatter_lines, "paths");
    kept.push("paths:".to_string());
    for glob in scope_paths {
        kept.push(format!("  - {}", format_yaml_double_quoted(glob)));
    }

    let mut out = String::new();
    out.push_str("---\n");
    for line in kept {
        out.push_str(&line);
        out.push('\n');
    }
    out.push_str("---\n");
    if !split.body_lines.is_empty() {
        out.push_str(&split.body_lines.join("\n"));
        out.push('\n');
    }
    out
}

/// Inserts or updates a `globs:` frontmatter field for Cursor `.mdc` rules while preserving
/// existing frontmatter keys such as `description` and `alwaysApply`.
pub fn inject_cursor_mdc_globs(markdown: &str, scope_paths: &[String]) -> String {
    if scope_paths.is_empty() {
        return markdown.to_string();
    }
    let globs_line = format!("globs: {}", format_yaml_scalar(&scope_paths.join(", ")));

    let Some(split) = split_frontmatter_optional(markdown) else {
        let trimmed = markdown.trim_start_matches('\u{feff}');
        if trimmed.lines().next().map(str::trim) == Some("---") {
            return markdown.to_string();
        }
        let mut out = String::new();
        out.push_str("---\n");
        out.push_str(&globs_line);
        out.push_str("\n---\n");
        out.push_str(trimmed);
        if !trimmed.is_empty() && !trimmed.ends_with('\n') {
            out.push('\n');
        }
        return out;
    };

    let mut kept = strip_top_level_key(&split.frontmatter_lines, "globs");
    kept.push(globs_line);

    let mut out = String::new();
    out.push_str("---\n");
    for line in kept {
        out.push_str(&line);
        out.push('\n');
    }
    out.push_str("---\n");
    if !split.body_lines.is_empty() {
        out.push_str(&split.body_lines.join("\n"));
        out.push('\n');
    }
    out
}

fn get_or_insert_prev_lock_entry<'a>(
    next_entries: &'a mut BTreeMap<String, LockEntry>,
    prev_entry: &LockEntry,
    fallback_hash: String,
) -> &'a mut LockEntry {
    next_entries
        .entry(prev_entry.component_id.clone())
        .or_insert_with(|| LockEntry {
            component_id: prev_entry.component_id.clone(),
            source_id: prev_entry.source_id.clone(),
            source_url: prev_entry.source_url.clone(),
            commit_sha: prev_entry.commit_sha.clone(),
            content_hash: fallback_hash,
            risk_tier: prev_entry.risk_tier,
            emitted_files: BTreeMap::new(),
            owned_config_keys: BTreeMap::new(),
            origin: prev_entry.origin.clone(),
        })
}

fn get_or_insert_desired_lock_entry<'a>(
    next_entries: &'a mut BTreeMap<String, LockEntry>,
    component_id: &str,
    source_id: &str,
    source_url: &str,
    commit_sha: Option<String>,
    content_hash: String,
    risk_tier: RiskTier,
) -> &'a mut LockEntry {
    next_entries
        .entry(component_id.to_string())
        .or_insert_with(|| LockEntry {
            component_id: component_id.to_string(),
            source_id: source_id.to_string(),
            source_url: source_url.to_string(),
            commit_sha: commit_sha.clone(),
            content_hash,
            risk_tier,
            emitted_files: BTreeMap::new(),
            owned_config_keys: BTreeMap::new(),
            origin: Some(ComponentOrigin::PinnedUpstream {
                source_id: source_id.to_string(),
                plugin_id: None,
                commit_sha,
            }),
        })
}

/// Computes a conflict-aware [`SyncPlan`] against files currently on disk in `primary_folder`.
pub fn plan_project_injection(
    primary_folder: &Path,
    locked_hashes: &BTreeMap<String, String>,
    desired: &[DesiredInjection],
) -> CoreResult<SyncPlan> {
    let mut desired_hashes = BTreeMap::new();
    let mut candidate_paths = BTreeSet::new();

    for item in desired {
        validate_relative_path(primary_folder, &item.target_rel_path)?;
        let bytes = item.rendered_bytes();
        desired_hashes.insert(item.target_rel_path.clone(), sha256_hex(&bytes));
        candidate_paths.insert(item.target_rel_path.clone());
    }
    for rel in locked_hashes.keys() {
        validate_relative_path(primary_folder, rel)?;
        candidate_paths.insert(rel.clone());
    }

    let mut disk_hashes = BTreeMap::new();
    for rel in candidate_paths {
        let full = validate_relative_path(primary_folder, &rel)?;
        if let Ok(meta) = fs::symlink_metadata(&full)
            && meta.file_type().is_file()
        {
            let bytes = fs::read(&full).map_err(|source| CoreError::Io { path: full, source })?;
            disk_hashes.insert(rel, sha256_hex(&bytes));
        }
    }

    Ok(plan_file_sync(locked_hashes, &disk_hashes, &desired_hashes))
}

/// Applies (or previews when `dry_run = true`) an idempotent multi-folder skill injection.
///
/// - Protects locally edited files (`ConflictLocalModified` is skipped, never clobbered).
/// - Registers `LocalOverlay` entries inside `.git/info/exclude` without touching `.gitignore`.
/// - Updates `ProjectLockfile` with `TeamCommitted` entries only.
pub fn apply_project_injection(
    primary_folder: &Path,
    previous_lock: &ProjectLockfile,
    previous_overlay_hashes: &BTreeMap<String, String>,
    desired: &[DesiredInjection],
    dry_run: bool,
) -> CoreResult<InjectionReport> {
    apply_project_injection_with_patches(
        primary_folder,
        previous_lock,
        previous_overlay_hashes,
        desired,
        &[],
        dry_run,
    )
}

/// Applies (or previews when `dry_run = true`) whole-file injections alongside key-level
/// JSON/TOML configuration patches.
pub fn apply_project_injection_with_patches(
    primary_folder: &Path,
    previous_lock: &ProjectLockfile,
    previous_overlay_hashes: &BTreeMap<String, String>,
    desired: &[DesiredInjection],
    desired_patches: &[DesiredConfigPatch],
    dry_run: bool,
) -> CoreResult<InjectionReport> {
    let (report, _) = apply_scoped_project_injection(
        primary_folder,
        previous_lock,
        previous_overlay_hashes,
        BTreeMap::new(),
        desired,
        desired_patches,
        dry_run,
    )?;
    Ok(report)
}

/// Apply only the selected scope, retaining unrelated overlay ownership without
/// scheduling it for removal. The returned hashes and Git exclusions agree.
pub fn apply_scoped_project_injection(
    primary_folder: &Path,
    previous_lock: &ProjectLockfile,
    previous_overlay_hashes: &BTreeMap<String, String>,
    mut retained_overlay: BTreeMap<String, String>,
    desired: &[DesiredInjection],
    desired_patches: &[DesiredConfigPatch],
    dry_run: bool,
) -> CoreResult<(InjectionReport, BTreeMap<String, String>)> {
    let mut batch = FileBatch::default();
    let report = stage_project_injection(
        primary_folder,
        previous_lock,
        previous_overlay_hashes,
        desired,
        desired_patches,
        dry_run,
        &mut batch,
        &mut retained_overlay,
    )?;
    if !dry_run {
        batch.commit(|| Ok(()))?;
    }
    Ok((report, retained_overlay))
}

#[allow(clippy::too_many_arguments)]
fn stage_project_injection(
    primary_folder: &Path,
    previous_lock: &ProjectLockfile,
    previous_overlay_hashes: &BTreeMap<String, String>,
    desired: &[DesiredInjection],
    desired_patches: &[DesiredConfigPatch],
    dry_run: bool,
    batch: &mut FileBatch,
    next_overlay: &mut BTreeMap<String, String>,
) -> CoreResult<InjectionReport> {
    // Reject duplicate whole-file target paths with conflicting payload/ownership.
    let mut desired_by_path: BTreeMap<&str, &DesiredInjection> = BTreeMap::new();
    for item in desired {
        validate_relative_path(primary_folder, &item.target_rel_path)?;
        if let Some(prev) = desired_by_path.get(item.target_rel_path.as_str()) {
            let same = prev.component_id == item.component_id
                && prev.mode == item.mode
                && prev.rendered_bytes() == item.rendered_bytes();
            if !same {
                return Err(CoreError::ConfigMerge {
                    path: primary_folder.join(&item.target_rel_path),
                    message: format!(
                        "conflicting duplicate desired injections for `{}` ({} vs {})",
                        item.target_rel_path, prev.component_id, item.component_id
                    ),
                });
            }
        } else {
            desired_by_path.insert(item.target_rel_path.as_str(), item);
        }
    }

    // Validate patch paths and reject overlap with whole-file desired injections.
    for patch in desired_patches {
        validate_relative_path(primary_folder, &patch.target_rel_path)?;
        if desired_by_path.contains_key(patch.target_rel_path.as_str()) {
            return Err(CoreError::ConfigMerge {
                path: primary_folder.join(&patch.target_rel_path),
                message: format!(
                    "target `{}` cannot be targeted by both whole-file injection and config patch",
                    patch.target_rel_path
                ),
            });
        }
    }

    let mut combined_locked = BTreeMap::new();
    for entry in previous_lock.entries.values() {
        for (rel, hash) in &entry.emitted_files {
            validate_relative_path(primary_folder, rel)?;
            combined_locked.insert(rel.clone(), hash.clone());
        }
    }
    for (key, hash) in previous_overlay_hashes {
        if decode_overlay_config_key(key).is_none() {
            validate_relative_path(primary_folder, key)?;
            combined_locked.insert(key.clone(), hash.clone());
        }
    }

    let mut plan = plan_project_injection(primary_folder, &combined_locked, desired)?;

    let mut written_files = Vec::new();
    let mut removed_files = Vec::new();
    let mut skipped_conflicts = Vec::new();

    for change in &plan.changes {
        let full = validate_relative_path(primary_folder, &change.relative_path)?;
        match change.action {
            SyncActionKind::Create | SyncActionKind::Update => {
                if let Some(item) = desired_by_path.get(change.relative_path.as_str()) {
                    batch.stage(full, Some(item.rendered_bytes()))?;
                    written_files.push(change.relative_path.clone());
                }
            }
            SyncActionKind::Remove => {
                batch.stage(full, None)?;
                removed_files.push(change.relative_path.clone());
            }
            SyncActionKind::ConflictLocalModified => {
                if let Some(hash) = previous_overlay_hashes.get(&change.relative_path) {
                    next_overlay.insert(change.relative_path.clone(), hash.clone());
                }
                skipped_conflicts.push(change.relative_path.clone());
            }
            SyncActionKind::Unchanged => {}
        }
    }

    // Read previously managed `.git/info/exclude` entries before applying config merges.
    let prev_managed_excludes = read_managed_git_info_excludes(primary_folder);

    // Aggregate config patches and previous key-level ownership per target config file.
    let mut patches_by_file: BTreeMap<String, Vec<&DesiredConfigPatch>> = BTreeMap::new();
    for patch in desired_patches {
        patches_by_file
            .entry(patch.target_rel_path.clone())
            .or_default()
            .push(patch);
    }

    let mut prev_team_keys_by_file: BTreeMap<String, BTreeMap<String, (&LockEntry, String)>> =
        BTreeMap::new();
    for entry in previous_lock.entries.values() {
        for (rel, keys) in &entry.owned_config_keys {
            let file_map = prev_team_keys_by_file.entry(rel.clone()).or_default();
            for owned in keys {
                file_map.insert(owned.key_path.clone(), (entry, owned.value_hash.clone()));
            }
        }
    }

    let mut prev_overlay_keys_by_file: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
    for (compound, hash) in previous_overlay_hashes {
        if let Some((rel, key_path)) = decode_overlay_config_key(compound) {
            prev_overlay_keys_by_file
                .entry(rel.to_string())
                .or_default()
                .insert(key_path.to_string(), hash.clone());
        }
    }

    let mut all_config_files = BTreeSet::new();
    all_config_files.extend(patches_by_file.keys().cloned());
    all_config_files.extend(prev_team_keys_by_file.keys().cloned());
    all_config_files.extend(prev_overlay_keys_by_file.keys().cloned());

    let mut created_config_files = BTreeSet::new();
    let mut merge_results = BTreeMap::new();

    for rel in all_config_files {
        let full_cfg = validate_relative_path(primary_folder, &rel)?;

        let file_patches = patches_by_file.get(&rel).map(Vec::as_slice).unwrap_or(&[]);
        let format = file_patches
            .first()
            .map(|p| p.format)
            .unwrap_or_else(|| infer_config_format(&rel));

        let mut prev_owned_map: BTreeMap<String, String> = BTreeMap::new();
        if let Some(team_keys) = prev_team_keys_by_file.get(&rel) {
            for (k, (_, h)) in team_keys {
                prev_owned_map.insert(k.clone(), h.clone());
            }
        }
        if let Some(overlay_keys) = prev_overlay_keys_by_file.get(&rel) {
            for (k, h) in overlay_keys {
                prev_owned_map.entry(k.clone()).or_insert_with(|| h.clone());
            }
        }
        let prev_owned: Vec<OwnedKeyEntry> = prev_owned_map
            .into_iter()
            .map(|(key_path, value_hash)| OwnedKeyEntry {
                key_path,
                value_hash,
            })
            .collect();

        let (res, output) =
            prepare_config_file(primary_folder, &rel, format, &prev_owned, file_patches)?;
        if let Some(bytes) = output {
            if !full_cfg.exists() {
                created_config_files.insert(rel.clone());
            }
            batch.stage(full_cfg, Some(bytes))?;
            written_files.push(rel.clone());
        }

        // A conflicted update or removal keeps the old owner and hash, even
        // when this sync no longer requests the key or changes its mode.
        let local_keys: BTreeSet<_> = file_patches
            .iter()
            .filter(|patch| patch.mode == InjectionMode::LocalOverlay)
            .flat_map(|patch| patch.patches.iter().map(|key| key.key_path.as_str()))
            .collect();
        for ch in &res.changes {
            let hash = if ch.action == SyncActionKind::ConflictLocalModified {
                prev_overlay_keys_by_file
                    .get(&rel)
                    .and_then(|keys| keys.get(&ch.key_path))
            } else if local_keys.contains(ch.key_path.as_str()) {
                ch.desired_hash.as_ref()
            } else {
                None
            };
            if let Some(hash) = hash {
                next_overlay.insert(encode_overlay_config_key(&rel, &ch.key_path), hash.clone());
            }
            plan.changes.push(PlannedFileChange {
                relative_path: format!("{rel}#{}", ch.key_path),
                action: ch.action.clone(),
                previous_hash: ch.previous_hash.clone(),
                desired_hash: ch.desired_hash.clone(),
                current_disk_hash: ch.current_disk_hash.clone(),
            });
        }
        for conflict_key in &res.skipped_conflicts {
            skipped_conflicts.push(format!("{rel}#{conflict_key}"));
        }

        merge_results.insert(rel, res);
    }

    // Track untracked pre-existing files whose bytes happened to match desired bytes
    // so we do not claim ownership of them in lock.json or `.git/info/exclude`.
    let untracked_preexisting: BTreeSet<&str> = plan
        .changes
        .iter()
        .filter(|c| {
            c.action == SyncActionKind::Unchanged
                && c.previous_hash.is_none()
                && c.current_disk_hash.is_some()
        })
        .map(|c| c.relative_path.as_str())
        .collect();

    // Build updated team lockfile (TeamCommitted entries only), never recording
    // un-written desired hashes for files/keys skipped due to ConflictLocalModified.
    let skipped_set: BTreeSet<&str> = skipped_conflicts.iter().map(String::as_str).collect();
    let mut prev_team_by_path: BTreeMap<&str, Vec<(&LockEntry, &str)>> = BTreeMap::new();
    for entry in previous_lock.entries.values() {
        for (rel, hash) in &entry.emitted_files {
            prev_team_by_path
                .entry(rel.as_str())
                .or_default()
                .push((entry, hash.as_str()));
        }
    }

    let mut next_entries: BTreeMap<String, LockEntry> = BTreeMap::new();
    let mut handled_paths: BTreeSet<String> = BTreeSet::new();
    for item in desired_by_path.values() {
        if item.mode != InjectionMode::TeamCommitted {
            continue;
        }
        if untracked_preexisting.contains(item.target_rel_path.as_str()) {
            continue;
        }
        if skipped_set.contains(item.target_rel_path.as_str()) {
            if let Some(prev_entries) = prev_team_by_path.get(item.target_rel_path.as_str()) {
                for (prev_entry, prev_hash) in prev_entries {
                    let entry = get_or_insert_prev_lock_entry(
                        &mut next_entries,
                        prev_entry,
                        (*prev_hash).to_string(),
                    );
                    entry
                        .emitted_files
                        .insert(item.target_rel_path.clone(), (*prev_hash).to_string());
                }
                handled_paths.insert(item.target_rel_path.clone());
            }
            continue;
        }
        let hash = sha256_hex(&item.rendered_bytes());
        let entry = get_or_insert_desired_lock_entry(
            &mut next_entries,
            &item.component_id,
            &item.source_id,
            &item.source_url,
            item.commit_sha.clone(),
            hash.clone(),
            item.risk_tier,
        );
        entry
            .emitted_files
            .insert(item.target_rel_path.clone(), hash);
        handled_paths.insert(item.target_rel_path.clone());
    }

    // Preserve previous lockfile hashes for removed TeamCommitted files skipped as conflicts.
    for (rel, prev_entries) in prev_team_by_path {
        if skipped_set.contains(rel) && !handled_paths.contains(rel) {
            for (prev_entry, prev_hash) in prev_entries {
                let entry = get_or_insert_prev_lock_entry(
                    &mut next_entries,
                    prev_entry,
                    prev_hash.to_string(),
                );
                entry
                    .emitted_files
                    .insert(rel.to_string(), prev_hash.to_string());
            }
        }
    }

    // Record TeamCommitted config key ownership (and preserve conflicted keys).
    let mut handled_config_keys: BTreeSet<(String, String)> = BTreeSet::new();
    for patch in desired_patches {
        if patch.mode != InjectionMode::TeamCommitted {
            continue;
        }
        let Some(merge_res) = merge_results.get(&patch.target_rel_path) else {
            continue;
        };
        let key_changes: BTreeMap<&str, _> = merge_res
            .changes
            .iter()
            .map(|c| (c.key_path.as_str(), c))
            .collect();

        for kp in &patch.patches {
            let Some(ch) = key_changes.get(kp.key_path.as_str()) else {
                continue;
            };
            handled_config_keys.insert((patch.target_rel_path.clone(), kp.key_path.clone()));

            if ch.action == SyncActionKind::ConflictLocalModified {
                if let Some(prev_map) = prev_team_keys_by_file.get(&patch.target_rel_path)
                    && let Some((prev_entry, prev_hash)) = prev_map.get(&kp.key_path)
                {
                    let entry = get_or_insert_prev_lock_entry(
                        &mut next_entries,
                        prev_entry,
                        prev_entry.content_hash.clone(),
                    );
                    entry
                        .owned_config_keys
                        .entry(patch.target_rel_path.clone())
                        .or_default()
                        .push(OwnedKeyEntry {
                            key_path: kp.key_path.clone(),
                            value_hash: prev_hash.clone(),
                        });
                }
                continue;
            }

            if let Some(desired_hash) = &ch.desired_hash {
                let commit_opt =
                    (!patch.commit_sha.trim().is_empty()).then(|| patch.commit_sha.clone());
                let entry = get_or_insert_desired_lock_entry(
                    &mut next_entries,
                    &patch.component_id,
                    &patch.source_id,
                    &patch.source_url,
                    commit_opt,
                    desired_hash.clone(),
                    patch.risk_tier,
                );
                entry
                    .owned_config_keys
                    .entry(patch.target_rel_path.clone())
                    .or_default()
                    .push(OwnedKeyEntry {
                        key_path: kp.key_path.clone(),
                        value_hash: desired_hash.clone(),
                    });
            }
        }
    }

    // Preserve previously owned TeamCommitted config keys whose removal conflicted.
    for (rel, key_map) in &prev_team_keys_by_file {
        let Some(merge_res) = merge_results.get(rel) else {
            continue;
        };
        let key_changes: BTreeMap<&str, _> = merge_res
            .changes
            .iter()
            .map(|c| (c.key_path.as_str(), c))
            .collect();
        for (key_path, (prev_entry, prev_hash)) in key_map {
            if handled_config_keys.contains(&(rel.clone(), key_path.clone())) {
                continue;
            }
            if let Some(ch) = key_changes.get(key_path.as_str())
                && ch.action == SyncActionKind::ConflictLocalModified
            {
                let entry = get_or_insert_prev_lock_entry(
                    &mut next_entries,
                    prev_entry,
                    prev_entry.content_hash.clone(),
                );
                entry
                    .owned_config_keys
                    .entry(rel.clone())
                    .or_default()
                    .push(OwnedKeyEntry {
                        key_path: key_path.clone(),
                        value_hash: prev_hash.clone(),
                    });
            }
        }
    }

    // Sort and deduplicate owned_config_keys per file for deterministic lock.json output.
    for entry in next_entries.values_mut() {
        for keys in entry.owned_config_keys.values_mut() {
            keys.sort_by(|a, b| a.key_path.cmp(&b.key_path));
            keys.dedup_by(|a, b| a.key_path == b.key_path);
        }
    }

    let mut report = InjectionReport {
        dry_run,
        plan,
        written_files,
        removed_files,
        skipped_conflicts,
        excluded_overlay_paths: Vec::new(),
        updated_lockfile: ProjectLockfile {
            schema_version: 1,
            entries: next_entries,
        },
    };
    next_overlay.extend(report.overlay_file_hashes(desired));

    // A key in an existing user config does not make the entire file local.
    // Keep a config excluded only if we created it or already excluded it.
    let team_files: BTreeSet<_> = report
        .updated_lockfile
        .entries
        .values()
        .flat_map(|entry| {
            entry
                .emitted_files
                .keys()
                .chain(entry.owned_config_keys.keys())
        })
        .map(String::as_str)
        .collect();
    let mut paths = BTreeSet::new();
    for key in next_overlay.keys() {
        let rel = if let Some((rel, _)) = decode_overlay_config_key(key) {
            // Older blocks used raw relative paths.
            if !created_config_files.contains(rel)
                && !prev_managed_excludes.contains(rel)
                && !prev_managed_excludes.contains(&git_exclude_pattern(rel))
            {
                continue;
            }
            rel
        } else {
            key.as_str()
        };
        if !team_files.contains(rel) {
            paths.insert(rel.to_owned());
        }
    }
    report.excluded_overlay_paths = paths.into_iter().collect();

    if resolve_git_info_exclude_path(primary_folder).is_some() {
        let (path, bytes) =
            prepare_git_info_exclude(primary_folder, &report.excluded_overlay_paths)?;
        batch.stage(path, Some(bytes))?;
    }
    Ok(report)
}

fn read_managed_git_info_excludes(repo_root: &Path) -> BTreeSet<String> {
    let mut managed = BTreeSet::new();
    let Some(exclude_path) = resolve_git_info_exclude_path(repo_root) else {
        return managed;
    };
    let Ok(existing) = crate::fs_guard::read_regular_file_utf8_bounded(
        &exclude_path,
        crate::fs_guard::MAX_SKILL_BYTES,
    ) else {
        return managed;
    };
    let mut in_managed = false;
    let mut pending = Vec::new();
    for line in existing.lines() {
        let t = line.trim();
        if t == EXCLUDE_BEGIN {
            in_managed = true;
            pending.clear();
            continue;
        }
        if t == EXCLUDE_END {
            if in_managed {
                managed.extend(pending.drain(..));
            }
            in_managed = false;
            continue;
        }
        if in_managed && !t.is_empty() {
            pending.push(t.to_string());
        }
    }
    managed
}

fn has_symlink_component(path: &Path) -> bool {
    let mut cursor = PathBuf::new();
    for comp in path.components() {
        cursor.push(comp.as_os_str());
        if !matches!(comp, std::path::Component::Normal(_)) {
            continue;
        }
        #[cfg(target_os = "macos")]
        if matches!(cursor.to_str(), Some("/tmp" | "/var" | "/etc")) {
            continue;
        }
        match fs::symlink_metadata(&cursor) {
            Ok(meta) if meta.file_type().is_symlink() => return true,
            Ok(_) => {}
            Err(_) => break,
        }
    }
    false
}

/// Resolves the common Git directory (`<repo>/.git` for normal repositories, or the
/// target `commondir` for linked Git worktrees), refusing symlinked `.git`, `gitdir:`,
/// `commondir`, and common directory paths.
pub fn resolve_git_common_dir(repo_root: &Path) -> Option<PathBuf> {
    let dot_git = repo_root.join(".git");
    let meta = fs::symlink_metadata(&dot_git).ok()?;
    if meta.file_type().is_symlink() {
        return None;
    }
    if meta.is_dir() {
        return Some(dot_git);
    }
    if meta.is_file() {
        let raw = crate::fs_guard::read_regular_file_utf8_bounded(&dot_git, 4096).ok()?;
        let gitdir_raw = raw.lines().find_map(|line| {
            line.trim()
                .strip_prefix("gitdir:")
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })?;
        if gitdir_raw.contains('\0') {
            return None;
        }
        let gitdir = {
            let p = PathBuf::from(gitdir_raw);
            let joined = if p.is_absolute() {
                p
            } else {
                repo_root.join(p)
            };
            crate::fs_guard::normalize_lexical(&joined)
        };
        if has_symlink_component(&gitdir) || !fs::symlink_metadata(&gitdir).ok()?.is_dir() {
            return None;
        }
        let common_dir = {
            let commondir_file = gitdir.join("commondir");
            match fs::symlink_metadata(&commondir_file) {
                Ok(cm) if cm.file_type().is_symlink() => return None,
                Ok(cm) if cm.is_file() => {
                    let common_raw =
                        crate::fs_guard::read_regular_file_utf8_bounded(&commondir_file, 4096)
                            .ok()?;
                    let trimmed = common_raw.trim();
                    if trimmed.is_empty() {
                        gitdir
                    } else if trimmed.contains('\0') {
                        return None;
                    } else {
                        let p = PathBuf::from(trimmed);
                        let joined = if p.is_absolute() { p } else { gitdir.join(p) };
                        crate::fs_guard::normalize_lexical(&joined)
                    }
                }
                Ok(_) => return None,
                Err(_) => gitdir,
            }
        };
        if has_symlink_component(&common_dir) || !fs::symlink_metadata(&common_dir).ok()?.is_dir() {
            return None;
        }
        return Some(common_dir);
    }
    None
}

/// Resolves `<common-git-dir>/info/exclude` for both regular Git repos (`.git/` directory)
/// and linked Git worktrees (`.git` file containing `gitdir:` and optional `commondir`).
fn resolve_git_info_exclude_path(repo_root: &Path) -> Option<PathBuf> {
    resolve_git_common_dir(repo_root).map(|dir| dir.join("info").join("exclude"))
}

/// Match one literal path at the repository root, even for a bare filename
/// like .mcp.json or a path containing Git pattern characters.
pub fn git_exclude_pattern(rel: &str) -> String {
    let mut pattern = String::from("/");
    for ch in rel.chars() {
        if matches!(ch, '\\' | '*' | '?' | '[' | ']' | ' ') {
            pattern.push('\\');
        }
        pattern.push(ch);
    }
    pattern
}

/// Idempotently updates the managed Local Overlay block in `<repo>/.git/info/exclude`
/// (or the common git dir's `info/exclude` for linked Git worktrees), preserving all
/// unrelated user entries and refusing symlinked `.git`, `info`, or `exclude` paths.
pub fn sync_git_info_exclude(repo_root: &Path, overlay_paths: &[String]) -> CoreResult<PathBuf> {
    let (path, bytes) = prepare_git_info_exclude(repo_root, overlay_paths)?;
    atomic_write_bytes(&path, &bytes)?;
    Ok(path)
}

fn prepare_git_info_exclude(
    repo_root: &Path,
    overlay_paths: &[String],
) -> CoreResult<(PathBuf, Vec<u8>)> {
    let dot_git = repo_root.join(".git");
    if let Ok(meta) = fs::symlink_metadata(&dot_git)
        && meta.file_type().is_symlink()
    {
        return Err(CoreError::PathGuard {
            path: dot_git,
            message: "refusing to follow symlinked .git path".to_string(),
        });
    }
    let common_dir = match resolve_git_common_dir(repo_root) {
        Some(dir) => dir,
        None => {
            if dot_git.is_file() {
                return Err(CoreError::PathGuard {
                    path: dot_git,
                    message: "refusing to follow unsafe or symlinked gitdir/commondir".to_string(),
                });
            }
            dot_git
        }
    };
    let info_dir = common_dir.join("info");
    if let Ok(meta) = fs::symlink_metadata(&info_dir)
        && (meta.file_type().is_symlink() || !meta.is_dir())
    {
        return Err(CoreError::PathGuard {
            path: info_dir,
            message: "refusing to follow symlinked or non-directory .git/info path".to_string(),
        });
    }
    let exclude_path = info_dir.join("exclude");
    let existing = match fs::symlink_metadata(&exclude_path) {
        Ok(meta) if meta.file_type().is_symlink() || !meta.is_file() => {
            return Err(CoreError::PathGuard {
                path: exclude_path,
                message: "refusing to follow symlinked or non-regular git info/exclude".to_string(),
            });
        }
        Ok(_) => crate::fs_guard::read_regular_file_utf8_bounded(
            &exclude_path,
            crate::fs_guard::MAX_SKILL_BYTES,
        )
        .map_err(|message| CoreError::PathGuard {
            path: exclude_path.clone(),
            message,
        })?,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(source) => {
            return Err(CoreError::Io {
                path: exclude_path,
                source,
            });
        }
    };

    let mut out = String::new();
    let mut in_managed = false;
    for line in existing.split_inclusive('\n') {
        let t = line.trim();
        if t == EXCLUDE_BEGIN {
            if in_managed {
                return Err(CoreError::ConfigMerge {
                    path: exclude_path,
                    message: "nested or unclosed plugin-agent overlay BEGIN marker".to_string(),
                });
            }
            in_managed = true;
            continue;
        }
        if in_managed && t == EXCLUDE_END {
            in_managed = false;
            continue;
        }
        if !in_managed {
            out.push_str(line);
        }
    }
    if in_managed {
        return Err(CoreError::ConfigMerge {
            path: exclude_path,
            message: "unclosed plugin-agent overlay BEGIN marker (missing END marker)".to_string(),
        });
    }

    if !overlay_paths.is_empty() {
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(EXCLUDE_BEGIN);
        out.push('\n');
        for rel in overlay_paths.iter().collect::<BTreeSet<_>>() {
            if rel.contains(['\n', '\r']) {
                return Err(CoreError::PathGuard {
                    path: exclude_path,
                    message: "Git exclusion paths must fit on one line".into(),
                });
            }
            out.push_str(&git_exclude_pattern(rel));
            out.push('\n');
        }
        out.push_str(EXCLUDE_END);
        out.push('\n');
    }

    Ok((exclude_path, out.into_bytes()))
}

pub fn load_manifest(primary_folder: &Path) -> CoreResult<ProjectManifest> {
    let path = validate_relative_path(primary_folder, MANIFEST_REL_PATH)?;
    let raw = fs::read_to_string(&path).map_err(|source| CoreError::Io { path, source })?;
    Ok(toml::from_str(&raw)?)
}

pub fn save_manifest(primary_folder: &Path, manifest: &ProjectManifest) -> CoreResult<PathBuf> {
    let path = validate_relative_path(primary_folder, MANIFEST_REL_PATH)?;
    atomic_write_bytes(&path, &manifest_bytes(manifest)?)?;
    Ok(path)
}

fn manifest_bytes(manifest: &ProjectManifest) -> CoreResult<Vec<u8>> {
    toml::to_string_pretty(manifest)
        .map(String::into_bytes)
        .map_err(|e| CoreError::InvalidFrontmatter(format!("failed serializing manifest: {e}")))
}

pub fn load_lockfile(primary_folder: &Path) -> CoreResult<ProjectLockfile> {
    let path = validate_relative_path(primary_folder, LOCKFILE_REL_PATH)?;
    match fs::symlink_metadata(&path) {
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.is_file() {
                return Err(CoreError::PathGuard {
                    path,
                    message: "lockfile must be a regular non-symlink file".to_string(),
                });
            }
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Ok(ProjectLockfile {
                schema_version: 1,
                entries: BTreeMap::new(),
            });
        }
        Err(source) => return Err(CoreError::Io { path, source }),
    }
    let raw = fs::read_to_string(&path).map_err(|source| CoreError::Io { path, source })?;
    Ok(serde_json::from_str(&raw)?)
}

pub fn save_lockfile(primary_folder: &Path, lockfile: &ProjectLockfile) -> CoreResult<PathBuf> {
    let path = validate_relative_path(primary_folder, LOCKFILE_REL_PATH)?;
    let body = serde_json::to_string_pretty(lockfile)?;
    atomic_write_bytes(&path, body.as_bytes())?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn temp_dir(prefix: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let d = std::env::temp_dir().join(format!("{prefix}_{nanos}"));
        fs::create_dir_all(d.join(".git/info")).expect("mkdir .git/info");
        d
    }

    #[test]
    fn injects_and_replaces_paths_frontmatter() {
        let md = "---\nname: web-skill\ndescription: Web rules\n---\n# Body\n";
        let out = inject_paths_frontmatter(md, &["apps/web/**".into()]);
        assert!(out.contains("paths:\n  - \"apps/web/**\""));
        assert!(out.contains("# Body"));

        let replaced = inject_paths_frontmatter(&out, &["packages/ui/**".into()]);
        assert!(replaced.contains("  - \"packages/ui/**\""));
        assert!(!replaced.contains("apps/web/**"));
    }

    #[test]
    fn syncs_local_overlay_and_team_lockfile_idempotently() {
        let root = temp_dir("pa_inject_test");
        fs::write(root.join(".git/info/exclude"), "*.log\n").expect("seed exclude");

        let desired = vec![
            DesiredInjection {
                component_id: "team-skill".into(),
                source_id: "ecc".into(),
                source_url: "https://example.invalid/ecc".into(),
                commit_sha: Some("aaa111".into()),
                risk_tier: RiskTier::Tier0Declarative,
                mode: InjectionMode::TeamCommitted,
                target_rel_path: ".agents/skills/team-skill/SKILL.md".into(),
                content: b"---\nname: team-skill\ndescription: Team\n---\nHello\n".to_vec(),
                scope_paths: vec![],
            },
            DesiredInjection {
                component_id: "local-skill".into(),
                source_id: "ecc".into(),
                source_url: "https://example.invalid/ecc".into(),
                commit_sha: Some("aaa111".into()),
                risk_tier: RiskTier::Tier0Declarative,
                mode: InjectionMode::LocalOverlay,
                target_rel_path: ".agents/skills/local-skill/SKILL.md".into(),
                content: b"---\nname: local-skill\ndescription: Local\n---\nBody\n".to_vec(),
                scope_paths: vec!["services/api/**".into()],
            },
        ];

        // Dry run writes nothing.
        let dry = apply_project_injection(
            &root,
            &ProjectLockfile::default(),
            &BTreeMap::new(),
            &desired,
            true,
        )
        .expect("dry run");
        assert_eq!(dry.written_files.len(), 2);
        assert!(!root.join(".agents/skills/team-skill/SKILL.md").exists());

        // Real run writes both, puts only TeamCommitted in lockfile, and updates .git/info/exclude.
        let r1 = apply_project_injection(
            &root,
            &ProjectLockfile::default(),
            &BTreeMap::new(),
            &desired,
            false,
        )
        .expect("apply 1");
        assert_eq!(r1.written_files.len(), 2);
        assert!(r1.updated_lockfile.entries.contains_key("team-skill"));
        assert!(!r1.updated_lockfile.entries.contains_key("local-skill"));

        let exclude = fs::read_to_string(root.join(".git/info/exclude")).expect("exclude");
        assert!(exclude.contains("*.log"));
        assert!(exclude.contains(".agents/skills/local-skill/SKILL.md"));
        assert!(!exclude.contains("team-skill"));

        let local_emitted =
            fs::read_to_string(root.join(".agents/skills/local-skill/SKILL.md")).expect("read");
        assert!(local_emitted.contains("services/api/**"));

        // Second run is a clean no-op (idempotent).
        let overlay_hashes = BTreeMap::from([(
            ".agents/skills/local-skill/SKILL.md".into(),
            sha256_hex(&desired[1].rendered_bytes()),
        )]);
        let r2 = apply_project_injection(
            &root,
            &r1.updated_lockfile,
            &overlay_hashes,
            &desired,
            false,
        )
        .expect("apply 2");
        assert_eq!(r2.plan.pending_mutation_count(), 0);
        assert!(r2.written_files.is_empty());

        // Local user edit triggers conflict protection without clobbering.
        fs::write(
            root.join(".agents/skills/team-skill/SKILL.md"),
            "user custom edit\n",
        )
        .expect("edit");
        let mut desired_v2 = desired.clone();
        desired_v2[0].content =
            b"---\nname: team-skill\ndescription: Team v2\n---\nUpdated\n".to_vec();
        let r3 = apply_project_injection(
            &root,
            &r1.updated_lockfile,
            &overlay_hashes,
            &desired_v2,
            false,
        )
        .expect("apply conflict");
        assert!(
            r3.skipped_conflicts
                .contains(&".agents/skills/team-skill/SKILL.md".to_string())
        );
        let kept =
            fs::read_to_string(root.join(".agents/skills/team-skill/SKILL.md")).expect("kept");
        assert_eq!(kept, "user custom edit\n");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn classifies_monorepo_subfolders_and_external_targets() {
        let base = temp_dir("pa_classify_test");
        let primary = base.join("mono");
        let web = primary.join("packages/web");
        let sibling = base.join("sibling-repo");
        fs::create_dir_all(&web).expect("mkdir web");
        fs::create_dir_all(sibling.join(".git")).expect("mkdir sibling .git");
        let worktree = base.join("wt-repo");
        fs::create_dir_all(&worktree).expect("mkdir wt");
        fs::write(worktree.join(".git"), "gitdir: ../mono/.git/worktrees/wt\n")
            .expect("write .git file");

        let members = vec![
            PathBuf::new(),
            primary.clone(),
            primary.join("."),
            web.clone(),
            primary.join("packages/./web"),
            sibling.clone(),
            worktree.clone(),
        ];

        let classified = classify_member_folders(&primary, &members);
        assert_eq!(classified.len(), 3);
        assert_eq!(
            classified[0],
            (
                web,
                MemberFolderKind::MonorepoSubfolder {
                    rel_glob: "packages/web/**".into(),
                },
            )
        );
        assert_eq!(
            classified[1],
            (
                sibling.clone(),
                MemberFolderKind::ExternalTarget {
                    root: sibling,
                    is_git_repo: true,
                },
            )
        );
        assert_eq!(
            classified[2],
            (
                worktree.clone(),
                MemberFolderKind::ExternalTarget {
                    root: worktree,
                    is_git_repo: true,
                },
            )
        );

        // Non-existent paths fall back to lexical normalization.
        let virt_primary = Path::new("/virtual/workspace/mono");
        let virt_members = vec![
            PathBuf::from("/virtual/workspace/mono/packages/../packages/api"),
            PathBuf::from("/virtual/workspace/mono/."),
            PathBuf::from("/virtual/workspace/external-lib"),
            PathBuf::from("/virtual/workspace/mono2"),
        ];
        let virt_classified = classify_member_folders(virt_primary, &virt_members);
        assert_eq!(virt_classified.len(), 3);
        assert_eq!(
            virt_classified[0].1,
            MemberFolderKind::MonorepoSubfolder {
                rel_glob: "packages/api/**".into(),
            }
        );
        assert_eq!(
            virt_classified[1].1,
            MemberFolderKind::ExternalTarget {
                root: PathBuf::from("/virtual/workspace/external-lib"),
                is_git_repo: false,
            }
        );
        assert_eq!(
            virt_classified[2].1,
            MemberFolderKind::ExternalTarget {
                root: PathBuf::from("/virtual/workspace/mono2"),
                is_git_repo: false,
            }
        );

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn applies_multi_target_injection_and_cleans_up_to_zero() {
        use crate::model::{ComponentKind, ProviderKind};

        let base = temp_dir("pa_multi_target_test");
        let primary = base.join("mono");
        let web = primary.join("packages/web");
        let sibling = base.join("sibling");
        fs::create_dir_all(primary.join(".git/info")).expect("mkdir primary .git/info");
        fs::create_dir_all(&web).expect("mkdir web");
        fs::create_dir_all(sibling.join(".git/info")).expect("mkdir sibling .git/info");
        fs::write(primary.join(".git/info/exclude"), "*.log\n").expect("seed primary exclude");
        fs::write(sibling.join(".git/info/exclude"), "*.tmp\n").expect("seed sibling exclude");

        let members = vec![web.clone(), sibling.clone()];
        let desired = vec![
            DesiredInjection {
                component_id: "team-skill".into(),
                source_id: "ecc".into(),
                source_url: "https://example.invalid/ecc".into(),
                commit_sha: Some("abc123".into()),
                risk_tier: RiskTier::Tier0Declarative,
                mode: InjectionMode::TeamCommitted,
                target_rel_path: ".agents/skills/team-skill/SKILL.md".into(),
                content: b"---\nname: team-skill\ndescription: Team\n---\nTeam body\n".to_vec(),
                scope_paths: vec![],
            },
            DesiredInjection {
                component_id: "local-skill".into(),
                source_id: "ecc".into(),
                source_url: "https://example.invalid/ecc".into(),
                commit_sha: Some("abc123".into()),
                risk_tier: RiskTier::Tier0Declarative,
                mode: InjectionMode::LocalOverlay,
                target_rel_path: ".agents/skills/local-skill/SKILL.md".into(),
                content: b"---\nname: local-skill\ndescription: Local\n---\nLocal body\n".to_vec(),
                scope_paths: vec![],
            },
        ];

        let manifest_tmpl = build_project_manifest(
            Some(2000),
            vec![
                UpstreamSpec {
                    id: "ecc".into(),
                    provider: ProviderKind::Git,
                    url: "https://example.invalid/ecc".into(),
                    git_ref: Some("main".into()),
                    runner: None,
                    risk_tier: RiskTier::Tier0Declarative,
                    license: Some("MIT".into()),
                },
                UpstreamSpec {
                    id: "unused".into(),
                    provider: ProviderKind::Git,
                    url: "https://example.invalid/unused".into(),
                    git_ref: None,
                    runner: None,
                    risk_tier: RiskTier::Tier0Declarative,
                    license: None,
                },
            ],
            vec![
                ComponentSelection {
                    id: "team-skill".into(),
                    source_id: "ecc".into(),
                    kind: ComponentKind::Skill,
                    mode: InjectionMode::TeamCommitted,
                    paths: vec![],
                    origin: None,
                },
                ComponentSelection {
                    id: "local-skill".into(),
                    source_id: "unused".into(),
                    kind: ComponentKind::Skill,
                    mode: InjectionMode::LocalOverlay,
                    paths: vec![],
                    origin: None,
                },
            ],
        );

        let r1 = apply_multi_target_injection(
            &primary,
            &members,
            &[],
            &desired,
            &BTreeMap::new(),
            Some(&manifest_tmpl),
            false,
        )
        .expect("initial multi-target apply");
        assert_eq!(r1.targets.len(), 2);
        assert!(r1.targets[0].is_primary);
        assert_eq!(r1.targets[0].effective_scopes, vec!["packages/web/**"]);
        assert!(!r1.targets[1].is_primary);
        assert!(r1.targets[1].effective_scopes.is_empty());

        // Primary has injected paths: frontmatter; sibling has clean frontmatter.
        let primary_team =
            fs::read_to_string(primary.join(".agents/skills/team-skill/SKILL.md")).expect("p team");
        assert!(primary_team.contains("paths:\n  - \"packages/web/**\""));
        let sibling_team =
            fs::read_to_string(sibling.join(".agents/skills/team-skill/SKILL.md")).expect("s team");
        assert!(!sibling_team.contains("paths:"));

        // Both targets have manifest.toml, lock.json, and .git/info/exclude overlay block.
        let primary_manifest = load_manifest(&primary).expect("load primary manifest");
        assert_eq!(primary_manifest.components.len(), 1);
        assert_eq!(
            primary_manifest.components[0].paths,
            vec!["packages/web/**"]
        );
        assert_eq!(primary_manifest.upstreams.len(), 1);
        assert_eq!(primary_manifest.upstreams[0].id, "ecc");

        let sibling_manifest = load_manifest(&sibling).expect("load sibling manifest");
        assert_eq!(sibling_manifest.components.len(), 1);
        assert!(sibling_manifest.components[0].paths.is_empty());
        assert_eq!(sibling_manifest.upstreams.len(), 1);

        let primary_lock = load_lockfile(&primary).expect("load primary lock");
        assert!(primary_lock.entries.contains_key("team-skill"));
        assert!(!primary_lock.entries.contains_key("local-skill"));
        let sibling_lock = load_lockfile(&sibling).expect("load sibling lock");
        assert!(sibling_lock.entries.contains_key("team-skill"));
        assert!(!sibling_lock.entries.contains_key("local-skill"));

        let primary_exclude =
            fs::read_to_string(primary.join(".git/info/exclude")).expect("primary exclude");
        assert!(primary_exclude.contains("*.log"));
        assert!(primary_exclude.contains(".agents/skills/local-skill/SKILL.md"));
        let sibling_exclude =
            fs::read_to_string(sibling.join(".git/info/exclude")).expect("sibling exclude");
        assert!(sibling_exclude.contains("*.tmp"));
        assert!(sibling_exclude.contains(".agents/skills/local-skill/SKILL.md"));

        // Collect overlay hashes per target to simulate local state on re-sync to zero.
        let mut overlay_by_target = BTreeMap::new();
        for t in &r1.targets {
            let mut local_with_scope = desired[1].clone();
            local_with_scope.scope_paths = t.effective_scopes.clone();
            let hashes = BTreeMap::from([(
                local_with_scope.target_rel_path.clone(),
                sha256_hex(&local_with_scope.rendered_bytes()),
            )]);
            overlay_by_target.insert(t.target_root.to_string_lossy().into_owned(), hashes);
        }

        let empty_manifest = build_project_manifest(Some(2000), vec![], vec![]);
        let r2 = apply_multi_target_injection(
            &primary,
            &members,
            &[],
            &[],
            &overlay_by_target,
            Some(&empty_manifest),
            false,
        )
        .expect("cleanup multi-target apply");
        assert_eq!(r2.targets.len(), 2);

        for target in [&primary, &sibling] {
            assert!(!target.join(".agents/skills/team-skill/SKILL.md").exists());
            assert!(!target.join(".agents/skills/local-skill/SKILL.md").exists());

            let lock = load_lockfile(target).expect("lock after cleanup");
            assert!(lock.entries.is_empty());

            let manifest = load_manifest(target).expect("manifest after cleanup");
            assert!(manifest.components.is_empty());
            assert!(manifest.upstreams.is_empty());

            let exclude = fs::read_to_string(target.join(".git/info/exclude"))
                .expect("exclude after cleanup");
            assert!(!exclude.contains(EXCLUDE_BEGIN));
            assert!(!exclude.contains("local-skill"));
        }
        assert!(
            fs::read_to_string(primary.join(".git/info/exclude"))
                .expect("p exc")
                .contains("*.log")
        );
        assert!(
            fs::read_to_string(sibling.join(".git/info/exclude"))
                .expect("s exc")
                .contains("*.tmp")
        );

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn team_conflict_preserves_lockfile_and_omits_untracked_preexisting_file() {
        let root = temp_dir("pa_team_conflict_lock");
        let rel = ".agents/skills/team-skill/SKILL.md";
        let full = root.join(rel);
        fs::create_dir_all(full.parent().expect("parent")).expect("mkdir");
        fs::write(&full, "pre-existing user file\n").expect("seed");

        let desired = vec![DesiredInjection {
            component_id: "team-skill".into(),
            source_id: "ecc".into(),
            source_url: "https://example.invalid/ecc".into(),
            commit_sha: Some("bbb222".into()),
            risk_tier: RiskTier::Tier0Declarative,
            mode: InjectionMode::TeamCommitted,
            target_rel_path: rel.into(),
            content: b"---\nname: team-skill\ndescription: New\n---\nBody\n".to_vec(),
            scope_paths: vec![],
        }];

        // Untracked pre-existing file conflicts and must NOT be recorded in lockfile.
        let r_untracked = apply_project_injection(
            &root,
            &ProjectLockfile::default(),
            &BTreeMap::new(),
            &desired,
            false,
        )
        .expect("apply untracked conflict");
        assert_eq!(r_untracked.skipped_conflicts, vec![rel.to_string()]);
        assert!(r_untracked.updated_lockfile.entries.is_empty());
        assert_eq!(
            fs::read_to_string(&full).expect("read"),
            "pre-existing user file\n"
        );

        // Tracked file edited locally preserves its previous hash on update conflict and removal-to-zero.
        let v1_bytes = b"---\nname: team-skill\ndescription: v1\n---\nV1\n";
        let v1_hash = sha256_hex(v1_bytes);
        let prev_lock = ProjectLockfile {
            schema_version: 1,
            entries: BTreeMap::from([(
                "team-skill".into(),
                LockEntry {
                    component_id: "team-skill".into(),
                    source_id: "ecc".into(),
                    source_url: "https://example.invalid/ecc".into(),
                    commit_sha: Some("aaa111".into()),
                    content_hash: v1_hash.clone(),
                    risk_tier: RiskTier::Tier0Declarative,
                    emitted_files: BTreeMap::from([(rel.into(), v1_hash.clone())]),
                    owned_config_keys: BTreeMap::new(),
                    origin: None,
                },
            )]),
        };
        let r_update =
            apply_project_injection(&root, &prev_lock, &BTreeMap::new(), &desired, false)
                .expect("apply update conflict");
        assert_eq!(r_update.skipped_conflicts, vec![rel.to_string()]);
        assert_eq!(
            r_update.updated_lockfile.entries["team-skill"].emitted_files[rel],
            v1_hash
        );
        assert_eq!(
            r_update.updated_lockfile.entries["team-skill"]
                .commit_sha
                .as_deref(),
            Some("aaa111")
        );

        let r_remove = apply_project_injection(&root, &prev_lock, &BTreeMap::new(), &[], false)
            .expect("apply remove conflict");
        assert_eq!(r_remove.skipped_conflicts, vec![rel.to_string()]);
        assert_eq!(
            r_remove.updated_lockfile.entries["team-skill"].emitted_files[rel],
            v1_hash
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn updates_and_cleans_info_exclude_for_linked_git_worktree() {
        let base = temp_dir("pa_worktree_exclude");
        let main_git = base.join("main-repo/.git");
        let wt_gitdir = main_git.join("worktrees/wt");
        let wt_root = base.join("wt");
        fs::create_dir_all(main_git.join("info")).expect("mkdir common info");
        fs::create_dir_all(&wt_gitdir).expect("mkdir wt gitdir");
        fs::create_dir_all(&wt_root).expect("mkdir wt root");
        fs::write(main_git.join("info/exclude"), "*.log\n").expect("seed exclude");
        fs::write(wt_gitdir.join("commondir"), "../..\n").expect("write commondir");
        fs::write(
            wt_root.join(".git"),
            "gitdir: ../main-repo/.git/worktrees/wt\n",
        )
        .expect("write .git file");

        let desired = vec![DesiredInjection {
            component_id: "local-skill".into(),
            source_id: "ecc".into(),
            source_url: "https://example.invalid/ecc".into(),
            commit_sha: Some("aaa111".into()),
            risk_tier: RiskTier::Tier0Declarative,
            mode: InjectionMode::LocalOverlay,
            target_rel_path: ".agents/skills/local-skill/SKILL.md".into(),
            content: b"---\nname: local-skill\ndescription: Local\n---\nBody\n".to_vec(),
            scope_paths: vec![],
        }];

        let _ = apply_project_injection(
            &wt_root,
            &ProjectLockfile::default(),
            &BTreeMap::new(),
            &desired,
            false,
        )
        .expect("apply wt overlay");

        let exclude_after =
            fs::read_to_string(main_git.join("info/exclude")).expect("read common exclude");
        assert!(exclude_after.contains("*.log"));
        assert!(exclude_after.contains(EXCLUDE_BEGIN));
        assert!(exclude_after.contains(".agents/skills/local-skill/SKILL.md"));

        let overlay_hashes = BTreeMap::from([(
            ".agents/skills/local-skill/SKILL.md".into(),
            sha256_hex(&desired[0].rendered_bytes()),
        )]);
        let _ = apply_project_injection(
            &wt_root,
            &ProjectLockfile::default(),
            &overlay_hashes,
            &[],
            false,
        )
        .expect("cleanup wt overlay");

        let exclude_cleaned =
            fs::read_to_string(main_git.join("info/exclude")).expect("read cleaned exclude");
        assert!(exclude_cleaned.contains("*.log"));
        assert!(!exclude_cleaned.contains(EXCLUDE_BEGIN));
        assert!(!exclude_cleaned.contains("local-skill"));

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn overlay_config_key_encoding_handles_hash_paths_legacy_and_toml_roundtrip() {
        // File path containing `#` must NOT be parsed as a config key overlay entry.
        assert_eq!(
            decode_overlay_config_key(".agents/skills/c#/SKILL.md"),
            None
        );

        let encoded = encode_overlay_config_key(".mcp.json", "/mcpServers/srv");
        assert_eq!(
            decode_overlay_config_key(&encoded),
            Some((".mcp.json", "/mcpServers/srv"))
        );

        // Legacy `#` entries still decode for `.json#/ptr` and `.toml#dotted.key`.
        assert_eq!(
            decode_overlay_config_key(".mcp.json#/mcpServers/srv"),
            Some((".mcp.json", "/mcpServers/srv"))
        );
        assert_eq!(
            decode_overlay_config_key(".codex/config.toml#mcp_servers.srv"),
            Some((".codex/config.toml", "mcp_servers.srv"))
        );

        // Verify TOML round-trip (matches `cockpit.toml` persistence format).
        let mut map = BTreeMap::new();
        map.insert(encoded.clone(), "deadbeef".to_string());
        map.insert(
            ".agents/skills/c#/SKILL.md".to_string(),
            "cafebabe".to_string(),
        );
        let serialized = toml::to_string_pretty(&map).expect("toml serialize");
        let parsed: BTreeMap<String, String> =
            toml::from_str(&serialized).expect("toml deserialize");
        assert_eq!(parsed, map);
    }

    #[test]
    fn rejects_traversal_duplicate_targets_and_unclosed_exclude_marker() {
        let root = temp_dir("pa_injector_guards");

        let bad_traversal = vec![DesiredInjection {
            component_id: "esc".into(),
            source_id: "src".into(),
            source_url: String::new(),
            commit_sha: None,
            risk_tier: RiskTier::Tier0Declarative,
            mode: InjectionMode::TeamCommitted,
            target_rel_path: "../escape.md".into(),
            content: b"bad".to_vec(),
            scope_paths: vec![],
        }];
        assert!(
            apply_project_injection(
                &root,
                &ProjectLockfile::default(),
                &BTreeMap::new(),
                &bad_traversal,
                true,
            )
            .is_err()
        );
        assert!(
            apply_project_injection(
                &root,
                &ProjectLockfile::default(),
                &BTreeMap::new(),
                &bad_traversal,
                false,
            )
            .is_err()
        );

        let dup_targets = vec![
            DesiredInjection {
                component_id: "a".into(),
                source_id: "src".into(),
                source_url: String::new(),
                commit_sha: None,
                risk_tier: RiskTier::Tier0Declarative,
                mode: InjectionMode::TeamCommitted,
                target_rel_path: ".agents/skills/dup/SKILL.md".into(),
                content: b"one".to_vec(),
                scope_paths: vec![],
            },
            DesiredInjection {
                component_id: "b".into(),
                source_id: "src".into(),
                source_url: String::new(),
                commit_sha: None,
                risk_tier: RiskTier::Tier0Declarative,
                mode: InjectionMode::TeamCommitted,
                target_rel_path: ".agents/skills/dup/SKILL.md".into(),
                content: b"two".to_vec(),
                scope_paths: vec![],
            },
        ];
        assert!(
            apply_project_injection(
                &root,
                &ProjectLockfile::default(),
                &BTreeMap::new(),
                &dup_targets,
                false,
            )
            .is_err()
        );

        // Unclosed BEGIN marker must error instead of truncating user entries.
        let exclude = root.join(".git/info/exclude");
        let corrupted = format!("*.log\n{EXCLUDE_BEGIN}\n.agents/skills/old/SKILL.md\nkeep-me\n");
        fs::write(&exclude, &corrupted).expect("write corrupted exclude");
        assert!(sync_git_info_exclude(&root, &[]).is_err());
        assert_eq!(fs::read_to_string(&exclude).unwrap(), corrupted);

        // Rollback restores/removes written files when exclude sync fails.
        let ok_desired = vec![DesiredInjection {
            component_id: "ok".into(),
            source_id: "src".into(),
            source_url: String::new(),
            commit_sha: None,
            risk_tier: RiskTier::Tier0Declarative,
            mode: InjectionMode::LocalOverlay,
            target_rel_path: ".agents/skills/ok/SKILL.md".into(),
            content: b"hello".to_vec(),
            scope_paths: vec![],
        }];
        assert!(
            apply_project_injection(
                &root,
                &ProjectLockfile::default(),
                &BTreeMap::new(),
                &ok_desired,
                false,
            )
            .is_err()
        );
        assert!(!root.join(".agents/skills/ok/SKILL.md").exists());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn does_not_claim_untracked_file_matching_desired_bytes() {
        let root = temp_dir("pa_untracked_same_bytes");
        let rel = ".agents/skills/c#/SKILL.md";
        let full = root.join(rel);
        fs::create_dir_all(full.parent().unwrap()).unwrap();
        let bytes = b"---\nname: csharp\ndescription: C# rules\n---\nBody\n";
        fs::write(&full, bytes).unwrap();

        let team_desired = vec![DesiredInjection {
            component_id: "csharp".into(),
            source_id: "src".into(),
            source_url: String::new(),
            commit_sha: None,
            risk_tier: RiskTier::Tier0Declarative,
            mode: InjectionMode::TeamCommitted,
            target_rel_path: rel.into(),
            content: bytes.to_vec(),
            scope_paths: vec![],
        }];
        let r_team = apply_project_injection(
            &root,
            &ProjectLockfile::default(),
            &BTreeMap::new(),
            &team_desired,
            false,
        )
        .expect("apply");
        assert!(r_team.updated_lockfile.entries.is_empty());

        let mut overlay_desired = team_desired;
        overlay_desired[0].mode = InjectionMode::LocalOverlay;
        let r_overlay = apply_project_injection(
            &root,
            &ProjectLockfile::default(),
            &BTreeMap::new(),
            &overlay_desired,
            false,
        )
        .expect("apply overlay");
        assert!(r_overlay.excluded_overlay_paths.is_empty());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn inject_paths_and_globs_escape_yaml_and_preserve_nested_keys() {
        let md = "---\nname: demo\nmetadata:\n  paths: nested\n---\nBody\n";
        let out = inject_paths_frontmatter(md, &["src/\"quoted\"/**".into()]);
        assert!(out.contains("  paths: nested"));
        assert!(out.contains("  - \"src/\\\"quoted\\\"/**\""));

        let mdc = "---\ndescription: rule\n---\nBody\n";
        let out_mdc = inject_cursor_mdc_globs(mdc, &["a: b".into()]);
        assert!(out_mdc.contains("globs: \"a: b\""));
    }

    #[cfg(unix)]
    #[test]
    fn manifest_and_lockfile_reject_symlinked_metadata_dir_and_dangling_lock() {
        use std::os::unix::fs::symlink;

        let base = temp_dir("pa_meta_symlink_base");
        let outside = base.join("outside");
        let project = base.join("project");
        fs::create_dir_all(&outside).unwrap();
        fs::create_dir_all(&project).unwrap();
        symlink(&outside, project.join(".plugin-agent")).unwrap();

        assert!(load_manifest(&project).is_err());
        assert!(save_manifest(&project, &ProjectManifest::default()).is_err());
        assert!(load_lockfile(&project).is_err());
        assert!(save_lockfile(&project, &ProjectLockfile::default()).is_err());

        let project2 = base.join("project2");
        fs::create_dir_all(project2.join(".plugin-agent")).unwrap();
        symlink(
            outside.join("nonexistent.json"),
            project2.join(".plugin-agent/lock.json"),
        )
        .unwrap();
        assert!(load_lockfile(&project2).is_err());
        assert!(save_lockfile(&project2, &ProjectLockfile::default()).is_err());

        let _ = fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    #[test]
    fn git_info_exclude_rejects_symlinked_git_info_exclude_and_commondir() {
        use std::os::unix::fs::symlink;

        let base = temp_dir("pa_git_exclude_symlink");
        let outside = base.join("outside");
        fs::create_dir_all(&outside).unwrap();
        let outside_exclude = outside.join("exclude");
        fs::write(&outside_exclude, "keep\n").unwrap();

        // Case 1: symlinked .git
        let repo1 = base.join("repo1");
        fs::create_dir_all(&repo1).unwrap();
        symlink(&outside, repo1.join(".git")).unwrap();
        assert!(resolve_git_common_dir(&repo1).is_none());
        assert!(sync_git_info_exclude(&repo1, &["a".into()]).is_err());

        // Case 2: symlinked .git/info
        let repo2 = base.join("repo2");
        fs::create_dir_all(repo2.join(".git")).unwrap();
        symlink(&outside, repo2.join(".git/info")).unwrap();
        assert!(sync_git_info_exclude(&repo2, &["a".into()]).is_err());
        assert_eq!(fs::read_to_string(&outside_exclude).unwrap(), "keep\n");

        // Case 3: symlinked .git/info/exclude
        let repo3 = base.join("repo3");
        fs::create_dir_all(repo3.join(".git/info")).unwrap();
        symlink(&outside_exclude, repo3.join(".git/info/exclude")).unwrap();
        assert!(sync_git_info_exclude(&repo3, &["a".into()]).is_err());
        assert_eq!(fs::read_to_string(&outside_exclude).unwrap(), "keep\n");

        // Case 4: symlinked commondir in linked worktree
        let wt = base.join("wt");
        let wt_gitdir = base.join("wt-gitdir");
        fs::create_dir_all(&wt).unwrap();
        fs::create_dir_all(&wt_gitdir).unwrap();
        fs::write(
            wt.join(".git"),
            format!("gitdir: {}\n", wt_gitdir.display()),
        )
        .unwrap();
        let fake_common = base.join("fake-common");
        fs::write(&fake_common, format!("{}\n", outside.display())).unwrap();
        symlink(&fake_common, wt_gitdir.join("commondir")).unwrap();
        assert!(resolve_git_common_dir(&wt).is_none());
        assert!(sync_git_info_exclude(&wt, &["a".into()]).is_err());

        let _ = fs::remove_dir_all(&base);
    }
}

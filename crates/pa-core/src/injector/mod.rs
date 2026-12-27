mod batch;
mod frontmatter_scope;
mod overlay;
mod persistence;

#[cfg(test)]
mod tests;

use batch::FileBatch;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{CoreError, CoreResult};
use crate::fs_guard::{normalize_lexical, validate_relative_path};
use crate::merge::{DesiredConfigPatch, infer_config_format, prepare_config_file};
use crate::model::{
    ComponentOrigin, ComponentSelection, InjectionMode, LockEntry, OwnedKeyEntry, ProjectLockfile,
    ProjectManifest, RiskTier, UpstreamSpec,
};
use crate::sync::{PlannedFileChange, SyncActionKind, SyncPlan, plan_file_sync, sha256_hex};

use frontmatter_scope::dedup_trimmed_scopes;
pub use frontmatter_scope::{inject_cursor_mdc_globs, inject_paths_frontmatter};
#[cfg(test)]
use overlay::EXCLUDE_BEGIN;
pub use overlay::{
    decode_overlay_config_key, encode_overlay_config_key, git_exclude_pattern,
    resolve_git_common_dir, sync_git_info_exclude,
};
use overlay::{
    prepare_git_info_exclude, read_managed_git_info_excludes, resolve_git_info_exclude_path,
};
use persistence::manifest_bytes;
pub use persistence::{
    LOCKFILE_REL_PATH, MANIFEST_REL_PATH, MemberFolderKind, build_project_manifest,
    classify_member_folders, load_lockfile, load_manifest, save_lockfile, save_manifest,
};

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

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{CoreError, CoreResult};
use crate::merge::{DesiredConfigPatch, infer_config_format, merge_config_file};
use crate::model::{
    ComponentOrigin, ComponentSelection, InjectionMode, LockEntry, OwnedKeyEntry, ProjectLockfile,
    ProjectManifest, RiskTier, UpstreamSpec,
};
use crate::sync::{PlannedFileChange, SyncActionKind, SyncPlan, plan_file_sync, sha256_hex};

pub const MANIFEST_REL_PATH: &str = ".plugin-agent/manifest.toml";
pub const LOCKFILE_REL_PATH: &str = ".plugin-agent/lock.json";
const EXCLUDE_BEGIN: &str = "# BEGIN plugin-agent local overlay (managed)";
const EXCLUDE_END: &str = "# END plugin-agent local overlay";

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

/// Normalizes `.` and `..` segments lexically without touching the filesystem.
fn normalize_lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => out.push(prefix.as_os_str()),
            Component::RootDir => out.push(component.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                if matches!(out.components().next_back(), Some(Component::Normal(_))) {
                    out.pop();
                } else if !matches!(out.components().next_back(), Some(Component::RootDir)) {
                    out.push(component.as_os_str());
                }
            }
            Component::Normal(part) => out.push(part),
        }
    }
    out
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
    let mut targets = Vec::with_capacity(target_specs.len());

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

        let report = apply_project_injection_with_patches(
            &target_root,
            &prev_lock,
            prev_overlay,
            &target_desired,
            base_patches,
            dry_run,
        )?;

        if !dry_run {
            let has_team_desired = target_desired
                .iter()
                .any(|d| d.mode == InjectionMode::TeamCommitted)
                || base_patches
                    .iter()
                    .any(|p| p.mode == InjectionMode::TeamCommitted);
            let had_team_prev = !prev_lock.entries.is_empty();
            if has_team_desired || had_team_prev {
                save_lockfile(&target_root, &report.updated_lockfile)?;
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
                    save_manifest(&target_root, &per_target_manifest)?;
                }
            }
        }

        targets.push(TargetSyncResult {
            target_root,
            is_primary,
            effective_scopes,
            report,
        });
    }

    Ok(MultiTargetInjectionReport { dry_run, targets })
}

/// Inserts or updates a `paths:` block inside YAML frontmatter so member-folder
/// skills stay scoped to the intended subfolder glob(s).
pub fn inject_paths_frontmatter(markdown: &str, scope_paths: &[String]) -> String {
    if scope_paths.is_empty() {
        return markdown.to_string();
    }
    let trimmed = markdown.trim_start_matches('\u{feff}');
    let mut lines = trimmed.lines();
    if lines.next().map(str::trim) != Some("---") {
        return markdown.to_string();
    }

    let mut fm_lines = Vec::new();
    let mut body_lines = Vec::new();
    let mut found_end = false;
    for line in lines {
        if !found_end && line.trim() == "---" {
            found_end = true;
            continue;
        }
        if found_end {
            body_lines.push(line);
        } else {
            fm_lines.push(line);
        }
    }
    if !found_end {
        return markdown.to_string();
    }

    // Strip any existing `paths:` scalar/inline/block section before inserting the new one.
    let mut kept = Vec::new();
    let mut skipping_list = false;
    for line in fm_lines {
        let t = line.trim();
        if skipping_list {
            if t.starts_with("- ") || t.is_empty() {
                continue;
            }
            skipping_list = false;
        }
        if let Some((k, v)) = line.split_once(':')
            && k.trim() == "paths"
        {
            skipping_list = v.trim().is_empty();
            continue;
        }
        kept.push(line.to_string());
    }

    kept.push("paths:".to_string());
    for glob in scope_paths {
        kept.push(format!("  - \"{glob}\""));
    }

    let mut out = String::new();
    out.push_str("---\n");
    for line in kept {
        out.push_str(&line);
        out.push('\n');
    }
    out.push_str("---\n");
    if !body_lines.is_empty() {
        out.push_str(&body_lines.join("\n"));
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
    let trimmed = markdown.trim_start_matches('\u{feff}');
    let mut lines = trimmed.lines();
    let globs_line = format!("globs: {}", scope_paths.join(", "));

    if lines.next().map(str::trim) != Some("---") {
        let mut out = String::new();
        out.push_str("---\n");
        out.push_str(&globs_line);
        out.push_str("\n---\n");
        out.push_str(trimmed);
        if !trimmed.is_empty() && !trimmed.ends_with('\n') {
            out.push('\n');
        }
        return out;
    }

    let mut fm_lines = Vec::new();
    let mut body_lines = Vec::new();
    let mut found_end = false;
    for line in lines {
        if !found_end && line.trim() == "---" {
            found_end = true;
            continue;
        }
        if found_end {
            body_lines.push(line);
        } else {
            fm_lines.push(line);
        }
    }
    if !found_end {
        return markdown.to_string();
    }

    let mut kept = Vec::new();
    let mut skipping_list = false;
    for line in fm_lines {
        let t = line.trim();
        if skipping_list {
            if t.starts_with("- ") || t.is_empty() {
                continue;
            }
            skipping_list = false;
        }
        if let Some((k, v)) = line.split_once(':')
            && k.trim() == "globs"
        {
            skipping_list = v.trim().is_empty();
            continue;
        }
        kept.push(line.to_string());
    }

    kept.push(globs_line);

    let mut out = String::new();
    out.push_str("---\n");
    for line in kept {
        out.push_str(&line);
        out.push('\n');
    }
    out.push_str("---\n");
    if !body_lines.is_empty() {
        out.push_str(&body_lines.join("\n"));
        out.push('\n');
    }
    out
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
        let bytes = item.rendered_bytes();
        desired_hashes.insert(item.target_rel_path.clone(), sha256_hex(&bytes));
        candidate_paths.insert(item.target_rel_path.clone());
    }
    candidate_paths.extend(locked_hashes.keys().cloned());

    let mut disk_hashes = BTreeMap::new();
    for rel in candidate_paths {
        let full = primary_folder.join(&rel);
        if full.is_file() {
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
    let mut combined_locked = BTreeMap::new();
    for entry in previous_lock.entries.values() {
        for (rel, hash) in &entry.emitted_files {
            combined_locked.insert(rel.clone(), hash.clone());
        }
    }
    for (rel, hash) in previous_overlay_hashes {
        if !rel.contains('#') {
            combined_locked.insert(rel.clone(), hash.clone());
        }
    }

    let mut plan = plan_project_injection(primary_folder, &combined_locked, desired)?;

    let desired_by_path: BTreeMap<&str, &DesiredInjection> = desired
        .iter()
        .map(|d| (d.target_rel_path.as_str(), d))
        .collect();

    let mut written_files = Vec::new();
    let mut removed_files = Vec::new();
    let mut skipped_conflicts = Vec::new();

    for change in &plan.changes {
        let full = primary_folder.join(&change.relative_path);
        match change.action {
            SyncActionKind::Create | SyncActionKind::Update => {
                if let Some(item) = desired_by_path.get(change.relative_path.as_str()) {
                    if !dry_run {
                        if let Some(parent) = full.parent() {
                            fs::create_dir_all(parent).map_err(|source| CoreError::Io {
                                path: parent.to_path_buf(),
                                source,
                            })?;
                        }
                        fs::write(&full, item.rendered_bytes())
                            .map_err(|source| CoreError::Io { path: full, source })?;
                    }
                    written_files.push(change.relative_path.clone());
                }
            }
            SyncActionKind::Remove => {
                if !dry_run && full.is_file() {
                    fs::remove_file(&full)
                        .map_err(|source| CoreError::Io { path: full, source })?;
                }
                removed_files.push(change.relative_path.clone());
            }
            SyncActionKind::ConflictLocalModified => {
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
        if let Some((rel, key_path)) = compound.split_once('#') {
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

    let mut preexisting_config_files = BTreeSet::new();
    let mut merge_results = BTreeMap::new();

    for rel in all_config_files {
        if primary_folder.join(&rel).exists() {
            preexisting_config_files.insert(rel.clone());
        }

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

        let res = merge_config_file(
            primary_folder,
            &rel,
            format,
            &prev_owned,
            file_patches,
            dry_run,
        )?;

        for ch in &res.changes {
            plan.changes.push(PlannedFileChange {
                relative_path: format!("{rel}#{}", ch.key_path),
                action: ch.action.clone(),
                previous_hash: ch.previous_hash.clone(),
                desired_hash: ch.desired_hash.clone(),
                current_disk_hash: ch.current_disk_hash.clone(),
            });
        }
        if res.wrote_file {
            written_files.push(rel.clone());
        }
        for conflict_key in &res.skipped_conflicts {
            skipped_conflicts.push(format!("{rel}#{conflict_key}"));
        }

        merge_results.insert(rel, res);
    }

    // Build updated team lockfile (TeamCommitted entries only), never recording
    // un-written desired hashes for files/keys skipped due to ConflictLocalModified.
    let skipped_set: BTreeSet<&str> = skipped_conflicts.iter().map(String::as_str).collect();
    let mut prev_team_by_path: BTreeMap<&str, (&LockEntry, &str)> = BTreeMap::new();
    for entry in previous_lock.entries.values() {
        for (rel, hash) in &entry.emitted_files {
            prev_team_by_path.insert(rel.as_str(), (entry, hash.as_str()));
        }
    }

    let mut next_entries: BTreeMap<String, LockEntry> = BTreeMap::new();
    let mut handled_paths: BTreeSet<String> = BTreeSet::new();
    for item in desired {
        if item.mode != InjectionMode::TeamCommitted {
            continue;
        }
        if skipped_set.contains(item.target_rel_path.as_str()) {
            if let Some((prev_entry, prev_hash)) =
                prev_team_by_path.get(item.target_rel_path.as_str())
            {
                let entry = next_entries
                    .entry(prev_entry.component_id.clone())
                    .or_insert_with(|| LockEntry {
                        component_id: prev_entry.component_id.clone(),
                        source_id: prev_entry.source_id.clone(),
                        source_url: prev_entry.source_url.clone(),
                        commit_sha: prev_entry.commit_sha.clone(),
                        content_hash: (*prev_hash).to_string(),
                        risk_tier: prev_entry.risk_tier,
                        emitted_files: BTreeMap::new(),
                        owned_config_keys: BTreeMap::new(),
                        origin: prev_entry.origin.clone(),
                    });
                entry
                    .emitted_files
                    .insert(item.target_rel_path.clone(), (*prev_hash).to_string());
                handled_paths.insert(item.target_rel_path.clone());
            }
            continue;
        }
        let hash = sha256_hex(&item.rendered_bytes());
        let entry = next_entries
            .entry(item.component_id.clone())
            .or_insert_with(|| LockEntry {
                component_id: item.component_id.clone(),
                source_id: item.source_id.clone(),
                source_url: item.source_url.clone(),
                commit_sha: item.commit_sha.clone(),
                content_hash: hash.clone(),
                risk_tier: item.risk_tier,
                emitted_files: BTreeMap::new(),
                owned_config_keys: BTreeMap::new(),
                origin: Some(ComponentOrigin::PinnedUpstream {
                    source_id: item.source_id.clone(),
                    plugin_id: None,
                    commit_sha: item.commit_sha.clone(),
                }),
            });
        entry
            .emitted_files
            .insert(item.target_rel_path.clone(), hash);
        handled_paths.insert(item.target_rel_path.clone());
    }

    // Preserve previous lockfile hashes for removed TeamCommitted files skipped as conflicts.
    for (rel, (prev_entry, prev_hash)) in prev_team_by_path {
        if skipped_set.contains(rel) && !handled_paths.contains(rel) {
            let entry = next_entries
                .entry(prev_entry.component_id.clone())
                .or_insert_with(|| LockEntry {
                    component_id: prev_entry.component_id.clone(),
                    source_id: prev_entry.source_id.clone(),
                    source_url: prev_entry.source_url.clone(),
                    commit_sha: prev_entry.commit_sha.clone(),
                    content_hash: prev_hash.to_string(),
                    risk_tier: prev_entry.risk_tier,
                    emitted_files: BTreeMap::new(),
                    owned_config_keys: BTreeMap::new(),
                    origin: prev_entry.origin.clone(),
                });
            entry
                .emitted_files
                .insert(rel.to_string(), prev_hash.to_string());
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
                    let entry = next_entries
                        .entry(prev_entry.component_id.clone())
                        .or_insert_with(|| LockEntry {
                            component_id: prev_entry.component_id.clone(),
                            source_id: prev_entry.source_id.clone(),
                            source_url: prev_entry.source_url.clone(),
                            commit_sha: prev_entry.commit_sha.clone(),
                            content_hash: prev_entry.content_hash.clone(),
                            risk_tier: prev_entry.risk_tier,
                            emitted_files: BTreeMap::new(),
                            owned_config_keys: BTreeMap::new(),
                            origin: prev_entry.origin.clone(),
                        });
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
                let entry = next_entries
                    .entry(patch.component_id.clone())
                    .or_insert_with(|| LockEntry {
                        component_id: patch.component_id.clone(),
                        source_id: patch.source_id.clone(),
                        source_url: patch.source_url.clone(),
                        commit_sha: commit_opt.clone(),
                        content_hash: desired_hash.clone(),
                        risk_tier: patch.risk_tier,
                        emitted_files: BTreeMap::new(),
                        owned_config_keys: BTreeMap::new(),
                        origin: Some(ComponentOrigin::PinnedUpstream {
                            source_id: patch.source_id.clone(),
                            plugin_id: None,
                            commit_sha: commit_opt,
                        }),
                    });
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
                let entry = next_entries
                    .entry(prev_entry.component_id.clone())
                    .or_insert_with(|| LockEntry {
                        component_id: prev_entry.component_id.clone(),
                        source_id: prev_entry.source_id.clone(),
                        source_url: prev_entry.source_url.clone(),
                        commit_sha: prev_entry.commit_sha.clone(),
                        content_hash: prev_entry.content_hash.clone(),
                        risk_tier: prev_entry.risk_tier,
                        emitted_files: BTreeMap::new(),
                        owned_config_keys: BTreeMap::new(),
                        origin: prev_entry.origin.clone(),
                    });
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

    // Collect LocalOverlay paths to keep in `.git/info/exclude`, including overlay-created
    // or overlay-managed config files without clobbering pre-existing tracked files.
    let mut team_files = BTreeSet::new();
    for item in desired {
        if item.mode == InjectionMode::TeamCommitted {
            team_files.insert(item.target_rel_path.clone());
        }
    }
    for entry in next_entries.values() {
        team_files.extend(entry.emitted_files.keys().cloned());
        team_files.extend(entry.owned_config_keys.keys().cloned());
    }

    let mut overlay_path_set: BTreeSet<String> = desired
        .iter()
        .filter(|d| d.mode == InjectionMode::LocalOverlay)
        .map(|d| d.target_rel_path.clone())
        .collect();

    for patch in desired_patches {
        if patch.mode != InjectionMode::LocalOverlay {
            continue;
        }
        let rel = &patch.target_rel_path;
        if team_files.contains(rel) {
            continue;
        }
        let created_by_overlay = !preexisting_config_files.contains(rel);
        let managed_by_overlay =
            prev_managed_excludes.contains(rel) || prev_overlay_keys_by_file.contains_key(rel);
        if created_by_overlay || managed_by_overlay {
            overlay_path_set.insert(rel.clone());
        }
    }

    let overlay_paths: Vec<String> = overlay_path_set.into_iter().collect();

    if !dry_run && resolve_git_info_exclude_path(primary_folder).is_some() {
        sync_git_info_exclude(primary_folder, &overlay_paths)?;
    }

    let updated_lockfile = ProjectLockfile {
        schema_version: 1,
        entries: next_entries,
    };

    Ok(InjectionReport {
        dry_run,
        plan,
        written_files,
        removed_files,
        skipped_conflicts,
        excluded_overlay_paths: overlay_paths,
        updated_lockfile,
    })
}

fn read_managed_git_info_excludes(repo_root: &Path) -> BTreeSet<String> {
    let mut managed = BTreeSet::new();
    let Some(exclude_path) = resolve_git_info_exclude_path(repo_root) else {
        return managed;
    };
    let Ok(existing) = fs::read_to_string(exclude_path) else {
        return managed;
    };
    let mut in_managed = false;
    for line in existing.lines() {
        let t = line.trim();
        if t == EXCLUDE_BEGIN {
            in_managed = true;
            continue;
        }
        if t == EXCLUDE_END {
            in_managed = false;
            continue;
        }
        if in_managed && !t.is_empty() {
            managed.insert(t.to_string());
        }
    }
    managed
}

/// Resolves `<common-git-dir>/info/exclude` for both regular Git repos (`.git/` directory)
/// and linked Git worktrees (`.git` file containing `gitdir:` and optional `commondir`).
fn resolve_git_info_exclude_path(repo_root: &Path) -> Option<PathBuf> {
    let dot_git = repo_root.join(".git");
    if dot_git.is_dir() {
        return Some(dot_git.join("info").join("exclude"));
    }
    if dot_git.is_file() {
        let raw = fs::read_to_string(&dot_git).ok()?;
        let gitdir_raw = raw.lines().find_map(|line| {
            line.trim()
                .strip_prefix("gitdir:")
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })?;
        let gitdir = {
            let p = PathBuf::from(gitdir_raw);
            if p.is_absolute() {
                p
            } else {
                repo_root.join(p)
            }
        };
        let common_dir = {
            let commondir_file = gitdir.join("commondir");
            if commondir_file.is_file() {
                let common_raw = fs::read_to_string(&commondir_file).ok()?;
                let trimmed = common_raw.trim();
                let p = PathBuf::from(trimmed);
                if p.is_absolute() { p } else { gitdir.join(p) }
            } else {
                gitdir
            }
        };
        if common_dir.is_dir() {
            return Some(common_dir.join("info").join("exclude"));
        }
    }
    None
}

/// Idempotently updates the managed Local Overlay block in `<repo>/.git/info/exclude`
/// (or the common git dir's `info/exclude` for linked Git worktrees), preserving all
/// unrelated user entries.
pub fn sync_git_info_exclude(repo_root: &Path, overlay_paths: &[String]) -> CoreResult<PathBuf> {
    let exclude_path = resolve_git_info_exclude_path(repo_root)
        .unwrap_or_else(|| repo_root.join(".git").join("info").join("exclude"));
    let existing = if exclude_path.is_file() {
        fs::read_to_string(&exclude_path).map_err(|source| CoreError::Io {
            path: exclude_path.clone(),
            source,
        })?
    } else {
        String::new()
    };

    let mut kept = Vec::new();
    let mut in_managed = false;
    for line in existing.lines() {
        let t = line.trim();
        if t == EXCLUDE_BEGIN {
            in_managed = true;
            continue;
        }
        if t == EXCLUDE_END {
            in_managed = false;
            continue;
        }
        if !in_managed {
            kept.push(line.to_string());
        }
    }

    while kept.last().is_some_and(|l| l.trim().is_empty()) {
        kept.pop();
    }

    if !overlay_paths.is_empty() {
        if !kept.is_empty() {
            kept.push(String::new());
        }
        kept.push(EXCLUDE_BEGIN.to_string());
        let sorted: BTreeSet<&str> = overlay_paths.iter().map(String::as_str).collect();
        for p in sorted {
            kept.push(p.to_string());
        }
        kept.push(EXCLUDE_END.to_string());
    }

    let mut out = kept.join("\n");
    if !out.is_empty() {
        out.push('\n');
    }

    if let Some(parent) = exclude_path.parent() {
        fs::create_dir_all(parent).map_err(|source| CoreError::Io {
            path: parent.to_path_buf(),
            source,
        })?;
    }
    fs::write(&exclude_path, out).map_err(|source| CoreError::Io {
        path: exclude_path.clone(),
        source,
    })?;
    Ok(exclude_path)
}

pub fn load_manifest(primary_folder: &Path) -> CoreResult<ProjectManifest> {
    let path = primary_folder.join(MANIFEST_REL_PATH);
    let raw = fs::read_to_string(&path).map_err(|source| CoreError::Io { path, source })?;
    Ok(toml::from_str(&raw)?)
}

pub fn save_manifest(primary_folder: &Path, manifest: &ProjectManifest) -> CoreResult<PathBuf> {
    let path = primary_folder.join(MANIFEST_REL_PATH);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|source| CoreError::Io {
            path: parent.to_path_buf(),
            source,
        })?;
    }
    let body = toml::to_string_pretty(manifest)
        .map_err(|e| CoreError::InvalidFrontmatter(format!("failed serializing manifest: {e}")))?;
    fs::write(&path, body).map_err(|source| CoreError::Io {
        path: path.clone(),
        source,
    })?;
    Ok(path)
}

pub fn load_lockfile(primary_folder: &Path) -> CoreResult<ProjectLockfile> {
    let path = primary_folder.join(LOCKFILE_REL_PATH);
    if !path.exists() {
        return Ok(ProjectLockfile {
            schema_version: 1,
            entries: BTreeMap::new(),
        });
    }
    let raw = fs::read_to_string(&path).map_err(|source| CoreError::Io { path, source })?;
    Ok(serde_json::from_str(&raw)?)
}

pub fn save_lockfile(primary_folder: &Path, lockfile: &ProjectLockfile) -> CoreResult<PathBuf> {
    let path = primary_folder.join(LOCKFILE_REL_PATH);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|source| CoreError::Io {
            path: parent.to_path_buf(),
            source,
        })?;
    }
    let body = serde_json::to_string_pretty(lockfile)?;
    fs::write(&path, body).map_err(|source| CoreError::Io {
        path: path.clone(),
        source,
    })?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(prefix: &str) -> PathBuf {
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
}

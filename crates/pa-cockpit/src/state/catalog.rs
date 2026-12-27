//! Catalog filtering, grouping, collision detection, dependency staging, and standalone skills.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

use pa_adapters::{DiscoveredComponent, UpstreamIndex, adapter_for, infer_component_group_label};
use pa_core::{
    ComponentKind, ComponentOrigin, CrossSourceSlugCollision, PlatformTarget, RiskTier,
    detect_cross_source_slug_collisions,
};

use crate::config::{SourceConfig, StandaloneSkillRecord};

use super::Cockpit;
use super::project::ProjectEntry;
use super::types::{
    CreateProjectTab, DEFAULT_CONTEXT_LIMIT, DependencyRecommendation, GroupStagePreview,
    InspectedTarget, OverlayModal,
};

/// Builds a canonical composite selection key (`"<source_id>::<comp_id>"`).
pub fn make_selection_key(source_id: &str, comp_id: &str) -> String {
    format!("{source_id}::{comp_id}")
}

/// Checks whether a component from `source_id` is selected (supports composite keys and legacy bare IDs).
pub fn is_component_selected(project: &ProjectEntry, source_id: &str, comp_id: &str) -> bool {
    let composite = make_selection_key(source_id, comp_id);
    project.selected_ids.contains(&composite) || project.selected_ids.contains(comp_id)
}

/// Checks whether a catalog component declares compatibility with `target`.
/// Components without `supported_platforms` metadata (legacy sources) remain visible on all targets.
pub fn component_matches_platform(comp: &DiscoveredComponent, target: PlatformTarget) -> bool {
    comp.supported_platforms.is_empty() || comp.supported_platforms.contains(&target)
}

fn copy_dir_recursive_safe(src_dir: &Path, dest_dir: &Path) -> Result<(), String> {
    if let Ok(meta) = fs::symlink_metadata(dest_dir)
        && meta.file_type().is_symlink()
    {
        return Err(format!(
            "refusing to write into symlinked destination {}",
            dest_dir.display()
        ));
    }
    fs::create_dir_all(dest_dir).map_err(|e| e.to_string())?;
    let entries = fs::read_dir(src_dir).map_err(|e| e.to_string())?;
    for entry in entries {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if matches!(name_str.as_ref(), ".git" | "__pycache__" | "node_modules") {
            continue;
        }
        let child = entry.path();
        let child_meta = fs::symlink_metadata(&child).map_err(|e| e.to_string())?;
        if child_meta.file_type().is_symlink() {
            continue;
        }
        let target = dest_dir.join(&name);
        if child_meta.is_file() {
            let bytes = pa_core::read_regular_bytes_bounded(
                &child,
                pa_core::fs_guard::MAX_SKILL_BYTES.saturating_mul(4),
            )?;
            pa_core::atomic_write_bytes(&target, &bytes).map_err(|e| e.to_string())?;
        } else if child_meta.is_dir() {
            copy_dir_recursive_safe(&child, &target)?;
        }
    }
    Ok(())
}

struct StagingDir(PathBuf);
impl StagingDir {
    fn create_in(parent: &Path, label: &str) -> Result<Self, String> {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let pid = std::process::id();
        for attempt in 0..32u32 {
            let path = parent.join(format!(".{label}-{pid}-{nanos}-{attempt}.staging"));
            match fs::create_dir(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(err) => return Err(err.to_string()),
            }
        }
        Err(String::from("failed to allocate staging directory"))
    }
    fn path(&self) -> &Path {
        &self.0
    }
}
impl Drop for StagingDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn copy_component_detached(src: &Path, dest_dir: &Path) -> Result<PathBuf, String> {
    let meta = fs::symlink_metadata(src).map_err(|e| e.to_string())?;
    if meta.file_type().is_symlink() {
        return Err(String::from("refusing to detach symlinked source path"));
    }
    if let Ok(dest_meta) = fs::symlink_metadata(dest_dir)
        && dest_meta.file_type().is_symlink()
    {
        return Err(String::from(
            "refusing to detach into symlinked destination",
        ));
    }
    let parent = dest_dir
        .parent()
        .ok_or_else(|| String::from("destination directory has no parent"))?;
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;

    if meta.is_file() {
        let name = src
            .file_name()
            .ok_or_else(|| String::from("source file has no filename"))?;
        fs::create_dir_all(dest_dir).map_err(|e| e.to_string())?;
        let dest_file = dest_dir.join(name);
        let bytes = pa_core::read_regular_bytes_bounded(
            src,
            pa_core::fs_guard::MAX_SKILL_BYTES.saturating_mul(4),
        )?;
        pa_core::atomic_write_bytes(&dest_file, &bytes).map_err(|e| e.to_string())?;
        return Ok(dest_file);
    }
    if meta.is_dir() {
        let staging = StagingDir::create_in(parent, "pa-detach")?;
        let staged_dir = staging.path().join("next");
        copy_dir_recursive_safe(src, &staged_dir)?;
        let backup_dir = staging.path().join("prev");
        let had_existing = match fs::symlink_metadata(dest_dir) {
            Ok(m) if m.file_type().is_symlink() => {
                return Err(String::from("refusing to overwrite symlinked destination"));
            }
            Ok(m) if m.is_dir() => true,
            Ok(_) => {
                return Err(String::from(
                    "detach destination exists and is not a directory",
                ));
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => false,
            Err(err) => return Err(err.to_string()),
        };
        if had_existing {
            fs::rename(dest_dir, &backup_dir).map_err(|e| e.to_string())?;
        }
        if let Err(err) = fs::rename(&staged_dir, dest_dir) {
            if had_existing {
                let _ = fs::rename(&backup_dir, dest_dir);
            }
            return Err(err.to_string());
        }
        let skill_md = dest_dir.join("SKILL.md");
        if skill_md.is_file() {
            return Ok(skill_md);
        }
        return Ok(dest_dir.to_path_buf());
    }
    Err(String::from("unsupported source file type"))
}

impl Cockpit {
    pub fn resolve_component(
        &self,
        key: &str,
    ) -> Option<(&SourceConfig, &Path, &UpstreamIndex, &DiscoveredComponent)> {
        if let Some((source_id, comp_id)) = key.split_once("::") {
            let src = self.sources.iter().find(|s| s.id == source_id)?;
            let root = self.source_roots.get(source_id)?.as_path();
            let idx = self.source_indices.get(source_id)?;
            let comp = idx.components.iter().find(|c| c.id == comp_id)?;
            return Some((src, root, idx, comp));
        }
        for (source_id, idx) in &self.source_indices {
            if let Some(comp) = idx.components.iter().find(|c| c.id == key) {
                let src = self.sources.iter().find(|s| &s.id == source_id)?;
                let root = self.source_roots.get(source_id)?.as_path();
                return Some((src, root, idx, comp));
            }
        }
        None
    }

    pub fn missing_selection<'a>(&self, project: &'a ProjectEntry) -> Option<&'a str> {
        project
            .selected_ids
            .iter()
            .find(|key| self.resolve_component(key).is_none())
            .map(String::as_str)
    }

    pub fn filtered_components(&self) -> Vec<&DiscoveredComponent> {
        let q = self.search_query.trim().to_ascii_lowercase();
        self.source_indices
            .iter()
            .filter(|(src_id, _)| {
                self.source_filter
                    .as_deref()
                    .is_none_or(|f| f == src_id.as_str())
            })
            .flat_map(|(_, idx)| idx.components.iter())
            .filter(|c| {
                let kind_match = match self.kind_filter {
                    None => true,
                    Some(ComponentKind::Hook | ComponentKind::Command) => {
                        matches!(c.kind, ComponentKind::Hook | ComponentKind::Command)
                    }
                    Some(kind) => c.kind == kind,
                };
                let platform_match = self
                    .platform_filter
                    .is_none_or(|target| component_matches_platform(c, target));
                kind_match
                    && platform_match
                    && (q.is_empty()
                        || c.id.to_ascii_lowercase().contains(&q)
                        || c.source_id.to_ascii_lowercase().contains(&q)
                        || c.plugin_id
                            .as_deref()
                            .is_some_and(|p| p.to_ascii_lowercase().contains(&q))
                        || c.description.to_ascii_lowercase().contains(&q))
            })
            .collect()
    }

    /// Groups multi-component plugins (by `plugin_id` when declared, else folder category)
    /// for structured large-pack browsing and guarded staging.
    pub fn multi_component_plugins(&self) -> Vec<(String, Vec<&DiscoveredComponent>)> {
        let mut groups: BTreeMap<String, Vec<&DiscoveredComponent>> = BTreeMap::new();
        for comp in self.filtered_components() {
            let label = infer_component_group_label(comp);
            let group_key = make_selection_key(&comp.source_id, &label);
            groups.entry(group_key).or_default().push(comp);
        }
        groups
            .into_iter()
            .filter(|(_, items)| items.len() > 1)
            .collect()
    }

    /// Detects cross-source `(kind, slug)` collisions among `project`'s selected components.
    pub fn cross_source_collisions_for(
        &self,
        project: &ProjectEntry,
    ) -> Vec<CrossSourceSlugCollision> {
        let (_, target_keys) = self.resolve_selected_with_deps(project);
        let mut entries = Vec::new();
        for key in &target_keys {
            if let Some((src, _, _, comp)) = self.resolve_component(key) {
                entries.push((src.id.clone(), comp.kind, comp.id.clone()));
            }
        }
        detect_cross_source_slug_collisions(&entries)
    }

    /// Detects cross-source `(kind, slug)` collisions among the active project's selected components.
    pub fn active_cross_source_collisions(&self) -> Vec<CrossSourceSlugCollision> {
        let Some(project) = self.active_project() else {
            return Vec::new();
        };
        self.cross_source_collisions_for(project)
    }

    /// Builds a dry-run preview before staging all compatible components in a group.
    pub fn compute_group_stage_preview(&self, group_key: &str) -> Option<GroupStagePreview> {
        let project = self.active_project()?;
        let adapter = adapter_for(project.target_platform);
        let (_, items) = self
            .multi_component_plugins()
            .into_iter()
            .find(|(k, _)| k == group_key)?;
        let label = group_key
            .split_once("::")
            .map(|(_, l)| l.to_string())
            .unwrap_or_else(|| group_key.to_string());

        let (_, current_budget, _) = self.compute_preview();
        let current_tokens = current_budget.total_active_tokens;

        let mut simulated_entries: Vec<(String, ComponentKind, String)> = Vec::new();
        for existing in &project.selected_ids {
            if let Some((src, _, _, comp)) = self.resolve_component(existing) {
                simulated_entries.push((src.id.clone(), comp.kind, comp.id.clone()));
            }
        }

        let mut candidate_keys = Vec::new();
        let mut skipped_unsupported = Vec::new();
        let mut tier1_or_higher_ids = Vec::new();
        let mut incremental_tokens = 0usize;

        for comp in items {
            let key = make_selection_key(&comp.source_id, &comp.id);
            let already =
                project.selected_ids.contains(&key) || project.selected_ids.contains(&comp.id);
            if already {
                continue;
            }
            if adapter.unsupported_reason(comp.kind).is_some() {
                skipped_unsupported.push(comp.id.clone());
                continue;
            }
            if comp.risk_tier != RiskTier::Tier0Declarative {
                tier1_or_higher_ids.push(comp.id.clone());
            }
            incremental_tokens += comp.estimated_tokens;
            simulated_entries.push((comp.source_id.clone(), comp.kind, comp.id.clone()));
            candidate_keys.push(key);
        }

        let collision_ids: Vec<String> = detect_cross_source_slug_collisions(&simulated_entries)
            .into_iter()
            .map(|c| c.slug)
            .collect();
        let projected_total_tokens = current_tokens + incremental_tokens;
        let budget_limit = project.budget_limit;
        let over_budget = projected_total_tokens > budget_limit;

        Some(GroupStagePreview {
            group_key: group_key.to_string(),
            label,
            candidate_keys,
            skipped_unsupported,
            tier1_or_higher_ids,
            collision_ids,
            incremental_tokens,
            projected_total_tokens,
            budget_limit,
            over_budget,
        })
    }

    /// Computes missing transitive skill dependencies and incremental token cost for `key`.
    pub fn compute_dependency_recommendations(
        &self,
        key: &str,
    ) -> Option<DependencyRecommendation> {
        let project = self.active_project()?;
        let (src, _, idx, comp) = self.resolve_component(key)?;
        if comp.kind != ComponentKind::Skill {
            return None;
        }
        let graph = idx.to_skill_graph();
        let gp = graph
            .preview_selection(std::slice::from_ref(&comp.id))
            .ok()?;
        let mut missing_deps = Vec::new();
        let mut incremental_tokens = 0usize;
        for dep_id in &gp.transitive_additions {
            let dep_key = make_selection_key(&src.id, dep_id);
            let already =
                project.selected_ids.contains(&dep_key) || project.selected_ids.contains(dep_id);
            if already {
                continue;
            }
            if let Some(dep_comp) = idx
                .components
                .iter()
                .find(|c| c.kind == ComponentKind::Skill && &c.id == dep_id)
            {
                incremental_tokens += dep_comp.estimated_tokens;
                missing_deps.push((dep_key, dep_comp.id.clone(), dep_comp.estimated_tokens));
            }
        }
        if missing_deps.is_empty() {
            return None;
        }
        let (_, current_budget, _) = self.compute_preview();
        let projected_total_tokens = current_budget.total_active_tokens + incremental_tokens;
        let budget_limit = project.budget_limit;
        Some(DependencyRecommendation {
            root_key: key.to_string(),
            root_id: comp.id.clone(),
            missing_deps,
            incremental_tokens,
            projected_total_tokens,
            budget_limit,
            over_budget: projected_total_tokens > budget_limit,
        })
    }

    pub fn standalone_skills_dir(&self) -> Option<PathBuf> {
        self.config_path
            .as_deref()
            .and_then(Path::parent)
            .filter(|p| !p.as_os_str().is_empty())
            .map(|dir| dir.join("standalone-skills"))
    }

    pub fn save_standalone_skill(&mut self, key: &str, detach: bool) {
        let Some((src_id, comp_id, comp_kind, plugin_id, commit_sha, src_path)) =
            self.resolve_component(key).map(|(_, root, idx, comp)| {
                (
                    comp.source_id.clone(),
                    comp.id.clone(),
                    comp.kind,
                    comp.plugin_id.clone(),
                    idx.commit_sha.clone(),
                    root.join(&comp.relative_path),
                )
            })
        else {
            self.set_status(
                format!("Component '{key}' not found in indexed sources."),
                true,
            );
            return;
        };

        let pinned_origin = ComponentOrigin::PinnedUpstream {
            source_id: src_id.clone(),
            plugin_id,
            commit_sha,
        };

        let (origin, local_path) = if detach {
            let Some(base_dir) = self.standalone_skills_dir() else {
                self.set_status("No config directory available for detached copy.", true);
                return;
            };
            let is_single_normal = |seg: &str| {
                let mut comps = Path::new(seg).components();
                matches!(comps.next(), Some(Component::Normal(_))) && comps.next().is_none()
            };
            if !is_single_normal(&src_id) || !is_single_normal(&comp_id) {
                self.set_status(
                    format!("Refusing to detach unsafe identifier '{src_id}::{comp_id}'."),
                    true,
                );
                return;
            }
            let copy_src = if comp_kind == ComponentKind::Skill
                && src_path.is_file()
                && src_path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.eq_ignore_ascii_case("SKILL.md"))
            {
                src_path.parent().unwrap_or(src_path.as_path())
            } else {
                src_path.as_path()
            };
            let dest_dir = base_dir.join(&src_id).join(&comp_id);
            match copy_component_detached(copy_src, &dest_dir) {
                Ok(dest) => (
                    pinned_origin.detach(&comp_id),
                    Some(dest.to_string_lossy().into_owned()),
                ),
                Err(err) => {
                    self.set_status(format!("Failed detaching '{comp_id}': {err}"), true);
                    return;
                }
            }
        } else {
            (pinned_origin, None)
        };

        let label = if origin.is_detached() {
            format!("Saved '{comp_id}' as detached local standalone skill")
        } else {
            format!("Saved '{comp_id}' as pinned upstream standalone skill")
        };

        if let Some(existing) = self
            .standalone_skills
            .iter_mut()
            .find(|r| r.id == comp_id && r.source_id == src_id)
        {
            existing.origin = origin;
            existing.local_path = local_path;
        } else {
            self.standalone_skills.push(StandaloneSkillRecord {
                id: comp_id,
                source_id: src_id,
                origin,
                local_path,
            });
        }
        self.persist();
        self.set_status(label, false);
    }

    /// Converts an existing pinned standalone skill record into a detached local copy.
    pub fn detach_standalone_skill(&mut self, id: &str, source_id: &str) {
        let Some(idx) = self
            .standalone_skills
            .iter()
            .position(|r| r.id == id && r.source_id == source_id)
        else {
            return;
        };
        if self.standalone_skills[idx].origin.is_detached() {
            return;
        }
        let key = make_selection_key(
            &self.standalone_skills[idx].source_id,
            &self.standalone_skills[idx].id,
        );
        self.save_standalone_skill(&key, true);
    }

    pub fn toggle_component_unchecked(&mut self, key: &str) {
        let bare_id = key.split_once("::").map(|(_, comp_id)| comp_id);
        let mut added = false;
        if let Some(p) = self.active_project_mut() {
            let removed_composite = p.selected_ids.remove(key);
            let removed_bare = bare_id.is_some_and(|b| p.selected_ids.remove(b));
            if !removed_composite && !removed_bare {
                p.selected_ids.insert(key.to_string());
                added = true;
            }
            p.last_report = None;
            p.last_multi_report = None;
        }
        if added {
            self.pending_dep_recommendations = self.compute_dependency_recommendations(key);
        } else if self
            .pending_dep_recommendations
            .as_ref()
            .is_some_and(|r| r.root_key == key)
        {
            self.pending_dep_recommendations = None;
        }
        if self.resolve_component(key).is_some()
            && !self.inspected_file.as_ref().is_some_and(|f| f.dirty)
        {
            self.open_inspected_target(InspectedTarget::Catalog(key.to_string()));
        }
        self.refresh_active_project_inventory();
        self.persist();
    }

    pub(super) fn handle_request_toggle_component(&mut self, id: String) {
        if self.projects.is_empty() {
            self.set_status("Create a project before injecting components.", true);
            self.create_tab = CreateProjectTab::LocalMachine;
            self.draft_folders.clear();
            self.draft_folder_input.clear();
            self.overlay = OverlayModal::CreateProject;
            return;
        }
        let already_selected = self.active_project().is_some_and(|p| {
            p.selected_ids.contains(&id)
                || id
                    .split_once("::")
                    .is_some_and(|(_, bare)| p.selected_ids.contains(bare))
        });
        if already_selected {
            self.toggle_component_unchecked(&id);
            return;
        }
        let resolved = self
            .resolve_component(&id)
            .map(|(_, _, _, c)| (c.id.clone(), c.kind, c.risk_tier));
        if let Some((comp_id, kind, _)) = &resolved
            && let Some(project) = self.active_project()
            && let Some(reason) = adapter_for(project.target_platform).unsupported_reason(*kind)
        {
            self.set_status(
                format!(
                    "'{comp_id}' is unsupported on {}: {reason}",
                    project.target_platform.as_str()
                ),
                true,
            );
            return;
        }
        match resolved.map(|(_, _, risk)| risk) {
            Some(RiskTier::Tier1Executable) if self.prompt_tier1 => {
                self.overlay = OverlayModal::Tier1Approval(id);
            }
            Some(RiskTier::Tier2Runtime) => {
                self.overlay = OverlayModal::Tier2Bootstrap(id);
            }
            _ => self.toggle_component_unchecked(&id),
        }
    }

    pub(super) fn handle_request_stage_group(&mut self, group_key: String) {
        if self.projects.is_empty() {
            self.set_status("Create a project before staging a group.", false);
            self.overlay = OverlayModal::CreateProject;
            return;
        }
        if let Some(preview) = self.compute_group_stage_preview(&group_key) {
            if preview.candidate_keys.is_empty() {
                self.set_status(
                    format!(
                        "No additional compatible items to stage in '{}'.",
                        preview.label
                    ),
                    false,
                );
            } else {
                self.overlay = OverlayModal::GroupStageConfirm(preview);
            }
        }
    }

    pub(super) fn handle_confirm_stage_group(&mut self, group_key: String) {
        if let Some(preview) = self.compute_group_stage_preview(&group_key) {
            let count = preview.candidate_keys.len();
            if let Some(p) = self.active_project_mut() {
                for key in &preview.candidate_keys {
                    p.selected_ids.insert(key.clone());
                }
                p.last_report = None;
                p.last_multi_report = None;
            }
            self.overlay = OverlayModal::None;
            self.refresh_active_project_inventory();
            self.persist();
            self.set_status(
                format!(
                    "Staged {count} component(s) from '{}' (~{} tok added).",
                    preview.label, preview.incremental_tokens
                ),
                false,
            );
        } else {
            self.overlay = OverlayModal::None;
        }
    }

    pub(super) fn handle_stage_recommended_dependencies(&mut self) {
        if let Some(rec) = self.pending_dep_recommendations.take() {
            let target_platform = self.active_project().map(|p| p.target_platform);
            let mut staged = 0usize;
            let mut skipped_unsupported = 0usize;
            let mut gated_key: Option<(String, RiskTier)> = None;
            let mut remaining_deps: Vec<(String, String, usize)> = Vec::new();
            let mut iter = rec.missing_deps.iter();
            while let Some((dep_key, dep_id, dep_tokens)) = iter.next() {
                let resolved = self
                    .resolve_component(dep_key)
                    .map(|(_, _, _, c)| (c.kind, c.risk_tier));
                if let (Some(plat), Some((kind, _))) = (target_platform, resolved)
                    && adapter_for(plat).unsupported_reason(kind).is_some()
                {
                    skipped_unsupported += 1;
                    continue;
                }
                match resolved.map(|(_, r)| r) {
                    Some(RiskTier::Tier1Executable) if self.prompt_tier1 => {
                        gated_key = Some((dep_key.clone(), RiskTier::Tier1Executable));
                        remaining_deps.push((dep_key.clone(), dep_id.clone(), *dep_tokens));
                        remaining_deps.extend(iter.cloned());
                        break;
                    }
                    Some(RiskTier::Tier2Runtime) => {
                        gated_key = Some((dep_key.clone(), RiskTier::Tier2Runtime));
                        remaining_deps.push((dep_key.clone(), dep_id.clone(), *dep_tokens));
                        remaining_deps.extend(iter.cloned());
                        break;
                    }
                    _ => {
                        if let Some(p) = self.active_project_mut() {
                            p.selected_ids.insert(dep_key.clone());
                            p.last_report = None;
                            p.last_multi_report = None;
                        }
                        staged += 1;
                    }
                }
            }
            self.refresh_active_project_inventory();
            if !remaining_deps.is_empty() {
                let incremental_tokens: usize = remaining_deps.iter().map(|(_, _, t)| *t).sum();
                let budget_limit = self
                    .active_project()
                    .map(|p| p.budget_limit)
                    .unwrap_or(DEFAULT_CONTEXT_LIMIT);
                self.pending_dep_recommendations = Some(DependencyRecommendation {
                    root_key: rec.root_key,
                    root_id: rec.root_id.clone(),
                    missing_deps: remaining_deps,
                    incremental_tokens,
                    projected_total_tokens: self.preview_cache.budget.total_active_tokens
                        + incremental_tokens,
                    budget_limit,
                    over_budget: self.preview_cache.budget.total_active_tokens + incremental_tokens
                        > budget_limit,
                });
            }
            self.persist();
            if let Some((key, RiskTier::Tier1Executable)) = gated_key {
                self.overlay = OverlayModal::Tier1Approval(key);
            } else if let Some((key, RiskTier::Tier2Runtime)) = gated_key {
                self.overlay = OverlayModal::Tier2Bootstrap(key);
            } else if skipped_unsupported > 0 {
                self.set_status(
                    format!(
                        "Staged {staged} recommended dependency(ies) for '{}' ({skipped_unsupported} unsupported skipped).",
                        rec.root_id
                    ),
                    false,
                );
            } else {
                self.set_status(
                    format!(
                        "Staged {staged} recommended dependency(ies) for '{}'.",
                        rec.root_id
                    ),
                    false,
                );
            }
        }
    }
}

#[cfg(test)]
mod detach_tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn copy_component_detached_refuses_symlink_destination() {
        let base = StagingDir::create_in(&std::env::temp_dir(), "pa-cockpit-detach-test").unwrap();
        let src = base.path().join("src-skill");
        let outside = base.path().join("outside");
        fs::create_dir_all(&src).unwrap();
        fs::create_dir_all(&outside).unwrap();
        fs::write(src.join("SKILL.md"), "---\nname: s\ndescription: d\n---\n").unwrap();

        let dest = base.path().join("dest");
        std::os::unix::fs::symlink(&outside, &dest).unwrap();
        assert!(copy_component_detached(&src, &dest).is_err());
        assert!(!outside.join("SKILL.md").exists());
    }
}

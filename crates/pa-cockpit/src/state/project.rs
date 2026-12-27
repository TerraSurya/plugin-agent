//! Project records, disk sync cache refresh, inventory filtering, and project CRUD.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use pa_adapters::{adapter_for, scan_project_inventory};
use pa_core::{
    ComponentKind, ComponentOwnership, FolderRole, InjectionMode, InjectionReport,
    InjectionStrategy, MemberFolderKind, MultiTargetInjectionReport, NativeCollisionWarning,
    NativeComponentEntry, OwnedKeyEntry, PlatformTarget, ProjectInventory, ProjectLockfile,
    SlugCollisionStrategy, classify_member_folders, decode_overlay_config_key, load_lockfile,
    resolve_effective_slug, sha256_hex,
};

use crate::config::{self, PersistedProject};

use super::Cockpit;
use super::sync::check_owned_config_keys_drift;
use super::types::{
    DEFAULT_CONTEXT_LIMIT, InspectedTarget, InventoryOriginFilter, InventoryPlatformFilter,
    MainView, OverlayModal, SyncStateCache,
};

/// Returns a concise folder attribution label for a scanned project entry.
pub fn folder_attribution_label(role: &FolderRole) -> String {
    match role {
        FolderRole::Primary => String::from("Primary"),
        FolderRole::MonorepoSubfolder { rel_glob } => {
            let trimmed = rel_glob.trim_end_matches("/**");
            format!("Member: {trimmed}")
        }
        FolderRole::ExternalTarget { root } => {
            let name = root
                .file_name()
                .and_then(|n| n.to_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("external");
            format!("Member: {name}")
        }
    }
}

/// Returns collision warnings affecting a specific disk inventory entry.
pub fn entry_collisions<'a>(
    project: &'a ProjectEntry,
    entry: &NativeComponentEntry,
) -> Vec<&'a NativeCollisionWarning> {
    project
        .cached_inventory
        .collisions
        .iter()
        .filter(|w| {
            let same_root = w.target_root == entry.folder_root;
            let exact_rel = w.relative_path == entry.relative_path;
            let other_rel = w.other_path.as_deref() == Some(entry.relative_path.as_str());
            (same_root && (exact_rel || other_rel))
                || (matches!(entry.folder_role, FolderRole::Primary)
                    && other_rel
                    && w.kind == pa_core::NativeCollisionKind::MonorepoFolderOverlap)
        })
        .collect()
}

/// Checks whether a disk inventory entry has either a collision warning or a local-edit conflict.
pub fn entry_has_conflict(project: &ProjectEntry, entry: &NativeComponentEntry) -> bool {
    project
        .sync_state_cache
        .disk_conflicts
        .contains(&(entry.folder_root.clone(), entry.relative_path.clone()))
        || !entry_collisions(project, entry).is_empty()
}

/// Lists unique `(folder_root, label)` options available for filtering the active project inventory.
pub fn inventory_folder_options(project: &ProjectEntry) -> Vec<(PathBuf, String)> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    let primary_path = config::expand_tilde(project.primary_folder.trim());
    seen.insert(primary_path.clone());
    out.push((primary_path, String::from("Primary")));

    for entry in &project.cached_inventory.components {
        if seen.insert(entry.folder_root.clone()) {
            out.push((
                entry.folder_root.clone(),
                folder_attribution_label(&entry.folder_role),
            ));
        }
    }
    out
}

#[derive(Debug, Clone)]
pub struct ProjectEntry {
    pub name: String,
    pub pinned: bool,
    pub primary_folder: String,
    pub member_folders: Vec<String>,
    pub scope_glob: String,
    pub injection_mode: InjectionMode,
    pub injection_strategy: InjectionStrategy,
    pub target_platform: PlatformTarget,
    pub selected_ids: BTreeSet<String>,
    pub budget_limit: usize,
    pub overlay_hashes: BTreeMap<String, BTreeMap<String, String>>,
    pub cached_lockfile: Option<ProjectLockfile>,
    pub cached_disk_conflicts: BTreeSet<String>,
    pub sync_state_cache: SyncStateCache,
    pub cached_inventory: ProjectInventory,
    pub last_report: Option<InjectionReport>,
    pub last_multi_report: Option<MultiTargetInjectionReport>,
}

impl ProjectEntry {
    pub fn new(name: impl Into<String>, primary_folder: impl Into<String>, pinned: bool) -> Self {
        let mut entry = Self {
            name: name.into(),
            pinned,
            primary_folder: primary_folder.into(),
            member_folders: Vec::new(),
            scope_glob: String::new(),
            injection_mode: InjectionMode::TeamCommitted,
            injection_strategy: InjectionStrategy::ManagedCopy,
            target_platform: PlatformTarget::Antigravity,
            selected_ids: BTreeSet::new(),
            budget_limit: DEFAULT_CONTEXT_LIMIT,
            overlay_hashes: BTreeMap::new(),
            cached_lockfile: None,
            cached_disk_conflicts: BTreeSet::new(),
            sync_state_cache: SyncStateCache::default(),
            cached_inventory: ProjectInventory::default(),
            last_report: None,
            last_multi_report: None,
        };
        entry.refresh_disk_sync_cache();
        entry
    }

    pub(crate) fn from_persisted(p: PersistedProject) -> Self {
        let mut entry = Self {
            name: p.name,
            pinned: p.pinned,
            primary_folder: p.primary_folder,
            member_folders: p.member_folders,
            scope_glob: p.scope_glob,
            injection_mode: p.injection_mode,
            injection_strategy: p.injection_strategy,
            target_platform: p.target_platform,
            selected_ids: p.selected_ids,
            budget_limit: if p.budget_limit == 0 {
                DEFAULT_CONTEXT_LIMIT
            } else {
                p.budget_limit
            },
            overlay_hashes: p.overlay_hashes,
            cached_lockfile: None,
            cached_disk_conflicts: BTreeSet::new(),
            sync_state_cache: SyncStateCache::default(),
            cached_inventory: ProjectInventory::default(),
            last_report: None,
            last_multi_report: None,
        };
        entry.refresh_disk_sync_cache();
        entry
    }

    /// Reloads `.plugin-agent/lock.json` and detects any locally modified emitted files
    /// or missing/drifted owned config keys on disk across primary and external member folders.
    pub fn refresh_disk_sync_cache(&mut self) {
        let primary_path = config::expand_tilde(self.primary_folder.trim());
        let member_paths: Vec<PathBuf> = self
            .member_folders
            .iter()
            .map(|m| config::expand_tilde(m.trim()))
            .collect();
        let mut roots = vec![(primary_path.clone(), true)];
        for (_, kind) in classify_member_folders(&primary_path, &member_paths) {
            if let MemberFolderKind::ExternalTarget { root, .. } = kind
                && !roots.iter().any(|(r, _)| r == &root)
            {
                roots.push((root, false));
            }
        }

        self.cached_lockfile = load_lockfile(&primary_path).ok();
        self.cached_disk_conflicts.clear();
        self.sync_state_cache.disk_conflicts.clear();
        self.sync_state_cache.present_disk_paths.clear();
        self.sync_state_cache.synced_gateway_roots.clear();
        let mut missing_paths = BTreeSet::new();

        if let Some((rel, format)) = adapter_for(self.target_platform)
            .config_target_for(&primary_path, ComponentKind::McpServer)
        {
            let full = primary_path.join(&rel);
            if let Ok(raw) =
                pa_core::read_regular_file_utf8_bounded(&full, pa_core::fs_guard::MAX_SKILL_BYTES)
            {
                self.sync_state_cache.synced_gateway_roots =
                    pa_adapters::extract_mcp_gateway_roots(&raw, format);
            }
        }

        match self.injection_mode {
            InjectionMode::TeamCommitted => {
                for (root, is_primary) in &roots {
                    let lockfile = if *is_primary {
                        self.cached_lockfile.as_ref().cloned()
                    } else {
                        load_lockfile(root).ok()
                    };
                    let Some(lockfile) = lockfile else {
                        continue;
                    };
                    for entry in lockfile.entries.values() {
                        for (rel_path, expected_hash) in &entry.emitted_files {
                            let full = root.join(rel_path);
                            if full.exists() {
                                if *is_primary {
                                    self.sync_state_cache
                                        .present_disk_paths
                                        .insert(rel_path.clone());
                                }
                                if let Ok(bytes) = pa_core::read_regular_bytes_bounded(
                                    &full,
                                    pa_core::fs_guard::MAX_SKILL_BYTES.saturating_mul(4),
                                ) && sha256_hex(&bytes) != *expected_hash
                                {
                                    self.sync_state_cache
                                        .disk_conflicts
                                        .insert((root.clone(), rel_path.clone()));
                                    if *is_primary {
                                        self.cached_disk_conflicts.insert(rel_path.clone());
                                    }
                                }
                            } else {
                                missing_paths.insert(rel_path.clone());
                            }
                        }
                        for (rel_path, owned_keys) in &entry.owned_config_keys {
                            if root.join(rel_path).exists() {
                                if *is_primary {
                                    self.sync_state_cache
                                        .present_disk_paths
                                        .insert(rel_path.clone());
                                }
                            } else {
                                missing_paths.insert(rel_path.clone());
                            }
                            let mut local_conflicts = BTreeSet::new();
                            check_owned_config_keys_drift(
                                root,
                                rel_path,
                                owned_keys,
                                &mut local_conflicts,
                            );
                            for c in local_conflicts {
                                self.sync_state_cache
                                    .disk_conflicts
                                    .insert((root.clone(), c.clone()));
                                if *is_primary {
                                    self.cached_disk_conflicts.insert(c);
                                }
                            }
                        }
                    }
                }
            }
            InjectionMode::LocalOverlay => {
                for (root, is_primary) in &roots {
                    let target_key = root.to_string_lossy().into_owned();
                    let Some(hashes) = self.overlay_hashes.get(&target_key) else {
                        continue;
                    };
                    let mut grouped_keys: BTreeMap<String, Vec<OwnedKeyEntry>> = BTreeMap::new();
                    for (raw_key, expected_hash) in hashes {
                        let decoded =
                            decode_overlay_config_key(raw_key).or_else(|| raw_key.split_once('#'));
                        if let Some((config_rel, key_path)) = decoded {
                            if root.join(config_rel).exists() {
                                if *is_primary {
                                    self.sync_state_cache
                                        .present_disk_paths
                                        .insert(config_rel.to_string());
                                }
                            } else {
                                missing_paths.insert(config_rel.to_string());
                            }
                            grouped_keys
                                .entry(config_rel.to_string())
                                .or_default()
                                .push(OwnedKeyEntry {
                                    key_path: key_path.to_string(),
                                    value_hash: expected_hash.clone(),
                                });
                        } else {
                            let full = root.join(raw_key);
                            if full.exists() {
                                if *is_primary {
                                    self.sync_state_cache
                                        .present_disk_paths
                                        .insert(raw_key.clone());
                                }
                                if let Ok(bytes) = pa_core::read_regular_bytes_bounded(
                                    &full,
                                    pa_core::fs_guard::MAX_SKILL_BYTES.saturating_mul(4),
                                ) && sha256_hex(&bytes) != *expected_hash
                                {
                                    self.sync_state_cache
                                        .disk_conflicts
                                        .insert((root.clone(), raw_key.clone()));
                                    if *is_primary {
                                        self.cached_disk_conflicts.insert(raw_key.clone());
                                    }
                                }
                            } else {
                                missing_paths.insert(raw_key.clone());
                            }
                        }
                    }
                    for (config_rel, owned_keys) in grouped_keys {
                        let mut local_conflicts = BTreeSet::new();
                        check_owned_config_keys_drift(
                            root,
                            &config_rel,
                            &owned_keys,
                            &mut local_conflicts,
                        );
                        for c in local_conflicts {
                            self.sync_state_cache
                                .disk_conflicts
                                .insert((root.clone(), c.clone()));
                            if *is_primary {
                                self.cached_disk_conflicts.insert(c);
                            }
                        }
                    }
                }
            }
        }
        for missing in missing_paths {
            self.sync_state_cache.present_disk_paths.remove(&missing);
        }
    }

    pub(crate) fn to_persisted(&self) -> PersistedProject {
        PersistedProject {
            name: self.name.clone(),
            pinned: self.pinned,
            primary_folder: self.primary_folder.clone(),
            member_folders: self.member_folders.clone(),
            scope_glob: self.scope_glob.clone(),
            injection_mode: self.injection_mode,
            injection_strategy: self.injection_strategy,
            target_platform: self.target_platform,
            selected_ids: self.selected_ids.clone(),
            budget_limit: self.budget_limit,
            overlay_hashes: self.overlay_hashes.clone(),
        }
    }
}

impl ProjectEntry {
    pub fn primary_path(&self) -> PathBuf {
        config::expand_tilde(self.primary_folder.trim())
    }

    pub fn member_paths(&self) -> Vec<PathBuf> {
        self.member_folders
            .iter()
            .map(|m| config::expand_tilde(m.trim()))
            .collect()
    }
}

impl Cockpit {
    pub fn active_project(&self) -> Option<&ProjectEntry> {
        self.projects.get(self.active_project_idx)
    }

    pub fn active_project_mut(&mut self) -> Option<&mut ProjectEntry> {
        self.projects.get_mut(self.active_project_idx)
    }

    pub fn resolve_inspected_inventory(&self) -> Option<&NativeComponentEntry> {
        let Some(InspectedTarget::Inventory {
            folder_root,
            relative_path,
        }) = &self.inspected_id
        else {
            return None;
        };
        let project = self.active_project()?;
        project
            .cached_inventory
            .components
            .iter()
            .find(|c| &c.folder_root == folder_root && &c.relative_path == relative_path)
    }

    pub fn compute_desired_collision_targets(
        &self,
        project: &ProjectEntry,
    ) -> Vec<(PathBuf, String, String)> {
        if project.selected_ids.is_empty() || self.source_indices.is_empty() {
            return Vec::new();
        }
        let primary_path = config::expand_tilde(project.primary_folder.trim());
        let member_paths: Vec<PathBuf> = project
            .member_folders
            .iter()
            .map(|m| config::expand_tilde(m.trim()))
            .collect();
        let mut target_roots = vec![primary_path.clone()];
        for (_, kind) in classify_member_folders(&primary_path, &member_paths) {
            if let MemberFolderKind::ExternalTarget { root, .. } = kind
                && !target_roots.contains(&root)
            {
                target_roots.push(root);
            }
        }

        let colliding_pairs: BTreeSet<(ComponentKind, String)> = if self.namespace_colliding_slugs {
            self.cross_source_collisions_for(project)
                .into_iter()
                .map(|c| (c.kind, c.slug))
                .collect()
        } else {
            BTreeSet::new()
        };
        let adapter = adapter_for(project.target_platform);
        let (_, target_keys) = self.resolve_selected_with_deps(project);
        let use_gateway = project.injection_strategy == InjectionStrategy::McpGateway;
        let mut desired = Vec::new();
        for key in &target_keys {
            let Some((src, _, _, comp)) = self.resolve_component(key) else {
                continue;
            };
            if use_gateway && comp.kind == ComponentKind::Skill {
                continue;
            }
            let is_colliding = colliding_pairs.contains(&(comp.kind, comp.id.clone()));
            let effective_slug = if self.namespace_colliding_slugs {
                resolve_effective_slug(
                    &src.id,
                    &comp.id,
                    is_colliding,
                    SlugCollisionStrategy::PrefixWithSourceId,
                )
            } else {
                comp.id.clone()
            };
            let Some(rel) = adapter
                .target_path_for(Path::new(""), comp.kind, &effective_slug)
                .or_else(|| {
                    adapter
                        .config_target_for(&primary_path, comp.kind)
                        .map(|(p, _)| p)
                })
            else {
                continue;
            };
            let rel_posix = rel.to_string_lossy().replace('\\', "/");
            for root in &target_roots {
                desired.push((root.clone(), effective_slug.clone(), rel_posix.clone()));
            }
        }
        desired
    }

    /// Runs a strictly read-only native scan for project `idx` and caches the inventory
    /// and collision warnings on the `ProjectEntry`.
    pub fn refresh_project_inventory(&mut self, idx: usize) {
        let Some(project_snapshot) = self.projects.get(idx).cloned() else {
            return;
        };
        let primary_path = config::expand_tilde(project_snapshot.primary_folder.trim());
        let member_paths: Vec<PathBuf> = project_snapshot
            .member_folders
            .iter()
            .map(|m| config::expand_tilde(m.trim()))
            .collect();
        let desired_targets = self.compute_desired_collision_targets(&project_snapshot);
        let inventory = scan_project_inventory(
            &primary_path,
            &member_paths,
            &project_snapshot.overlay_hashes,
            &desired_targets,
        )
        .unwrap_or_default();
        if let Some(p) = self.projects.get_mut(idx) {
            p.cached_inventory = inventory;
        }
        if idx == self.active_project_idx {
            self.refresh_derived_caches();
        }
    }

    pub fn refresh_active_project_inventory(&mut self) {
        if !self.projects.is_empty() {
            self.refresh_project_inventory(self.active_project_idx);
        }
    }

    pub fn filtered_project_inventory<'a>(
        &self,
        project: &'a ProjectEntry,
    ) -> Vec<&'a NativeComponentEntry> {
        project
            .cached_inventory
            .components
            .iter()
            .filter(|entry| {
                let origin_ok = match self.inventory_origin_filter {
                    InventoryOriginFilter::All => true,
                    InventoryOriginFilter::Managed => matches!(
                        entry.ownership,
                        ComponentOwnership::ManagedTeam | ComponentOwnership::ManagedLocalOverlay
                    ),
                    InventoryOriginFilter::Native => {
                        entry.ownership == ComponentOwnership::NativeUnmanaged
                    }
                };
                let folder_ok = self
                    .inventory_folder_filter
                    .as_ref()
                    .is_none_or(|f| &entry.folder_root == f);
                let platform_ok = match self.inventory_platform_filter {
                    InventoryPlatformFilter::All => true,
                    InventoryPlatformFilter::Platform(p) => entry.platform == Some(p),
                    InventoryPlatformFilter::Shared => entry.platform.is_none(),
                };
                let kind_ok = self.inventory_kind_filter.is_none_or(|k| entry.kind == k);
                let conflict_ok =
                    !self.inventory_conflicts_only || entry_has_conflict(project, entry);
                origin_ok && folder_ok && platform_ok && kind_ok && conflict_ok
            })
            .collect()
    }

    pub fn reset_inventory_filters(&mut self) {
        self.inventory_origin_filter = InventoryOriginFilter::All;
        self.inventory_folder_filter = None;
        self.inventory_platform_filter = InventoryPlatformFilter::All;
        self.inventory_kind_filter = None;
        self.inventory_conflicts_only = false;
    }

    pub(super) fn invalidate_active_reports(&mut self) {
        if let Some(p) = self.active_project_mut() {
            p.last_report = None;
            p.last_multi_report = None;
        }
    }

    pub fn sync_project_budget_input(&mut self) {
        if let Some(p) = self.active_project() {
            self.project_budget_input = p.budget_limit.to_string();
        }
    }

    pub(super) fn switch_active_project_state(&mut self, idx: usize) {
        if idx >= self.projects.len() {
            return;
        }
        if self.active_project_idx != idx {
            self.inventory_folder_filter = None;
            self.pending_dep_recommendations = None;
            self.clear_inspector();
        }
        self.active_project_idx = idx;
        if let Some(p) = self.projects.get_mut(idx) {
            p.refresh_disk_sync_cache();
        }
        self.refresh_project_inventory(idx);
        self.sync_project_budget_input();
    }

    pub(super) fn create_project_from_draft(&mut self) {
        if let Some(raw_primary) = self.draft_folders.first().cloned() {
            let primary = config::expand_tilde(raw_primary.trim())
                .to_string_lossy()
                .into_owned();
            let name = Path::new(&primary)
                .file_name()
                .and_then(|s| s.to_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("new-project")
                .to_string();
            let mut entry = ProjectEntry::new(&name, primary, false);
            entry.injection_mode = self.default_mode;
            entry.injection_strategy = self.default_strategy;
            entry.target_platform = self.default_platform;
            entry.member_folders = self
                .draft_folders
                .iter()
                .skip(1)
                .map(|f| {
                    config::expand_tilde(f.trim())
                        .to_string_lossy()
                        .into_owned()
                })
                .collect();
            entry.budget_limit = self
                .budget_limit_input
                .trim()
                .parse::<usize>()
                .map(|n| n.max(500))
                .unwrap_or(DEFAULT_CONTEXT_LIMIT);
            self.projects.push(entry);
            self.active_project_idx = self.projects.len() - 1;
            self.expanded_sidebar_projects
                .insert(self.active_project_idx);
            self.sync_project_budget_input();
            self.inventory_folder_filter = None;
            self.clear_inspector();
            self.refresh_active_project_inventory();
            self.view = MainView::ProjectOverview;
            self.set_status(format!("Created project '{name}'"), false);
            self.persist();
        }
        self.overlay = OverlayModal::None;
    }

    pub(super) fn delete_project_at(&mut self, idx: usize) {
        if idx < self.projects.len() {
            let removed = self.projects.remove(idx);
            self.expanded_sidebar_projects = self
                .expanded_sidebar_projects
                .iter()
                .filter_map(|&i| {
                    if i == idx {
                        None
                    } else if i > idx {
                        Some(i - 1)
                    } else {
                        Some(i)
                    }
                })
                .collect();
            self.expanded_sidebar_more = self
                .expanded_sidebar_more
                .iter()
                .filter_map(|&i| {
                    if i == idx {
                        None
                    } else if i > idx {
                        Some(i - 1)
                    } else {
                        Some(i)
                    }
                })
                .collect();
            if idx < self.active_project_idx {
                self.active_project_idx -= 1;
            } else if self.active_project_idx >= self.projects.len() && !self.projects.is_empty() {
                self.active_project_idx = self.projects.len() - 1;
            }
            self.pending_dep_recommendations = None;
            if self.projects.is_empty() {
                self.active_project_idx = 0;
                self.view = MainView::PluginsCatalog;
                self.refresh_derived_caches();
            } else {
                if let Some(p) = self.active_project_mut() {
                    p.refresh_disk_sync_cache();
                }
                self.refresh_active_project_inventory();
            }
            self.inventory_folder_filter = None;
            self.sync_project_budget_input();
            self.clear_inspector();
            self.set_status(
                format!(
                    "Removed '{}' from Cockpit (disk files untouched)",
                    removed.name
                ),
                false,
            );
        }
        self.overlay = OverlayModal::None;
        self.persist();
    }

    pub(super) fn navigate_to(&mut self, next: MainView) {
        if self.view != next {
            self.nav_back.push(self.view);
            self.nav_forward.clear();
            self.view = next;
        }
    }
}

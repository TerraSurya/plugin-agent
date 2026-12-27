//! Sync-state computation, derived cache refresh, config drift check, and multi-target injection.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

use pa_adapters::{
    MCP_GATEWAY_SERVER_ID, adapter_for, build_mcp_gateway_config_patch,
    collect_component_config_patch, collect_component_emitted_files, combine_hook_patches,
    expected_mcp_config_key_path,
};
use pa_core::{
    ComponentKind, ComponentOrigin, ComponentSelection, DesiredInjection, InjectionMode,
    InjectionStrategy, MemberFolderKind, OwnedKeyEntry, SlugCollisionStrategy, SyncActionKind,
    UpstreamSpec, apply_multi_target_injection_with_patches, build_project_manifest,
    canonical_value_hash, classify_member_folders, decode_overlay_config_key,
    encode_overlay_config_key, infer_config_format, load_lockfile, merge_config_file,
    resolve_effective_slug, sha256_hex,
};

use crate::config;

use super::Cockpit;
use super::catalog::{is_component_selected, make_selection_key};
use super::os::has_no_symlink_components;
use super::project::ProjectEntry;
use super::types::{ComponentSyncState, InspectedTarget, PreviewCache};

impl Cockpit {
    /// Computes whether a component is `NotSelected`, `Staged`, `Synced`, or `Conflict`
    /// relative to the given project's lockfile / overlay hashes and latest sync report.
    /// Strictly in-memory (zero filesystem syscalls); relies on `refresh_disk_sync_cache()`.
    #[cfg(test)]
    pub fn component_sync_state(
        &self,
        project: &ProjectEntry,
        source_id: &str,
        comp_id: &str,
        kind: Option<ComponentKind>,
    ) -> ComponentSyncState {
        let colliding = if self.namespace_colliding_slugs {
            self.cross_source_collisions_for(project)
                .into_iter()
                .map(|c| (c.kind, c.slug))
                .collect()
        } else {
            BTreeSet::new()
        };
        self.component_sync_state_with_collisions(
            project,
            source_id,
            comp_id,
            kind,
            &colliding,
            &[],
        )
    }

    fn resolve_component_config_keys(
        &self,
        project: &ProjectEntry,
        source_id: &str,
        comp_id: &str,
        kind: Option<ComponentKind>,
        colliding_pairs: &BTreeSet<(ComponentKind, String)>,
    ) -> Vec<String> {
        let is_gateway_skill = project.injection_strategy == InjectionStrategy::McpGateway
            && kind == Some(ComponentKind::Skill);
        if is_gateway_skill {
            return Vec::new();
        }
        let Some(k) = kind else {
            return Vec::new();
        };
        if !matches!(k, ComponentKind::McpServer | ComponentKind::Hook) {
            return Vec::new();
        }
        let primary_path = config::expand_tilde(project.primary_folder.trim());
        let adapter = adapter_for(project.target_platform);
        if adapter.config_target_for(&primary_path, k).is_none() {
            return Vec::new();
        }
        let key = make_selection_key(source_id, comp_id);
        let resolved = self
            .resolve_component(&key)
            .or_else(|| self.resolve_component(comp_id));
        let Some((_, src_root, _, comp)) = resolved else {
            return Vec::new();
        };
        let is_colliding = colliding_pairs.contains(&(comp.kind, comp.id.clone()));
        let effective_slug = if self.namespace_colliding_slugs {
            resolve_effective_slug(
                source_id,
                &comp.id,
                is_colliding,
                SlugCollisionStrategy::PrefixWithSourceId,
            )
        } else {
            comp.id.clone()
        };
        let mut effective_comp = comp.clone();
        effective_comp.id = effective_slug;
        let full_src = src_root.join(&comp.relative_path);
        collect_component_config_patch(
            adapter.as_ref(),
            &primary_path,
            &effective_comp,
            &full_src,
            project.injection_mode,
        )
        .ok()
        .flatten()
        .map(|patch| patch.patches.into_iter().map(|kp| kp.key_path).collect())
        .unwrap_or_default()
    }

    fn component_sync_state_with_collisions(
        &self,
        project: &ProjectEntry,
        source_id: &str,
        comp_id: &str,
        kind: Option<ComponentKind>,
        colliding_pairs: &BTreeSet<(ComponentKind, String)>,
        extra_config_keys: &[String],
    ) -> ComponentSyncState {
        if !is_component_selected(project, source_id, comp_id) {
            return ComponentSyncState::NotSelected;
        }

        let is_gateway_skill = project.injection_strategy == InjectionStrategy::McpGateway
            && kind == Some(ComponentKind::Skill);
        let is_colliding =
            kind.is_some_and(|k| colliding_pairs.contains(&(k, comp_id.to_string())));
        let effective_slug = if self.namespace_colliding_slugs && !is_gateway_skill {
            resolve_effective_slug(
                source_id,
                comp_id,
                is_colliding,
                SlugCollisionStrategy::PrefixWithSourceId,
            )
        } else {
            comp_id.to_string()
        };

        let primary_path = config::expand_tilde(project.primary_folder.trim());
        let adapter = adapter_for(project.target_platform);
        let expected_config_target = if is_gateway_skill {
            adapter
                .config_target_for(&primary_path, ComponentKind::McpServer)
                .map(|(p, fmt)| (p.to_string_lossy().replace('\\', "/"), fmt))
        } else {
            kind.and_then(|k| adapter.config_target_for(&primary_path, k))
                .map(|(p, fmt)| (p.to_string_lossy().replace('\\', "/"), fmt))
        };
        let expected_config_rel = expected_config_target.as_ref().map(|(rel, _)| rel.as_str());
        let expected_rel = if is_gateway_skill {
            None
        } else {
            kind.and_then(|k| adapter.target_path_for(Path::new(""), k, &effective_slug))
                .map(|p| p.to_string_lossy().replace('\\', "/"))
        };
        let expected_config_keys: Vec<String> = if !extra_config_keys.is_empty() {
            extra_config_keys.to_vec()
        } else if let Some((rel, fmt)) = expected_config_target.as_ref() {
            if is_gateway_skill {
                expected_mcp_config_key_path(project.target_platform, *fmt, MCP_GATEWAY_SERVER_ID)
                    .into_iter()
                    .collect()
            } else if kind == Some(ComponentKind::McpServer) {
                expected_mcp_config_key_path(project.target_platform, *fmt, &effective_slug)
                    .into_iter()
                    .collect()
            } else if kind == Some(ComponentKind::Hook) {
                project
                    .cached_lockfile
                    .as_ref()
                    .map(|lockfile| {
                        lockfile
                            .entries
                            .values()
                            .filter(|e| {
                                e.component_id == effective_slug && e.source_id == source_id
                            })
                            .filter_map(|e| e.owned_config_keys.get(rel.as_str()))
                            .flatten()
                            .map(|k| k.key_path.clone())
                            .collect()
                    })
                    .unwrap_or_default()
            } else {
                Vec::new()
            }
        } else {
            Vec::new()
        };
        let match_config_key = |rel: &str, key_prefix: &str, raw: &str| {
            if expected_config_keys.is_empty() {
                return false;
            }
            if let Some(kp) = raw.strip_prefix(key_prefix) {
                return expected_config_keys.iter().any(|ek| ek == kp);
            }
            if let Some((r, kp)) = decode_overlay_config_key(raw) {
                return r == rel && expected_config_keys.iter().any(|ek| ek == kp);
            }
            false
        };

        if let Some(multi) = &project.last_multi_report
            && let Some(rel) = expected_rel.as_deref().or(expected_config_rel)
        {
            let is_config_patch = expected_rel.is_none() && expected_config_rel.is_some();
            let key_prefix = format!("{rel}#");
            let match_key = |path: &str| {
                if is_config_patch {
                    match_config_key(rel, key_prefix.as_str(), path)
                } else {
                    path == rel
                }
            };
            let mut saw_conflict = false;
            let mut saw_staged = false;
            let mut saw_synced = false;
            for target in &multi.targets {
                if target.report.skipped_conflicts.iter().any(|p| match_key(p)) {
                    saw_conflict = true;
                }
                for change in &target.report.plan.changes {
                    if !match_key(&change.relative_path) {
                        continue;
                    }
                    match change.action {
                        SyncActionKind::ConflictLocalModified => saw_conflict = true,
                        SyncActionKind::Create | SyncActionKind::Update => {
                            if !target.report.dry_run
                                && target.report.written_files.iter().any(|w| w == rel)
                            {
                                saw_synced = true;
                            } else {
                                saw_staged = true;
                            }
                        }
                        SyncActionKind::Unchanged => saw_synced = true,
                        SyncActionKind::Remove => {}
                    }
                }
            }
            if saw_conflict {
                return ComponentSyncState::Conflict;
            }
            if saw_staged {
                return ComponentSyncState::Staged;
            }
            if saw_synced {
                return ComponentSyncState::Synced;
            }
        }

        if let Some(rel) = expected_rel.as_deref()
            && (project.cached_disk_conflicts.contains(rel)
                || project
                    .sync_state_cache
                    .disk_conflicts
                    .iter()
                    .any(|(_, p)| p == rel))
        {
            return ComponentSyncState::Conflict;
        }
        if let Some(rel) = expected_config_rel {
            let key_prefix = format!("{rel}#");
            if project
                .cached_disk_conflicts
                .iter()
                .any(|c| match_config_key(rel, key_prefix.as_str(), c))
                || project
                    .sync_state_cache
                    .disk_conflicts
                    .iter()
                    .any(|(_, c)| match_config_key(rel, key_prefix.as_str(), c))
            {
                return ComponentSyncState::Conflict;
            }
        }

        if is_gateway_skill {
            let Some(src_root) = self.source_roots.get(source_id) else {
                return ComponentSyncState::Staged;
            };
            let root_key = src_root.to_string_lossy();
            let canon_key = std::fs::canonicalize(src_root)
                .ok()
                .map(|p| p.to_string_lossy().into_owned());
            let root_synced = project
                .sync_state_cache
                .synced_gateway_roots
                .contains(root_key.as_ref())
                || canon_key
                    .as_deref()
                    .is_some_and(|c| project.sync_state_cache.synced_gateway_roots.contains(c));
            if !root_synced {
                return ComponentSyncState::Staged;
            }
        }

        match project.injection_mode {
            InjectionMode::TeamCommitted => {
                if let Some(lockfile) = &project.cached_lockfile {
                    for entry in lockfile.entries.values() {
                        let matches_entry = if is_gateway_skill {
                            entry.component_id == MCP_GATEWAY_SERVER_ID
                        } else {
                            entry.component_id == effective_slug && entry.source_id == source_id
                        };
                        if !matches_entry {
                            continue;
                        }
                        if let Some(rel) = expected_config_rel {
                            if let Some(keys) = entry.owned_config_keys.get(rel)
                                && !keys.is_empty()
                            {
                                if keys.iter().any(|k| {
                                    project
                                        .cached_disk_conflicts
                                        .contains(&format!("{rel}#{}", k.key_path))
                                }) {
                                    return ComponentSyncState::Conflict;
                                }
                                return if project.sync_state_cache.present_disk_paths.contains(rel)
                                {
                                    ComponentSyncState::Synced
                                } else {
                                    ComponentSyncState::Staged
                                };
                            }
                            continue;
                        }
                        if let Some(rel) = expected_rel.as_deref()
                            && !entry.emitted_files.contains_key(rel)
                        {
                            continue;
                        }
                        if entry
                            .emitted_files
                            .keys()
                            .any(|k| project.cached_disk_conflicts.contains(k))
                        {
                            return ComponentSyncState::Conflict;
                        }
                        let all_present = !entry.emitted_files.is_empty()
                            && entry
                                .emitted_files
                                .keys()
                                .all(|k| project.sync_state_cache.present_disk_paths.contains(k));
                        return if all_present {
                            ComponentSyncState::Synced
                        } else {
                            ComponentSyncState::Staged
                        };
                    }
                }
                ComponentSyncState::Staged
            }
            InjectionMode::LocalOverlay => {
                let target_key = primary_path.to_string_lossy().into_owned();
                if let Some(rel) = expected_rel.as_deref()
                    && project
                        .overlay_hashes
                        .get(&target_key)
                        .is_some_and(|m| m.contains_key(rel))
                    && project.sync_state_cache.present_disk_paths.contains(rel)
                {
                    return ComponentSyncState::Synced;
                }
                if let Some(rel) = expected_config_rel {
                    let key_prefix = format!("{rel}#");
                    let has_overlay_keys = !expected_config_keys.is_empty()
                        && project.overlay_hashes.get(&target_key).is_some_and(|m| {
                            expected_config_keys.iter().all(|ek| {
                                let encoded = encode_overlay_config_key(rel, ek);
                                let legacy = format!("{key_prefix}{ek}");
                                m.contains_key(&encoded)
                                    || m.contains_key(&legacy)
                                    || m.keys().any(|raw| {
                                        decode_overlay_config_key(raw) == Some((rel, ek))
                                    })
                            })
                        });
                    if has_overlay_keys && project.sync_state_cache.present_disk_paths.contains(rel)
                    {
                        return ComponentSyncState::Synced;
                    }
                }
                ComponentSyncState::Staged
            }
        }
    }

    /// Zero-I/O cached lookup for `views.rs`.
    pub fn cached_component_sync_state(
        &self,
        project: &ProjectEntry,
        source_id: &str,
        comp_id: &str,
    ) -> ComponentSyncState {
        if !is_component_selected(project, source_id, comp_id) {
            return ComponentSyncState::NotSelected;
        }
        let key = make_selection_key(source_id, comp_id);
        project
            .sync_state_cache
            .component_sync_states
            .get(&key)
            .copied()
            .unwrap_or(ComponentSyncState::Staged)
    }

    /// Zero-I/O staged/conflict counts from `SyncStateCache` for `views.rs`.
    pub fn cached_project_staged_and_conflict_counts(
        &self,
        project: &ProjectEntry,
    ) -> (usize, usize) {
        let mut staged = 0usize;
        let mut conflicts = 0usize;
        for state in project.sync_state_cache.component_sync_states.values() {
            match state {
                ComponentSyncState::Staged => staged += 1,
                ComponentSyncState::Conflict => conflicts += 1,
                ComponentSyncState::Synced | ComponentSyncState::NotSelected => {}
            }
        }
        if project.sync_state_cache.component_sync_states.is_empty()
            && !project.selected_ids.is_empty()
        {
            return self.project_staged_and_conflict_counts(project);
        }
        (staged, conflicts)
    }

    /// Counts how many selected components in `project` are still `Staged` or `Conflict`.
    pub fn project_staged_and_conflict_counts(&self, project: &ProjectEntry) -> (usize, usize) {
        let mut staged = 0usize;
        let mut conflicts = 0usize;
        let colliding = if self.namespace_colliding_slugs {
            self.cross_source_collisions_for(project)
                .into_iter()
                .map(|c| (c.kind, c.slug))
                .collect()
        } else {
            BTreeSet::new()
        };
        for id in &project.selected_ids {
            let resolved = self.resolve_component(id);
            let (source_id, comp_id, kind) = if let Some((_, _, _, c)) = resolved {
                (c.source_id.as_str(), c.id.as_str(), Some(c.kind))
            } else if let Some((src, cid)) = id.split_once("::") {
                (src, cid, None)
            } else {
                ("", id.as_str(), None)
            };
            match self.component_sync_state_with_collisions(
                project,
                source_id,
                comp_id,
                kind,
                &colliding,
                &[],
            ) {
                ComponentSyncState::Staged => staged += 1,
                ComponentSyncState::Conflict => conflicts += 1,
                ComponentSyncState::Synced | ComponentSyncState::NotSelected => {}
            }
        }
        (staged, conflicts)
    }

    /// Recomputes `preview_cache` and every project's `sync_state_cache.component_sync_states`
    /// so Iced's `view()` performs zero filesystem I/O and non-active sidebar badges stay current.
    pub fn refresh_derived_caches(&mut self) {
        let member_folders = if let Some(project) = self.active_project() {
            let primary_path = config::expand_tilde(project.primary_folder.trim());
            let member_paths: Vec<PathBuf> = project
                .member_folders
                .iter()
                .map(|m| config::expand_tilde(m.trim()))
                .collect();
            classify_member_folders(&primary_path, &member_paths)
        } else {
            Vec::new()
        };
        let (_, budget, breakdown) = self.compute_preview();
        let gateway_savings = self.active_gateway_savings_preview();
        let inspected_component_deps = self.compute_inspected_component_deps();

        self.preview_cache = PreviewCache {
            budget,
            breakdown,
            gateway_savings,
            member_folders,
            inspected_component_deps,
            revision: self.preview_cache.revision.wrapping_add(1),
        };

        for idx in 0..self.projects.len() {
            let project_snapshot = self.projects[idx].clone();
            let colliding = if self.namespace_colliding_slugs {
                self.cross_source_collisions_for(&project_snapshot)
                    .into_iter()
                    .map(|c| (c.kind, c.slug))
                    .collect()
            } else {
                BTreeSet::new()
            };
            let mut states = BTreeMap::new();
            for id in &project_snapshot.selected_ids {
                let resolved = self.resolve_component(id);
                let (source_id, comp_id, kind) = if let Some((_, _, _, c)) = resolved {
                    (c.source_id.as_str(), c.id.as_str(), Some(c.kind))
                } else if let Some((src, cid)) = id.split_once("::") {
                    (src, cid, None)
                } else {
                    ("", id.as_str(), None)
                };
                let extra_keys = self.resolve_component_config_keys(
                    &project_snapshot,
                    source_id,
                    comp_id,
                    kind,
                    &colliding,
                );
                let state = self.component_sync_state_with_collisions(
                    &project_snapshot,
                    source_id,
                    comp_id,
                    kind,
                    &colliding,
                    &extra_keys,
                );
                states.insert(make_selection_key(source_id, comp_id), state);
            }
            if let Some(p) = self.projects.get_mut(idx) {
                p.sync_state_cache.component_sync_states = states;
            }
        }
    }

    fn compute_inspected_component_deps(&self) -> usize {
        let Some(InspectedTarget::Catalog(key)) = &self.inspected_id else {
            return 0;
        };
        let Some((_, _, idx, comp)) = self.resolve_component(key) else {
            return 0;
        };
        if comp.kind != ComponentKind::Skill {
            return 0;
        }
        let graph = idx.to_skill_graph();
        graph
            .preview_selection(std::slice::from_ref(&comp.id))
            .map(|p| p.transitive_additions.len())
            .unwrap_or(0)
    }

    pub(super) fn refresh_inspected_deps_cache(&mut self) {
        self.preview_cache.inspected_component_deps = self.compute_inspected_component_deps();
    }

    pub fn run_injection(&mut self, dry_run: bool) {
        let Some(project) = self.active_project().cloned() else {
            return;
        };

        // An unresolved selection is not consent to prune its managed files.
        if let Some(key) = self.missing_selection(&project) {
            if let Some(active) = self.active_project_mut() {
                active.last_report = None;
                active.last_multi_report = None;
            }
            self.navigate_to(super::types::MainView::DiffAndSync);
            self.set_status(
                format!("Sync paused. Cannot find staged component {key}."),
                true,
            );
            return;
        }

        let primary_path = config::expand_tilde(project.primary_folder.trim());
        let member_paths: Vec<PathBuf> = project
            .member_folders
            .iter()
            .map(|m| config::expand_tilde(m.trim()))
            .collect();
        let explicit_scopes: Vec<String> = project
            .scope_glob
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .collect();

        // Check whether removal-to-zero cleanup is needed on primary or any external target.
        let mut has_existing_lock_entries = load_lockfile(&primary_path)
            .map(|l| !l.entries.is_empty())
            .unwrap_or(false);
        if !has_existing_lock_entries {
            for (_, kind) in classify_member_folders(&primary_path, &member_paths) {
                if let MemberFolderKind::ExternalTarget { root, .. } = kind
                    && load_lockfile(&root)
                        .map(|l| !l.entries.is_empty())
                        .unwrap_or(false)
                {
                    has_existing_lock_entries = true;
                    break;
                }
            }
        }
        let has_existing_overlays = project.overlay_hashes.values().any(|m| !m.is_empty());

        if project.selected_ids.is_empty() && !has_existing_lock_entries && !has_existing_overlays {
            self.set_status("Select at least one skill/rule in Plugins first.", true);
            return;
        }

        let adapter = adapter_for(project.target_platform);
        let (_, target_keys) = self.resolve_selected_with_deps(&project);
        let target_mode = project.injection_mode;

        let cross_collisions = self.active_cross_source_collisions();
        if !cross_collisions.is_empty() && !self.namespace_colliding_slugs {
            let summary: Vec<String> = cross_collisions.iter().map(|c| c.message.clone()).collect();
            self.set_status(
                format!(
                    "Cross-source slug collision — enable prefix namespacing or resolve: {}",
                    summary.join("; ")
                ),
                true,
            );
            return;
        }
        let colliding_pairs: BTreeSet<(ComponentKind, String)> = cross_collisions
            .iter()
            .map(|c| (c.kind, c.slug.clone()))
            .collect();
        let strategy = if self.namespace_colliding_slugs {
            SlugCollisionStrategy::PrefixWithSourceId
        } else {
            SlugCollisionStrategy::FailOnCollision
        };

        let mut desired = Vec::new();
        let mut desired_patches = Vec::new();
        let mut desired_hook_patches = Vec::new();
        let mut gateway_roots: BTreeSet<PathBuf> = BTreeSet::new();
        let use_gateway = project.injection_strategy == InjectionStrategy::McpGateway;
        let mut upstreams_map: BTreeMap<String, UpstreamSpec> = BTreeMap::new();
        let mut selections = Vec::new();

        for key in &target_keys {
            let Some((src, src_root, idx, comp)) = self.resolve_component(key) else {
                continue;
            };
            if let Some(reason) = adapter.unsupported_reason(comp.kind) {
                self.set_status(
                    format!(
                        "Cannot sync: '{}' ({:?}) is unsupported on {}: {reason}",
                        comp.id,
                        comp.kind,
                        project.target_platform.as_str()
                    ),
                    true,
                );
                return;
            }
            let is_colliding = colliding_pairs.contains(&(comp.kind, comp.id.clone()));
            let effective_slug = resolve_effective_slug(&src.id, &comp.id, is_colliding, strategy);
            let mut effective_comp = comp.clone();
            effective_comp.id = effective_slug.clone();
            let full_src = src_root.join(&comp.relative_path);
            if use_gateway && comp.kind == ComponentKind::Skill {
                // A gateway-only project must never silently drop a native skill or copy it.
                let delivery = pa_core::validate_relative_path(
                    src_root,
                    comp.relative_path.to_str().unwrap_or_default(),
                )
                .map_err(|e| e.to_string())
                .and_then(|path| {
                    let file = if path.is_dir() {
                        path.join("SKILL.md")
                    } else {
                        path
                    };
                    pa_core::fs_guard::read_regular_file_utf8_bounded(
                        &file,
                        pa_core::fs_guard::MAX_SKILL_BYTES,
                    )
                });
                match delivery {
                    Ok(body) if pa_core::frontmatter::is_native_only(&body) => {
                        self.set_status(
                            format!("Skill '{}' requires native delivery. Use Managed Copy or deselect it before gateway sync.", comp.id),
                            true,
                        );
                        return;
                    }
                    Err(err) => {
                        self.set_status(
                            format!("Cannot check delivery for '{}': {err}", comp.id),
                            true,
                        );
                        return;
                    }
                    Ok(_) => {}
                }
                let abs_root = if src_root.is_absolute() {
                    src_root.to_path_buf()
                } else {
                    std::env::current_dir()
                        .map(|cwd| cwd.join(src_root))
                        .unwrap_or_else(|_| src_root.to_path_buf())
                };
                let canon_root = std::fs::canonicalize(&abs_root)
                    .unwrap_or_else(|_| pa_core::normalize_lexical(&abs_root));
                gateway_roots.insert(canon_root);
            } else if adapter
                .config_target_for(&primary_path, comp.kind)
                .is_some()
            {
                match collect_component_config_patch(
                    adapter.as_ref(),
                    &primary_path,
                    &effective_comp,
                    &full_src,
                    target_mode,
                ) {
                    Ok(Some(mut patch)) => {
                        patch.source_url = idx.source_url.clone();
                        patch.commit_sha = idx.commit_sha.clone().unwrap_or_default();
                        if comp.kind == ComponentKind::Hook {
                            desired_hook_patches.push(patch);
                        } else {
                            desired_patches.push(patch);
                        }
                    }
                    Ok(None) => {}
                    Err(err) => {
                        self.set_status(
                            format!("Failed collecting '{}': {err}", effective_slug),
                            true,
                        );
                        return;
                    }
                }
            } else {
                let include_scripts = is_component_selected(&project, &comp.source_id, &comp.id);
                let emitted = match collect_component_emitted_files(
                    adapter.as_ref(),
                    comp.kind,
                    &effective_slug,
                    &full_src,
                    include_scripts,
                ) {
                    Ok(files) => files,
                    Err(err) => {
                        self.set_status(
                            format!("Failed collecting '{}': {err}", effective_slug),
                            true,
                        );
                        return;
                    }
                };

                for (target_rel_path, content) in emitted {
                    desired.push(DesiredInjection {
                        component_id: effective_slug.clone(),
                        source_id: idx.source_id.clone(),
                        source_url: idx.source_url.clone(),
                        commit_sha: idx.commit_sha.clone(),
                        risk_tier: comp.risk_tier,
                        mode: target_mode,
                        target_rel_path,
                        content,
                        scope_paths: Vec::new(),
                    });
                }
            }

            upstreams_map
                .entry(src.id.clone())
                .or_insert_with(|| UpstreamSpec {
                    id: src.id.clone(),
                    provider: src.provider,
                    url: src.location.clone(),
                    git_ref: src.git_ref.clone(),
                    runner: None,
                    risk_tier: comp.risk_tier,
                    license: None,
                });
            selections.push(ComponentSelection {
                id: effective_slug,
                source_id: src.id.clone(),
                kind: comp.kind,
                mode: target_mode,
                paths: Vec::new(),
                origin: Some(ComponentOrigin::PinnedUpstream {
                    source_id: idx.source_id.clone(),
                    plugin_id: comp.plugin_id.clone(),
                    commit_sha: idx.commit_sha.clone(),
                }),
            });
        }

        if !desired_hook_patches.is_empty() {
            match combine_hook_patches(&desired_hook_patches) {
                Ok(combined) => desired_patches.extend(combined),
                Err(err) => {
                    self.set_status(format!("Failed combining hook patches: {err}"), true);
                    return;
                }
            }
        }

        if use_gateway && !gateway_roots.is_empty() {
            let roots_vec: Vec<PathBuf> = gateway_roots.into_iter().collect();
            match build_mcp_gateway_config_patch(
                adapter.as_ref(),
                &primary_path,
                &roots_vec,
                target_mode,
                None,
            ) {
                Ok(gw_patch) => {
                    let collision = gw_patch.patches.iter().any(|p| {
                        desired_patches.iter().any(|existing| {
                            existing.target_rel_path == gw_patch.target_rel_path
                                && existing.patches.iter().any(|ep| ep.key_path == p.key_path)
                        })
                    });
                    if collision {
                        self.set_status(
                            format!(
                                "Cannot emit MCP gateway entry: duplicate key in `{}`",
                                gw_patch.target_rel_path
                            ),
                            true,
                        );
                        return;
                    }
                    desired_patches.push(gw_patch);
                }
                Err(err) => {
                    self.set_status(format!("Failed building MCP gateway config: {err}"), true);
                    return;
                }
            }
        }

        let manifest = build_project_manifest(
            Some(project.budget_limit),
            upstreams_map.into_values().collect(),
            selections,
        );

        match apply_multi_target_injection_with_patches(
            &primary_path,
            &member_paths,
            &explicit_scopes,
            &desired,
            &desired_patches,
            &project.overlay_hashes,
            Some(&manifest),
            dry_run,
        ) {
            Ok(multi_report) => {
                let target_count = multi_report.targets.len();
                let writes: usize = multi_report
                    .targets
                    .iter()
                    .map(|t| t.report.written_files.len())
                    .sum();
                let removals: usize = multi_report
                    .targets
                    .iter()
                    .map(|t| t.report.removed_files.len())
                    .sum();
                let overlays: usize = multi_report
                    .targets
                    .iter()
                    .map(|t| t.report.excluded_overlay_paths.len())
                    .sum();
                let conflicts: usize = multi_report
                    .targets
                    .iter()
                    .map(|t| t.report.skipped_conflicts.len())
                    .sum();

                let primary_report = multi_report
                    .targets
                    .iter()
                    .find(|t| t.is_primary)
                    .map(|t| t.report.clone());

                if let Some(p) = self.active_project_mut() {
                    if !dry_run {
                        let active_target_keys: BTreeSet<String> = multi_report
                            .targets
                            .iter()
                            .map(|t| t.target_root.to_string_lossy().into_owned())
                            .collect();
                        p.overlay_hashes
                            .retain(|k, _| active_target_keys.contains(k));
                        for target_res in &multi_report.targets {
                            let target_key = target_res.target_root.to_string_lossy().into_owned();
                            let prev_for_target = p.overlay_hashes.get(&target_key);
                            let skipped_set: BTreeSet<&str> = target_res
                                .report
                                .skipped_conflicts
                                .iter()
                                .map(String::as_str)
                                .collect();
                            let mut next_hashes = BTreeMap::new();
                            for d in &desired {
                                if d.mode != InjectionMode::LocalOverlay {
                                    continue;
                                }
                                if skipped_set.contains(d.target_rel_path.as_str()) {
                                    if let Some(prev_hash) =
                                        prev_for_target.and_then(|m| m.get(&d.target_rel_path))
                                    {
                                        next_hashes
                                            .insert(d.target_rel_path.clone(), prev_hash.clone());
                                    }
                                    continue;
                                }
                                let mut scoped = d.clone();
                                scoped.scope_paths = target_res.effective_scopes.clone();
                                next_hashes.insert(
                                    d.target_rel_path.clone(),
                                    sha256_hex(&scoped.rendered_bytes()),
                                );
                            }
                            for patch in &desired_patches {
                                if patch.mode != InjectionMode::LocalOverlay {
                                    continue;
                                }
                                for kp in &patch.patches {
                                    let display_key =
                                        format!("{}#{}", patch.target_rel_path, kp.key_path);
                                    let encoded_key = encode_overlay_config_key(
                                        &patch.target_rel_path,
                                        &kp.key_path,
                                    );
                                    if skipped_set.contains(display_key.as_str()) {
                                        if let Some(prev_hash) = prev_for_target.and_then(|m| {
                                            m.get(&encoded_key).or_else(|| m.get(&display_key))
                                        }) {
                                            next_hashes.insert(encoded_key, prev_hash.clone());
                                        }
                                        continue;
                                    }
                                    if let Ok(hash) =
                                        canonical_value_hash(patch.format, &kp.serialized_value)
                                    {
                                        next_hashes.insert(encoded_key, hash);
                                    }
                                }
                            }
                            if let Some(prev_map) = prev_for_target {
                                for (key, prev_hash) in prev_map {
                                    let is_skipped = match decode_overlay_config_key(key) {
                                        Some((rel, kp)) => {
                                            skipped_set.contains(format!("{rel}#{kp}").as_str())
                                        }
                                        None => skipped_set.contains(key.as_str()),
                                    };
                                    if is_skipped && !next_hashes.contains_key(key) {
                                        next_hashes.insert(key.clone(), prev_hash.clone());
                                    }
                                }
                            }
                            if next_hashes.is_empty() {
                                p.overlay_hashes.remove(&target_key);
                            } else {
                                p.overlay_hashes.insert(target_key, next_hashes);
                            }
                        }
                    }
                    p.last_report = primary_report;
                    p.last_multi_report = Some(multi_report);
                    p.refresh_disk_sync_cache();
                }

                self.refresh_active_project_inventory();

                if !dry_run {
                    self.persist();
                }

                let (msg, is_error) = if dry_run {
                    if conflicts > 0 {
                        if self.conflict_ask {
                            (
                                format!(
                                    "Dry-run ({target_count} target(s)): {writes} write(s), {removals} removal(s), {conflicts} conflict(s) need review (Ask policy)"
                                ),
                                true,
                            )
                        } else {
                            (
                                format!(
                                    "Dry-run ({target_count} target(s)): {writes} write(s), {removals} removal(s), {conflicts} local edit(s) kept (Keep Local)"
                                ),
                                false,
                            )
                        }
                    } else {
                        (
                            format!(
                                "Dry-run ({target_count} target(s)): {writes} write(s), {removals} removal(s), {conflicts} conflict(s)"
                            ),
                            false,
                        )
                    }
                } else if conflicts > 0 {
                    if self.conflict_ask {
                        (
                            format!(
                                "Synced ({target_count} target(s)): {writes} written, {removals} removed, {overlays} local overlay, {conflicts} conflict(s) kept local — review in Diff & Sync"
                            ),
                            true,
                        )
                    } else {
                        (
                            format!(
                                "Synced ({target_count} target(s)): {writes} written, {removals} removed, {overlays} local overlay, {conflicts} local edit(s) kept per Keep Local policy"
                            ),
                            false,
                        )
                    }
                } else {
                    (
                        format!(
                            "Synced ({target_count} target(s)): {writes} written, {removals} removed, {overlays} local overlay, {conflicts} conflict(s)"
                        ),
                        false,
                    )
                };
                self.set_status(msg, is_error);
            }
            Err(err) => {
                self.set_status(format!("Sync failed: {err}"), true);
            }
        }
    }
}

pub(super) fn check_owned_config_keys_drift(
    primary_path: &Path,
    rel_path: &str,
    keys: &[OwnedKeyEntry],
    conflicts: &mut BTreeSet<String>,
) {
    if keys.is_empty() {
        return;
    }
    let rel = Path::new(rel_path);
    if rel.is_absolute()
        || rel
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::Prefix(_)))
        || !has_no_symlink_components(primary_path, rel)
    {
        for k in keys {
            conflicts.insert(format!("{rel_path}#{}", k.key_path));
        }
        return;
    }
    let full_path = primary_path.join(rel);
    if !full_path.is_file() {
        for k in keys {
            conflicts.insert(format!("{rel_path}#{}", k.key_path));
        }
        return;
    }
    let format = infer_config_format(rel_path);
    match merge_config_file(primary_path, rel_path, format, keys, &[], true) {
        Ok(res) => {
            for change in res.changes {
                if change.action == SyncActionKind::ConflictLocalModified
                    || change.current_disk_hash.is_none()
                {
                    conflicts.insert(format!("{rel_path}#{}", change.key_path));
                }
            }
        }
        Err(_) => {
            for k in keys {
                conflicts.insert(format!("{rel_path}#{}", k.key_path));
            }
        }
    }
}

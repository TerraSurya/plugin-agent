//! Sync-state computation, derived cache refresh, config drift check, and multi-target injection.

mod apply;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use pa_adapters::{
    MCP_GATEWAY_SERVER_ID, adapter_for, collect_component_config_patch,
    expected_mcp_config_key_path,
};
use pa_core::{
    ComponentKind, InjectionStrategy, SlugCollisionStrategy, SyncActionKind,
    classify_member_folders, resolve_effective_slug,
};

use crate::config;

use super::Cockpit;
use super::catalog::{is_component_selected, make_selection_key};

use super::project::ProjectEntry;
use super::types::{ComponentSyncState, InspectedTarget, PreviewCache};

impl Cockpit {
    /// Computes whether a component is `NotSelected`, `Staged`, `Synced`, or `Conflict`
    /// relative to the given project's lockfile / overlay hashes and latest sync report.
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
        let cache = &project.sync_state_cache;
        let skill_dir = expected_rel
            .as_deref()
            .filter(|_| kind == Some(ComponentKind::Skill))
            .and_then(|rel| Path::new(rel).parent());
        let mut required = BTreeSet::new();
        if let Some(rel) = &expected_rel {
            required.insert(rel.clone());
        }
        if let Some(rel) = expected_config_rel {
            required.extend(
                expected_config_keys
                    .iter()
                    .map(|key| format!("{rel}#{key}")),
            );
        }

        let mut pending = cache.targets.is_empty();
        if let Some(dir) = skill_dir {
            // Include new source files and previously emitted references/scripts.
            // The directory boundary keeps similarly named skills independent.
            if let Some((_, root, _, comp)) =
                self.resolve_component(&make_selection_key(source_id, comp_id))
            {
                match pa_adapters::platform::emit::component_emission_paths(
                    adapter.as_ref(),
                    comp.kind,
                    &effective_slug,
                    &root.join(&comp.relative_path),
                    true,
                ) {
                    Ok(files) => required.extend(files.into_iter().map(|(path, _)| path)),
                    Err(_) => pending = true,
                }
            }
            for target in &cache.targets {
                required.extend(
                    target
                        .owners
                        .keys()
                        .filter(|path| Path::new(path).starts_with(dir))
                        .cloned(),
                );
            }
        }
        // A component may own more than one key in a shared configuration.
        let matches_owner = |(source, id): &(String, String)| {
            if is_gateway_skill {
                source == "pa-gateway" && id == MCP_GATEWAY_SERVER_ID
            } else {
                source == source_id && id == &effective_slug
            }
        };
        if let Some(rel) = expected_config_rel {
            let prefix = format!("{rel}#");
            for target in &cache.targets {
                for (path, owner) in &target.owners {
                    if path.starts_with(&prefix) && owner.as_ref().is_some_and(matches_owner) {
                        required.insert(path.clone());
                    }
                }
            }
        }
        let matches_output = |path: &str| {
            required.contains(path) || skill_dir.is_some_and(|dir| Path::new(path).starts_with(dir))
        };
        if cache
            .disk_conflicts
            .iter()
            .any(|(_, path)| matches_output(path))
            || project
                .cached_disk_conflicts
                .iter()
                .any(|path| matches_output(path))
        {
            return ComponentSyncState::Conflict;
        }
        // A report can add conflicts or pending work. A clean path in the
        // report cannot establish ownership or completeness on another root.
        if let Some(multi) = &project.last_multi_report {
            for target in &multi.targets {
                if target
                    .report
                    .skipped_conflicts
                    .iter()
                    .any(|path| matches_output(path))
                {
                    return ComponentSyncState::Conflict;
                }
                for change in &target.report.plan.changes {
                    if !matches_output(&change.relative_path) {
                        continue;
                    }
                    match change.action {
                        SyncActionKind::ConflictLocalModified => {
                            return ComponentSyncState::Conflict;
                        }
                        SyncActionKind::Unchanged => {}
                        _ => pending |= target.report.dry_run,
                    }
                }
            }
        }
        if pending
            || required.is_empty()
            || cache.targets.iter().any(|target| {
                required.iter().any(|path| {
                    !target.verified.contains(path)
                        || !target
                            .owners
                            .get(path)
                            .is_some_and(|owner| owner.as_ref().is_none_or(matches_owner))
                })
            })
        {
            return ComponentSyncState::Staged;
        }
        if is_gateway_skill {
            let Some(root) = self.source_roots.get(source_id) else {
                return ComponentSyncState::Staged;
            };
            let canonical = std::fs::canonicalize(root).ok();
            if !cache.targets.iter().all(|target| {
                target
                    .synced_gateway_roots
                    .contains(root.to_string_lossy().as_ref())
                    || canonical.as_ref().is_some_and(|path| {
                        target
                            .synced_gateway_roots
                            .contains(path.to_string_lossy().as_ref())
                    })
            }) {
                return ComponentSyncState::Staged;
            }
        }
        ComponentSyncState::Synced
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
            return (project.selected_ids.len(), 0);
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
}

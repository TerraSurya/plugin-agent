//! Atomic multi-target injection execution and rollback wiring.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use pa_adapters::{
    adapter_for, build_mcp_gateway_config_patch, collect_component_config_patch,
    collect_component_emitted_files, combine_hook_patches,
};
use pa_core::{
    ComponentKind, ComponentOrigin, ComponentSelection, DesiredInjection, InjectionStrategy,
    MemberFolderKind, SlugCollisionStrategy, UpstreamSpec, build_project_manifest,
    classify_member_folders, injector::prepare_multi_target_injection, load_lockfile,
    resolve_effective_slug,
};

use crate::config;
use crate::state::Cockpit;
use crate::state::catalog::is_component_selected;
use crate::state::types;

impl Cockpit {
    pub fn run_injection(&mut self, dry_run: bool) {
        let Some(mut project) = self.active_project().cloned() else {
            return;
        };

        // An unresolved selection is not consent to prune its managed files.
        if let Some(key) = self.missing_selection(&project) {
            if let Some(active) = self.active_project_mut() {
                active.last_report = None;
                active.last_multi_report = None;
            }
            self.navigate_to(types::MainView::DiffAndSync);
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

        let prepared = prepare_multi_target_injection(
            &primary_path,
            &member_paths,
            &explicit_scopes,
            &desired,
            &desired_patches,
            &project.overlay_hashes,
            Some(&manifest),
            dry_run,
        );
        let result = prepared.and_then(|sync| {
            if !dry_run {
                project.overlay_hashes = sync.overlay_hashes().clone();
            }
            sync.commit_with(|_| {
                if let Some(path) = &self.config_path {
                    if self.config_load_error.is_some() {
                        return Err(pa_core::CoreError::ConfigMerge {
                            path: path.clone(),
                            message:
                                "cannot save sync state until Cockpit settings load successfully"
                                    .into(),
                        });
                    }
                    let mut cfg = self.to_config();
                    cfg.projects[cfg.active_project_idx].overlay_hashes =
                        project.overlay_hashes.clone();
                    config::save_config(path, &cfg).map_err(|source| pa_core::CoreError::Io {
                        path: path.clone(),
                        source,
                    })?;
                }
                Ok(())
            })
        });
        match result {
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
                        p.overlay_hashes = project.overlay_hashes;
                    }
                    p.last_report = primary_report;
                    p.last_multi_report = Some(multi_report);
                    p.refresh_disk_sync_cache();
                }

                self.refresh_active_project_inventory();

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

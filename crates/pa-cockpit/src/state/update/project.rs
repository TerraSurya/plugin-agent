//! Component staging, inventory filter, member folder, and sync action handlers.

use std::fs;

use iced::Task;

use crate::config;
use crate::state::Cockpit;
use crate::state::os::{pick_folder_native, spawn_blocking_task};
use crate::state::types::{InspectedTarget, Message, OverlayModal};

impl Cockpit {
    pub(super) fn handle_project_msg(&mut self, msg: Message) -> Task<Message> {
        match msg {
            Message::RequestToggleComponent(id) => self.handle_request_toggle_component(id),
            Message::RequestStageGroup(group_key) => self.handle_request_stage_group(group_key),
            Message::ConfirmStageGroup(group_key) => self.handle_confirm_stage_group(group_key),
            Message::StageRecommendedDependencies => self.handle_stage_recommended_dependencies(),
            Message::DismissDependencyRecommendations => self.pending_dep_recommendations = None,
            Message::ToggleNamespaceCollidingSlugs => {
                self.namespace_colliding_slugs = !self.namespace_colliding_slugs;
                self.invalidate_active_reports();
                if self.projects.is_empty() {
                    self.refresh_derived_caches();
                } else {
                    self.refresh_active_project_inventory();
                }
                self.set_status(
                    if self.namespace_colliding_slugs {
                        "Cross-source slug collisions will be prefixed with <source_id>--"
                    } else {
                        "Cross-source slug collisions will block sync until resolved"
                    },
                    false,
                );
            }
            Message::ApproveTier1(id) | Message::ApproveTier2(id) => {
                self.toggle_component_unchecked(&id);
                self.overlay = OverlayModal::None;
                self.set_status(
                    format!("Explicitly approved '{id}' for this project"),
                    false,
                );
            }
            Message::ToggleAccordionSkills => self.acc_skills_open = !self.acc_skills_open,
            Message::ToggleAccordionAgents => self.acc_agents_open = !self.acc_agents_open,
            Message::ToggleAccordionMcp => self.acc_mcp_open = !self.acc_mcp_open,
            Message::ToggleAccordionHooks => self.acc_hooks_open = !self.acc_hooks_open,
            Message::ToggleExpandCatalog => self.catalog_expanded = !self.catalog_expanded,
            Message::SetInventoryOriginFilter(filter) => self.inventory_origin_filter = filter,
            Message::SetInventoryFolderFilter(folder) => self.inventory_folder_filter = folder,
            Message::SetInventoryPlatformFilter(platform) => {
                self.inventory_platform_filter = platform;
            }
            Message::SetInventoryKindFilter(kind) => self.inventory_kind_filter = kind,
            Message::ToggleInventoryConflictsOnly => {
                self.inventory_conflicts_only = !self.inventory_conflicts_only;
            }
            Message::ResetInventoryFilters => self.reset_inventory_filters(),
            Message::ProjectNameChanged(v) => {
                if let Some(p) = self.active_project_mut() {
                    p.name = v;
                }
                self.persist();
            }
            Message::PickAddMemberFolderNative => {
                if self.busy_task.is_some() {
                    return Task::none();
                }
                self.busy_task = Some(String::from("Opening folder picker..."));
                self.set_status("Opening native folder picker...", false);
                return spawn_blocking_task(pick_folder_native, |opt| {
                    Message::MemberFolderPicked(opt.flatten())
                });
            }
            Message::MemberFolderPicked(picked) => {
                self.busy_task = None;
                if let Some(dir) = picked {
                    let expanded = config::expand_tilde(dir.trim())
                        .to_string_lossy()
                        .into_owned();
                    if !std::path::Path::new(&expanded).is_dir() {
                        self.set_status("Folder not found. Choose an existing folder.", true);
                        return Task::none();
                    }
                    if let Some(p) = self.active_project_mut() {
                        if p.primary_folder == expanded || p.member_folders.contains(&expanded) {
                            self.set_status("This folder is already in the project.", true);
                            return Task::none();
                        }
                        p.member_folders.push(expanded.clone());
                        p.last_report = None;
                        p.last_multi_report = None;
                        p.refresh_disk_sync_cache();
                    }
                    self.refresh_active_project_inventory();
                    self.persist();
                    self.set_status(format!("Added member folder: {expanded}"), false);
                } else {
                    self.set_status("No folder selected. Use Add Folder to try again.", false);
                }
            }
            Message::MemberInputChanged(v) => self.member_input = v,
            Message::AddMemberFolder => {
                let t = self.member_input.trim();
                if !t.is_empty() {
                    let expanded = config::expand_tilde(t).to_string_lossy().into_owned();
                    if let Some(p) = self.active_project_mut()
                        && !p.member_folders.contains(&expanded)
                    {
                        p.member_folders.push(expanded);
                        p.last_report = None;
                        p.last_multi_report = None;
                        p.refresh_disk_sync_cache();
                    }
                    self.member_input.clear();
                    self.refresh_active_project_inventory();
                    self.persist();
                }
            }
            Message::RemoveMemberFolder(idx) => {
                if let Some(p) = self.active_project_mut()
                    && idx < p.member_folders.len()
                {
                    let canon_or_lexical = |raw: &str| {
                        let expanded = config::expand_tilde(raw.trim());
                        fs::canonicalize(&expanded)
                            .unwrap_or_else(|_| pa_core::normalize_lexical(&expanded))
                    };
                    let removed = p.member_folders.remove(idx);
                    let removed_key = config::expand_tilde(removed.trim())
                        .to_string_lossy()
                        .into_owned();
                    let removed_canon = canon_or_lexical(&removed);
                    let primary_canon = canon_or_lexical(&p.primary_folder);
                    let still_referenced = removed_canon == primary_canon
                        || p.member_folders
                            .iter()
                            .any(|m| canon_or_lexical(m) == removed_canon);
                    if !still_referenced {
                        p.overlay_hashes.retain(|k, _| {
                            k != &removed_key && canon_or_lexical(k) != removed_canon
                        });
                    }
                    p.last_report = None;
                    p.last_multi_report = None;
                    p.refresh_disk_sync_cache();
                }
                if self
                    .panes
                    .previous
                    .as_ref()
                    .is_some_and(|path| !self.can_open_workspace_file(path))
                {
                    self.panes.previous = None;
                }
                if let Some(project) = self.projects.get(self.active_project_idx)
                    && let Some(file) = &mut self.inspected_file
                    && matches!(self.inspected_id, Some(InspectedTarget::FilePath(_)))
                {
                    file.display_path = project
                        .workspace_display_path(&file.path)
                        .unwrap_or_else(|| file.path.display().to_string());
                }
                self.refresh_files();
                self.inventory_folder_filter = None;
                self.refresh_active_project_inventory();
                self.persist();
            }
            Message::ScopeGlobChanged(v) => {
                if let Some(p) = self.active_project_mut() {
                    p.scope_glob = v;
                    p.last_report = None;
                    p.last_multi_report = None;
                }
                self.refresh_derived_caches();
                self.persist();
            }
            Message::SelectPlatform(t) => {
                if let Some(p) = self.active_project_mut() {
                    p.target_platform = t;
                    p.refresh_disk_sync_cache();
                }
                self.invalidate_active_reports();
                self.refresh_active_project_inventory();
                self.persist();
            }
            Message::SelectMode(m) => {
                if let Some(p) = self.active_project_mut() {
                    p.injection_mode = m;
                    p.refresh_disk_sync_cache();
                }
                self.invalidate_active_reports();
                self.refresh_active_project_inventory();
                self.persist();
            }
            Message::ToggleBreakdown(cat) => {
                self.expanded_breakdown = if self.expanded_breakdown == Some(cat) {
                    None
                } else {
                    Some(cat)
                };
            }
            Message::ComputeDryRun => {
                if matches!(self.overlay, OverlayModal::WorkspaceMenu) {
                    self.overlay = OverlayModal::None;
                }
                self.run_injection(true);
            }
            Message::ApplySync => {
                if matches!(self.overlay, OverlayModal::WorkspaceMenu) {
                    self.overlay = OverlayModal::None;
                }
                self.run_injection(false);
            }

            _ => unreachable!("unexpected message routed to handle_project_msg"),
        }
        Task::none()
    }
}

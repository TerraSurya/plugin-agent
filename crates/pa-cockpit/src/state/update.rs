//! Iced TEA `update()` dispatcher delegating domain mutations to `state/*` modules.

use std::fs;
use std::path::Path;

use iced::Task;
use iced::widget::{Id, operation, text_editor};
use pa_core::{InjectionStrategy, parse_skill_markdown, sha256_hex};

use crate::config;

use super::Cockpit;
use super::inspector::compute_inspected_tokens;
use super::os::{open_in_file_manager, pick_file_native, pick_folder_native, spawn_blocking_task};
use super::types::{
    CATALOG_SEARCH_ID, CreateProjectTab, InspectedTarget, MainView, Message, OverlayModal,
    PendingInspectorNav, SETTINGS_SEARCH_ID, SIDEBAR_FILTER_ID, SettingsSection,
};

impl Cockpit {
    pub fn update(&mut self, msg: Message) -> Task<Message> {
        match msg {
            Message::Noop => {}
            Message::WindowResized(w, h) => {
                self.viewport_size = (w.max(320.0), h.max(240.0));
            }
            Message::DismissStatus => self.status_dismissed = true,
            Message::OpenPluginsCatalog => self.navigate_to(MainView::PluginsCatalog),
            Message::OpenPluginsInstalled => self.navigate_to(MainView::PluginsInstalled),
            Message::OpenInstallPreview => {
                if !self.install.busy
                    && let Some(project) = self.active_project()
                {
                    let target = project.target_platform;
                    if self.install.mode.is_some()
                        || pa_adapters::plugins::capabilities(target)
                            .executable
                            .is_some()
                    {
                        self.install.sync_host_if_idle(target);
                    }
                }
                self.navigate_to(MainView::InstallPreview);
            }
            Message::Install(action) => return self.install.update(action),
            Message::ReviewProjectScope => {
                if self.view != MainView::InstallPreview || self.install.busy {
                    return Task::none();
                }
                let (Some(mode), Some(project)) = (self.install.mode, self.active_project()) else {
                    return Task::none();
                };
                if self.missing_selection(project).is_none() {
                    let target = self.install.target;
                    if let Some(project) = self.active_project_mut() {
                        project.target_platform = target;
                        project.injection_mode = mode;
                        project.refresh_disk_sync_cache();
                    }
                    self.invalidate_active_reports();
                    self.refresh_active_project_inventory();
                    self.persist();
                }
                return self.update(Message::OpenDiffView);
            }
            Message::OpenDiffView => {
                if matches!(self.overlay, OverlayModal::WorkspaceMenu) {
                    self.overlay = OverlayModal::None;
                }
                self.navigate_to(MainView::DiffAndSync);
                let should_preview = self.active_project().is_some_and(|p| {
                    !p.selected_ids.is_empty()
                        || p.cached_lockfile
                            .as_ref()
                            .is_some_and(|l| !l.entries.is_empty())
                        || p.overlay_hashes.values().any(|m| !m.is_empty())
                });
                if should_preview {
                    self.run_injection(true);
                }
            }
            Message::NavigateBack => {
                if let Some(prev) = self.nav_back.pop() {
                    self.nav_forward.push(self.view);
                    self.view = prev;
                }
            }
            Message::NavigateForward => {
                if let Some(next) = self.nav_forward.pop() {
                    self.nav_back.push(self.view);
                    self.view = next;
                }
            }
            Message::SelectProject(idx) if idx < self.projects.len() => {
                if self.active_project_idx != idx
                    && self.guard_dirty_editor(PendingInspectorNav::SelectProject(idx))
                {
                    return Task::none();
                }
                self.switch_active_project_state(idx);
                self.expanded_sidebar_projects.insert(idx);
                self.navigate_to(MainView::ProjectOverview);
                self.persist();
            }
            Message::SetActiveProject(idx) if idx < self.projects.len() => {
                if self.active_project_idx != idx
                    && self.guard_dirty_editor(PendingInspectorNav::SetActiveProject(idx))
                {
                    return Task::none();
                }
                self.switch_active_project_state(idx);
                self.persist();
            }
            Message::QuickAddToProject(idx) if idx < self.projects.len() => {
                if self.active_project_idx != idx
                    && self.guard_dirty_editor(PendingInspectorNav::QuickAddToProject(idx))
                {
                    return Task::none();
                }
                self.switch_active_project_state(idx);
                self.navigate_to(MainView::PluginsCatalog);
                self.persist();
            }
            Message::OpenProjectSub(idx, sub) if idx < self.projects.len() => {
                if self.active_project_idx != idx
                    && self.guard_dirty_editor(PendingInspectorNav::OpenProjectSub(idx, sub))
                {
                    return Task::none();
                }
                self.switch_active_project_state(idx);
                self.navigate_to(sub);
                if sub == MainView::DiffAndSync {
                    self.run_injection(true);
                }
                self.persist();
            }
            Message::SelectProject(_)
            | Message::SetActiveProject(_)
            | Message::QuickAddToProject(_)
            | Message::OpenProjectSub(_, _) => {}
            Message::ToggleSidebar => {
                if matches!(self.overlay, OverlayModal::WorkspaceMenu) {
                    self.overlay = OverlayModal::None;
                }
                self.sidebar_collapsed = !self.sidebar_collapsed;
                self.persist();
            }
            Message::ToggleRightSidebar => {
                if matches!(self.overlay, OverlayModal::WorkspaceMenu) {
                    self.overlay = OverlayModal::None;
                }
                if self.right_sidebar_open {
                    if self.guard_dirty_editor(PendingInspectorNav::CloseRightSidebar) {
                        return Task::none();
                    }
                    self.right_sidebar_open = false;
                } else {
                    self.right_sidebar_open = true;
                }
                self.persist();
            }
            Message::ToggleRightSidebarExpanded => {
                self.right_sidebar_expanded = !self.right_sidebar_expanded;
                self.right_sidebar_open = true;
                self.persist();
            }
            Message::ToggleSidebarFilter => {
                self.sidebar_filter_open = !self.sidebar_filter_open;
                if self.sidebar_filter_open {
                    return operation::focus(Id::new(SIDEBAR_FILTER_ID));
                }
                self.sidebar_filter_query.clear();
            }
            Message::SidebarFilterChanged(q) => self.sidebar_filter_query = q,
            Message::ToggleProjectExpand(idx) => {
                if !self.expanded_sidebar_projects.remove(&idx) {
                    self.expanded_sidebar_projects.insert(idx);
                }
            }
            Message::ToggleProjectShowMore(idx) => {
                if !self.expanded_sidebar_more.remove(&idx) {
                    self.expanded_sidebar_more.insert(idx);
                }
            }
            Message::OpenProjectSidebarItem {
                project_idx,
                target,
            } if project_idx < self.projects.len() => {
                if self.guard_dirty_editor(PendingInspectorNav::OpenProjectItem {
                    project_idx,
                    target: target.clone(),
                }) {
                    return Task::none();
                }
                self.switch_active_project_state(project_idx);
                self.expanded_sidebar_projects.insert(project_idx);
                self.open_inspected_target(target);
                self.persist();
            }
            Message::OpenProjectSidebarItem { .. } => {}
            Message::TogglePinnedSection => self.pinned_expanded = !self.pinned_expanded,
            Message::ToggleProjectsSection => self.projects_expanded = !self.projects_expanded,
            Message::ToggleSourcesSection => self.sources_expanded = !self.sources_expanded,
            Message::HoverProject(idx) => self.hovered_project = idx,
            Message::OpenProjectContextMenu(idx) => {
                self.overlay = OverlayModal::ProjectContextMenu(idx);
            }
            Message::OpenWorkspaceMenu => self.overlay = OverlayModal::WorkspaceMenu,
            Message::TogglePinProject(idx) => {
                if let Some(p) = self.projects.get_mut(idx) {
                    p.pinned = !p.pinned;
                    let state = if p.pinned { "Pinned" } else { "Unpinned" };
                    let name = p.name.clone();
                    self.set_status(format!("{state} project '{name}'"), false);
                }
                if matches!(self.overlay, OverlayModal::ProjectContextMenu(_)) {
                    self.overlay = OverlayModal::None;
                }
                self.persist();
            }
            Message::CopyProjectName(idx) => {
                self.overlay = OverlayModal::None;
                if let Some(name) = self.projects.get(idx).map(|p| p.name.clone()) {
                    self.set_status(format!("Copied project name '{name}'"), false);
                    return iced::clipboard::write(name);
                }
            }
            Message::OpenFileManager(idx) => {
                if let Some(p) = self.projects.get(idx) {
                    let path = p.primary_path();
                    if open_in_file_manager(&path) {
                        self.set_status(
                            format!("Opening {} in file manager", path.display()),
                            false,
                        );
                    } else {
                        self.set_status(
                            format!("Failed to open {} in file manager", path.display()),
                            true,
                        );
                    }
                }
                self.overlay = OverlayModal::None;
            }
            Message::PromptDeleteProject(idx) => {
                if idx < self.projects.len() {
                    self.overlay = OverlayModal::DeleteProjectConfirm(idx);
                }
            }
            Message::ConfirmDeleteProject(idx) => {
                if idx < self.projects.len() {
                    if self.guard_dirty_editor(PendingInspectorNav::ConfirmDeleteProject(idx)) {
                        self.overlay = OverlayModal::None;
                        return Task::none();
                    }
                    self.delete_project_at(idx);
                }
            }
            Message::CloseOverlay => self.overlay = OverlayModal::None,
            Message::DismissTop => {
                if self.overlay != OverlayModal::None {
                    self.overlay = OverlayModal::None;
                } else if self.inspected_id.is_some()
                    && !self.guard_dirty_editor(PendingInspectorNav::CloseInspector)
                {
                    self.clear_inspector();
                }
            }
            Message::ToggleSettings => {
                if matches!(self.overlay, OverlayModal::Settings(_)) {
                    self.overlay = OverlayModal::None;
                } else {
                    self.sync_project_budget_input();
                    self.overlay = OverlayModal::Settings(SettingsSection::General);
                }
            }
            Message::FocusSearch => {
                if matches!(self.overlay, OverlayModal::Settings(_)) {
                    return operation::focus(Id::new(SETTINGS_SEARCH_ID));
                }
                if self.overlay == OverlayModal::None {
                    if !matches!(
                        self.view,
                        MainView::PluginsCatalog | MainView::PluginsInstalled
                    ) {
                        self.navigate_to(MainView::PluginsCatalog);
                    }
                    return operation::focus(Id::new(CATALOG_SEARCH_ID));
                }
            }
            Message::OpenSettings(sec) => {
                if let SettingsSection::Project(idx) = sec
                    && idx < self.projects.len()
                {
                    if idx != self.active_project_idx
                        && self.guard_dirty_editor(PendingInspectorNav::OpenProjectSettings(idx))
                    {
                        self.overlay = OverlayModal::None;
                        return Task::none();
                    }
                    self.switch_active_project_state(idx);
                    self.persist();
                }
                self.sync_project_budget_input();
                self.overlay = OverlayModal::Settings(sec);
            }
            Message::OpenCreateProject => {
                self.create_tab = CreateProjectTab::LocalMachine;
                self.draft_folders.clear();
                self.draft_folder_input.clear();
                self.overlay = OverlayModal::CreateProject;
            }
            Message::SelectCreateTab(tab) => self.create_tab = tab,
            Message::DraftFolderInputChanged(v) => self.draft_folder_input = v,
            Message::PickDraftFolderNative => {
                if self.busy_task.is_some() {
                    return Task::none();
                }
                self.busy_task = Some(String::from("Opening folder picker..."));
                self.set_status("Opening native folder picker...", false);
                return spawn_blocking_task(pick_folder_native, |opt| {
                    Message::DraftFolderPicked(opt.flatten())
                });
            }
            Message::DraftFolderPicked(picked) => {
                self.busy_task = None;
                if let Some(dir) = picked {
                    let expanded = config::expand_tilde(dir.trim())
                        .to_string_lossy()
                        .into_owned();
                    if !self.draft_folders.contains(&expanded) {
                        self.draft_folders.push(expanded.clone());
                    }
                    self.set_status(format!("Added folder: {expanded}"), false);
                } else {
                    self.set_status(
                        "No folder selected — type a folder path below and click Add.",
                        false,
                    );
                }
            }
            Message::AddDraftFolderFromInput => {
                let t = self.draft_folder_input.trim();
                if !t.is_empty() {
                    let expanded = config::expand_tilde(t).to_string_lossy().into_owned();
                    if !self.draft_folders.iter().any(|f| f == &expanded) {
                        self.draft_folders.push(expanded);
                        self.draft_folder_input.clear();
                    }
                }
            }
            Message::RemoveDraftFolder(idx) => {
                if idx < self.draft_folders.len() {
                    self.draft_folders.remove(idx);
                }
            }
            Message::ConfirmCreateProject => {
                if !self.draft_folders.is_empty()
                    && self.guard_dirty_editor(PendingInspectorNav::ConfirmCreateProject)
                {
                    self.overlay = OverlayModal::None;
                    return Task::none();
                }
                self.create_project_from_draft();
            }
            Message::SearchChanged(v) => self.search_query = v,
            Message::ToggleCatalogFilter => self.catalog_filter_open = !self.catalog_filter_open,
            Message::SetKindFilter(kind) => self.kind_filter = kind,
            Message::SetSourceFilter(source_id) => self.source_filter = source_id,
            Message::SetCatalogPlatformFilter(platform) => self.platform_filter = platform,
            Message::ToggleExpandPlugin(group_key) => {
                if !self.expanded_plugins.remove(&group_key) {
                    self.expanded_plugins.insert(group_key);
                }
            }
            Message::SaveStandaloneSkill { key, detach } => {
                self.save_standalone_skill(&key, detach)
            }
            Message::DetachStandaloneSkill { id, source_id } => {
                self.detach_standalone_skill(&id, &source_id);
            }
            Message::RemoveStandaloneSkill { id, source_id } => {
                let before = self.standalone_skills.len();
                self.standalone_skills
                    .retain(|r| !(r.id == id && r.source_id == source_id));
                if self.standalone_skills.len() != before {
                    self.persist();
                    self.set_status(
                        format!("Removed standalone skill '{source_id}::{id}'"),
                        false,
                    );
                }
            }
            Message::SourcePathChanged(v) => {
                self.source_path = v;
                self.sync_local_source_path();
                self.persist();
            }
            Message::ReloadSource => return self.handle_reload_source(),
            Message::SourcesReloaded {
                generation,
                outcome,
            } => {
                if generation != self.reload_generation {
                    return Task::none();
                }
                self.apply_reload_outcome(outcome);
                self.persist();
            }
            Message::FetchGitSource(source_id) => return self.handle_fetch_git_source(source_id),
            Message::GitSourceFetched {
                source_id,
                generation,
                result,
            } => {
                if self.git_fetch_generations.get(&source_id).copied() != Some(generation) {
                    return Task::none();
                }
                if !self.sources.iter().any(|s| s.id == source_id && s.enabled) {
                    self.in_flight_git_fetches.remove(&source_id);
                    if self.in_flight_git_fetches.is_empty() {
                        self.busy_task = None;
                    }
                    return Task::none();
                }
                self.apply_git_fetch_result(&source_id, result);
            }
            Message::ToggleSourceEnabled(source_id) => {
                if let Some(src) = self.sources.iter_mut().find(|s| s.id == source_id) {
                    src.enabled = !src.enabled;
                }
                self.reload_generation = self.reload_generation.wrapping_add(1);
                if let Some(generation) = self.git_fetch_generations.get_mut(&source_id) {
                    *generation = generation.wrapping_add(1);
                }
                self.reload_all_sources();
                self.persist();
            }
            Message::RemoveSource(source_id) => {
                let before = self.sources.len();
                self.sources.retain(|s| s.id != source_id);
                if self.sources.len() != before {
                    if self.source_filter.as_deref() == Some(source_id.as_str()) {
                        self.source_filter = None;
                    }
                    self.reload_generation = self.reload_generation.wrapping_add(1);
                    if let Some(generation) = self.git_fetch_generations.get_mut(&source_id) {
                        *generation = generation.wrapping_add(1);
                    }
                    self.reload_all_sources();
                    self.persist();
                }
            }
            Message::NewSourceIdChanged(v) => self.new_source_id = v,
            Message::NewSourceLocationChanged(v) => self.new_source_location = v,
            Message::NewSourceGitRefChanged(v) => self.new_source_git_ref = v,
            Message::ToggleNewSourceIsGit => self.new_source_is_git = !self.new_source_is_git,
            Message::AddSource => self.handle_add_source(),
            Message::InspectComponent(id) => {
                let target = InspectedTarget::Catalog(id);
                if !self.guard_dirty_editor(PendingInspectorNav::InspectTarget(target.clone())) {
                    self.open_inspected_target(target);
                }
            }
            Message::InspectInventory {
                folder_root,
                relative_path,
            } => {
                let target = InspectedTarget::Inventory {
                    folder_root,
                    relative_path,
                };
                if !self.guard_dirty_editor(PendingInspectorNav::InspectTarget(target.clone())) {
                    self.open_inspected_target(target);
                }
            }
            Message::InspectFilePath(path) => {
                let target = InspectedTarget::FilePath(path);
                if !self.guard_dirty_editor(PendingInspectorNav::InspectTarget(target.clone())) {
                    self.open_inspected_target(target);
                }
            }
            Message::RightSearchChanged(q) => self.right_search_query = q,
            Message::SubmitRightSearch => {
                if let Some(target) = self.resolve_right_search_target() {
                    if !self.guard_dirty_editor(PendingInspectorNav::InspectTarget(target.clone()))
                    {
                        self.open_inspected_target(target);
                    }
                } else if !self.right_search_query.trim().is_empty() {
                    self.set_status(
                        format!(
                            "No matching file or component for '{}'",
                            self.right_search_query.trim()
                        ),
                        false,
                    );
                }
            }
            Message::BackToRightHome => {
                if !self.guard_dirty_editor(PendingInspectorNav::BackToRightHome) {
                    self.clear_inspector();
                    self.right_sidebar_open = true;
                }
            }
            Message::PickOpenFileNative => {
                if self.busy_task.is_some() {
                    return Task::none();
                }
                self.busy_task = Some(String::from("Opening file picker..."));
                self.set_status("Opening native file picker...", false);
                return spawn_blocking_task(pick_file_native, |opt| {
                    Message::OpenFilePicked(opt.flatten())
                });
            }
            Message::OpenFilePicked(picked) => {
                self.busy_task = None;
                if let Some(raw) = picked {
                    let path = config::expand_tilde(raw.trim());
                    let target = InspectedTarget::FilePath(path);
                    if !self.guard_dirty_editor(PendingInspectorNav::InspectTarget(target.clone()))
                    {
                        self.open_inspected_target(target);
                    }
                } else {
                    self.set_status(
                        "No file selected — type a path in the right sidebar search bar.",
                        false,
                    );
                }
            }
            Message::ToggleEditMode => {
                if let Some(f) = self.inspected_file.as_mut() {
                    if f.editable {
                        f.edit_mode = !f.edit_mode;
                    } else if let Some(reason) = &f.read_only_reason {
                        let msg = reason.clone();
                        self.set_status(msg, false);
                    }
                }
            }
            Message::EditorAction(action) => {
                let validate = self.validate_skill_on_save;
                let is_edit = matches!(&action, text_editor::Action::Edit(_));
                if let Some(f) = self.inspected_file.as_mut()
                    && f.editable
                {
                    f.content.perform(action);
                    if is_edit {
                        let text = f.content.text();
                        let cur_hash = sha256_hex(text.as_bytes());
                        f.dirty = cur_hash != f.original_hash;
                        f.line_count = text.lines().count();
                        f.token_count = compute_inspected_tokens(&text, f.is_skill_md);
                        f.validation_error = if f.is_skill_md && validate {
                            parse_skill_markdown(&text).err().map(|e| e.to_string())
                        } else {
                            None
                        };
                    }
                }
            }
            Message::SaveInspectedFile => {
                self.save_inspected_file(false);
            }
            Message::OverwriteExternalChange => {
                self.save_inspected_file(true);
            }
            Message::ReloadInspectedFileFromDisk | Message::RevertInspectedFile => {
                if let Some(target) = self.inspected_id.clone() {
                    self.load_inspected_file_for_target(&target);
                    self.pending_inspector_nav = None;
                    self.invalidate_active_reports();
                    if let Some(p) = self.active_project_mut() {
                        p.refresh_disk_sync_cache();
                    }
                    self.refresh_active_project_inventory();
                    self.set_status("Reloaded file from disk", false);
                }
            }
            Message::ConfirmPendingSaveAndContinue => {
                if self.save_inspected_file(false)
                    && let Some(nav) = self.pending_inspector_nav.take()
                {
                    self.execute_pending_nav(nav);
                }
            }
            Message::ConfirmPendingDiscardAndContinue => {
                if let Some(nav) = self.pending_inspector_nav.take() {
                    if let Some(f) = self.inspected_file.as_mut() {
                        f.dirty = false;
                    }
                    if matches!(
                        nav,
                        PendingInspectorNav::CloseRightSidebar
                            | PendingInspectorNav::DisableSidebarFileEdits
                    ) {
                        if let Some(target) = self.inspected_id.clone() {
                            self.load_inspected_file_for_target(&target);
                        } else {
                            self.inspected_file = None;
                        }
                    }
                    self.execute_pending_nav(nav);
                }
            }
            Message::CancelPendingNav => self.pending_inspector_nav = None,
            Message::OpenContainingFolder(path) => {
                let target_dir = if path.is_file() {
                    path.parent().unwrap_or(path.as_path())
                } else {
                    path.as_path()
                };
                if open_in_file_manager(target_dir) {
                    self.set_status(
                        format!("Opening {} in file manager", target_dir.display()),
                        false,
                    );
                } else {
                    self.set_status(
                        format!("Failed to open {} in file manager", target_dir.display()),
                        true,
                    );
                }
            }
            Message::CloseInspector => {
                if !self.guard_dirty_editor(PendingInspectorNav::CloseInspector) {
                    self.clear_inspector();
                }
            }
            Message::CopyComponentId(id) => {
                self.set_status(format!("Copied component ID '{id}'"), false);
                return iced::clipboard::write(id);
            }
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
                    if let Some(p) = self.active_project_mut()
                        && !p.member_folders.contains(&expanded)
                    {
                        p.member_folders.push(expanded.clone());
                        p.last_report = None;
                        p.last_multi_report = None;
                        p.refresh_disk_sync_cache();
                    }
                    self.refresh_active_project_inventory();
                    self.persist();
                    self.set_status(format!("Added member folder: {expanded}"), false);
                } else {
                    self.set_status("No folder selected — type a path and click Add.", false);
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
            Message::SettingsSearchChanged(v) => self.settings_search = v,
            Message::SetDefaultMode(m) => {
                self.default_mode = m;
                self.persist();
            }
            Message::ToggleTier1Prompt => {
                self.prompt_tier1 = !self.prompt_tier1;
                self.persist();
            }
            Message::ToggleIncludeTier3 => {
                self.include_tier3 = !self.include_tier3;
                self.refresh_derived_caches();
                self.persist();
            }
            Message::ToggleDefaultMcpGateway => {
                self.default_strategy = match self.default_strategy {
                    InjectionStrategy::McpGateway => InjectionStrategy::ManagedCopy,
                    _ => InjectionStrategy::McpGateway,
                };
                self.persist();
            }
            Message::ToggleProjectMcpGateway(idx) => {
                if let Some(p) = self.projects.get_mut(idx) {
                    p.injection_strategy = match p.injection_strategy {
                        InjectionStrategy::McpGateway => InjectionStrategy::ManagedCopy,
                        _ => InjectionStrategy::McpGateway,
                    };
                    p.last_report = None;
                    p.last_multi_report = None;
                    p.refresh_disk_sync_cache();
                    let mode_label = match p.injection_strategy {
                        InjectionStrategy::McpGateway => "MCP Gateway (zero-file)",
                        _ => "Managed Copy",
                    };
                    let name = p.name.clone();
                    self.refresh_project_inventory(idx);
                    if idx == self.active_project_idx {
                        self.refresh_derived_caches();
                    }
                    self.set_status(format!("{name}: strategy set to {mode_label}"), false);
                    self.persist();
                }
            }
            Message::SetConflictPolicyAsk(v) => {
                self.conflict_ask = v;
                self.persist();
            }
            Message::BudgetLimitChanged(v) => {
                self.budget_limit_input = v;
                self.persist();
            }
            Message::SetDefaultPlatform(p) => {
                self.default_platform = p;
                self.persist();
            }
            Message::ToggleRightSidebarDefault => {
                if self.right_sidebar_open
                    && self.guard_dirty_editor(PendingInspectorNav::CloseRightSidebar)
                {
                    return Task::none();
                }
                self.right_sidebar_open = !self.right_sidebar_open;
                self.persist();
            }
            Message::ToggleRightSidebarExpandedDefault => {
                self.right_sidebar_expanded = !self.right_sidebar_expanded;
                self.persist();
            }
            Message::ToggleValidateSkillOnSave => {
                self.validate_skill_on_save = !self.validate_skill_on_save;
                if let Some(f) = self.inspected_file.as_mut() {
                    if f.is_skill_md && self.validate_skill_on_save {
                        let text = f.content.text();
                        f.validation_error =
                            parse_skill_markdown(&text).err().map(|e| e.to_string());
                    } else {
                        f.validation_error = None;
                    }
                }
                self.persist();
            }
            Message::ToggleAllowSidebarFileEdits => {
                if self.allow_sidebar_file_edits
                    && self.guard_dirty_editor(PendingInspectorNav::DisableSidebarFileEdits)
                {
                    return Task::none();
                }
                self.allow_sidebar_file_edits = !self.allow_sidebar_file_edits;
                if let Some(path) = self.inspected_file.as_ref().map(|f| f.path.clone()) {
                    let (editable, reason) = self.authorize_file_edit(&path);
                    if let Some(f) = self.inspected_file.as_mut() {
                        f.editable = editable;
                        f.read_only_reason = reason;
                        if !editable {
                            f.edit_mode = false;
                        }
                    }
                }
                self.persist();
            }
            Message::ProjectBudgetLimitChanged(idx, v) => {
                self.project_budget_input = v.clone();
                if let Ok(limit) = v.trim().parse::<usize>()
                    && let Some(p) = self.projects.get_mut(idx)
                {
                    p.budget_limit = limit.max(500);
                }
                if idx == self.active_project_idx {
                    self.refresh_derived_caches();
                }
                self.persist();
            }
            Message::OpenConfigFolder => {
                let dir = self
                    .config_path
                    .as_deref()
                    .and_then(Path::parent)
                    .filter(|p| !p.as_os_str().is_empty())
                    .map(Path::to_path_buf);
                self.open_dir_with_status(dir, "No config directory configured.");
            }
            Message::OpenCacheFolder => {
                let dir = self.effective_cache_root();
                self.open_dir_with_status(dir, "No cache directory configured.");
            }
            Message::OpenStandaloneSkillsFolder => {
                let dir = self.standalone_skills_dir();
                self.open_dir_with_status(dir, "No standalone-skills directory available.");
            }
        }
        Task::none()
    }

    fn open_dir_with_status(&mut self, dir: Option<std::path::PathBuf>, missing_msg: &str) {
        if let Some(dir) = dir {
            let _ = fs::create_dir_all(&dir);
            if open_in_file_manager(&dir) {
                self.set_status(format!("Opening {}", dir.display()), false);
            } else {
                self.set_status(format!("Failed opening {}", dir.display()), true);
            }
        } else {
            self.set_status(missing_msg, true);
        }
    }
}

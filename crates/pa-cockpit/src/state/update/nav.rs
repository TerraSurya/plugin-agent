//! Navigation, project switching, sidebar, modal, and create-project handlers.

use iced::Task;
use iced::widget::{Id, operation};

use crate::config;
use crate::state::os::{open_in_file_manager, pick_folder_native, spawn_blocking_task};
use crate::state::types::{
    CATALOG_SEARCH_ID, MainView, Message, OverlayModal, PendingInspectorNav, SETTINGS_SEARCH_ID,
    SIDEBAR_FILTER_ID, SettingsSection,
};
use crate::state::{Cockpit, install::Form};

impl Cockpit {
    fn add_draft_folder(&mut self, path: &str) -> bool {
        if path.trim().is_empty() {
            self.form_feedback = Some("Enter a folder path or choose Add Folder.".into());
            return false;
        }
        let expanded = config::expand_tilde(path.trim())
            .to_string_lossy()
            .into_owned();
        if self.draft_folders.contains(&expanded) {
            self.form_feedback = Some("This folder is already in the project.".into());
            return false;
        }
        let folder = std::path::Path::new(&expanded);
        if folder.exists() && !folder.is_dir() {
            self.form_feedback = Some("Select a folder, not a file.".into());
            return false;
        }
        if !folder.is_dir() {
            self.form_feedback =
                Some("Folder not found. Check the path before creating this project.".into());
            return false;
        }
        self.draft_folders.push(expanded);
        true
    }

    pub(super) fn handle_nav_msg(&mut self, msg: Message) -> Task<Message> {
        match msg {
            Message::Noop => {}
            Message::WindowResized(w, h) => {
                self.panes.resize(self.viewport_size.0, w);
                self.viewport_size = (w.max(320.0), h.max(240.0));
            }
            Message::DismissStatus => self.status_dismissed = self.busy_task.is_none(),
            Message::OpenPluginsCatalog => self.navigate_to(MainView::PluginsCatalog),
            Message::OpenPluginsInstalled => self.navigate_to(MainView::PluginsInstalled),
            Message::OpenInstallPreview => {
                let preferred = self
                    .active_project()
                    .map_or(self.default_platform, |project| project.target_platform);
                let target = if self.install.mode.is_some() {
                    preferred
                } else {
                    Form::global_host(preferred, self.default_platform)
                };
                self.install.sync_host_if_idle(target);
                self.navigate_to(MainView::InstallPreview);
            }
            Message::Install(action) => return self.install.update(self.default_platform, action),
            Message::ReviewProjectScope => {
                if self.view != MainView::InstallPreview || self.install.pending.is_some() {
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
            Message::ToggleSidebar | Message::ToggleSidebarDefault => {
                if matches!(self.overlay, OverlayModal::WorkspaceMenu) {
                    self.overlay = OverlayModal::None;
                }
                if self.viewport_size.0 < crate::state::DESKTOP
                    && matches!(msg, Message::ToggleSidebar)
                {
                    self.panes.projects = !self.panes.projects;
                    self.panes.editor = false;
                    return Task::none();
                }
                self.sidebar_collapsed = !self.sidebar_collapsed;
                self.persist();
            }
            Message::ToggleRightSidebar => {
                if matches!(self.overlay, OverlayModal::WorkspaceMenu) {
                    self.overlay = OverlayModal::None;
                }
                if self.viewport_size.0 < crate::state::SPLIT {
                    self.panes.projects = false;
                    if self.panes.editor
                        && self.guard_dirty_editor(PendingInspectorNav::CloseRightSidebar)
                    {
                        return Task::none();
                    }
                    self.panes.editor = !self.panes.editor;
                    if self.panes.editor {
                        self.right_sidebar_open = true;
                    }
                    return Task::none();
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
            Message::OpenWorkspaceMenu | Message::RailMenu => {
                self.panes.menu_left = matches!(msg, Message::RailMenu);
                self.overlay = OverlayModal::WorkspaceMenu;
            }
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
                } else if self.panes.projects {
                    self.panes.projects = false;
                } else if self.panes.rename {
                    self.panes.rename = false;
                } else if self.files_visible() {
                    self.set_files_visible(false);
                } else if self.panes.editor {
                    return self.update(Message::ToggleRightSidebar);
                } else if self.editor_visible()
                    && self.inspected_id.is_some()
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
                self.draft_name.clear();
                self.draft_folders.clear();
                self.draft_folder_input.clear();
                self.overlay = OverlayModal::CreateProject;
            }
            Message::DraftFolderInputChanged(v) => self.draft_folder_input = v,
            Message::PickDraftFolderNative => {
                if self.busy_task.is_some() {
                    return Task::none();
                }
                self.busy_task = Some(String::from("Opening folder picker..."));
                return spawn_blocking_task(pick_folder_native, |opt| {
                    Message::DraftFolderPicked(opt.flatten())
                });
            }
            Message::DraftFolderPicked(picked) => {
                self.busy_task = None;
                if self.overlay != OverlayModal::CreateProject {
                    return Task::none();
                }
                self.form_feedback = None;
                if let Some(dir) = picked.as_deref() {
                    if !self.add_draft_folder(dir) {
                        return Task::none();
                    }
                } else {
                    self.form_feedback = Some(
                        "No folder selected. Choose a folder or paste its path and click Add."
                            .into(),
                    );
                }
                self.set_status(
                    if picked.is_some() {
                        "Folder selection complete."
                    } else {
                        "No folder selected."
                    },
                    false,
                );
            }
            Message::AddDraftFolderFromInput => {
                let input = self.draft_folder_input.clone();
                if self.add_draft_folder(&input) {
                    self.draft_folder_input.clear();
                }
            }
            Message::RemoveDraftFolder(idx) => {
                if idx < self.draft_folders.len() {
                    self.draft_folders.remove(idx);
                }
            }
            Message::ConfirmCreateProject => {
                if !self.draft_folder_input.trim().is_empty() {
                    let input = self.draft_folder_input.clone();
                    if !self.add_draft_folder(&input) {
                        return Task::none();
                    }
                    self.draft_folder_input.clear();
                }
                if self
                    .draft_folders
                    .iter()
                    .any(|p| !std::path::Path::new(p).is_dir())
                {
                    self.form_feedback =
                        Some("A folder is no longer available. Remove or restore it first.".into());
                    return Task::none();
                }
                if !self.draft_folders.is_empty()
                    && self.guard_dirty_editor(PendingInspectorNav::ConfirmCreateProject)
                {
                    self.overlay = OverlayModal::None;
                    return Task::none();
                }
                self.create_project_from_draft();
            }

            _ => unreachable!("unexpected message routed to handle_nav_msg"),
        }
        Task::none()
    }
}

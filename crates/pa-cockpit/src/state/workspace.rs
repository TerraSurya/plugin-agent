//! Transient pane layout, focus recovery and project-scoped quick actions.
use super::{
    Cockpit, InspectedTarget, Message, OverlayModal, PendingInspectorNav, RIGHT_SEARCH_ID,
};
use iced::{
    Task,
    widget::{Id, operation},
};
use std::path::{Path, PathBuf};

pub const SPLIT: f32 = 960.;
pub const DESKTOP: f32 = 1280.;

#[derive(Debug, Default)]
pub struct Panes {
    pub projects: bool,
    pub editor: bool,
    pub files: bool,
    pub split_files: bool,
    pub menu_left: bool,
    pub rename: bool,
    pub save_failure: Option<String>,
    pub filter: String,
    pub directory: PathBuf,
    pub entries: Vec<(PathBuf, bool)>,
    pub previous: Option<PathBuf>,
    pub prompt_focus: usize,
}

impl Panes {
    pub fn resize(&mut self, old: f32, new: f32) {
        if (old < DESKTOP) != (new < DESKTOP) {
            self.projects = false;
        }
        if (old < SPLIT) != (new < SPLIT) {
            self.editor = false;
        }
        if (SPLIT..DESKTOP).contains(&new) && !(SPLIT..DESKTOP).contains(&old) {
            self.split_files = false;
        }
    }
    pub fn show_editor(&mut self, width: f32) {
        self.projects = false;
        self.editor = width < SPLIT;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkspaceAction {
    Readme,
    Agents,
    Terminal,
}

impl WorkspaceAction {
    pub fn resolve(self, root: &Path) -> Option<PathBuf> {
        let root = root.canonicalize().ok().filter(|p| p.is_dir())?;
        let name = match self {
            Self::Terminal => return Some(root),
            Self::Agents => "AGENTS.md",
            Self::Readme => "README.md",
        };
        Self::project_file(&root, &root.join(name))
    }

    fn project_file(root: &Path, path: &Path) -> Option<PathBuf> {
        let file = path.canonicalize().ok()?;
        (file.starts_with(root) && file.is_file()).then_some(file)
    }
}

pub fn budget_hint(input: &str) -> Option<&'static str> {
    match input.trim().parse::<usize>() {
        Ok(0..500) => Some("Minimum applied: 500 tokens."),
        Err(_) => Some("Enter a whole number of tokens."),
        _ => None,
    }
}

fn focus(id: &'static str) -> Task<Message> {
    operation::focus(Id::new(id))
}
const PROMPT: [&str; 3] = ["cancel", "discard", "continue"];

impl Cockpit {
    pub fn rail_visible(&self) -> bool {
        self.viewport_size.0 >= DESKTOP && !self.sidebar_collapsed
    }
    pub fn editor_visible(&self) -> bool {
        self.right_sidebar_open && (self.viewport_size.0 >= SPLIT || self.panes.editor)
    }
    pub fn files_visible(&self) -> bool {
        self.editor_visible()
            && self.inspected_file.is_some()
            && if (SPLIT..DESKTOP).contains(&self.viewport_size.0) {
                self.panes.split_files
            } else {
                self.panes.files
            }
    }
    pub(super) fn set_files_visible(&mut self, visible: bool) {
        if (SPLIT..DESKTOP).contains(&self.viewport_size.0) {
            self.panes.split_files = visible;
        } else {
            self.panes.files = visible;
        }
    }
    pub fn editor_width(&self) -> f32 {
        if self.viewport_size.0 < SPLIT {
            self.viewport_size.0 - 16.
        } else if self.viewport_size.0 >= DESKTOP
            && (self.files_visible() || self.right_sidebar_expanded)
        {
            556.
        } else {
            360.
        }
    }
    pub fn content_width(&self) -> f32 {
        self.viewport_size.0
            - 40.
            - if self.rail_visible() { 260. } else { 0. }
            - if self.editor_visible() && !self.panes.editor {
                self.editor_width() + 8.
            } else {
                0.
            }
    }

    fn checked_workspace_root(&self, path: &Path) -> Option<PathBuf> {
        let canonical = path.canonicalize().ok()?;
        if self.is_inside_git_cache(&canonical) {
            return None;
        }
        self.active_project()?.checked_root(path, &canonical)
    }

    pub(super) fn can_open_workspace_file(&self, path: &Path) -> bool {
        self.checked_workspace_root(path).is_some() && path.is_file()
    }

    pub(super) fn refresh_files(&mut self) {
        self.panes.filter.clear();
        let dir = self
            .inspected_file
            .as_ref()
            .and_then(|f| f.path.parent())
            .map(Path::to_owned);
        if let Some(dir) = dir {
            self.list_folder(&dir);
        } else {
            self.panes.entries.clear();
            self.panes.directory.clear();
        }
    }

    fn list_folder(&mut self, dir: &Path) {
        self.panes.entries.clear();
        self.panes.directory.clear();
        let Some(root) = self
            .inspected_file
            .as_ref()
            .and_then(|file| self.checked_workspace_root(&file.path))
        else {
            return;
        };
        if !dir.starts_with(&root) || !dir.is_dir() || self.checked_workspace_root(dir).is_none() {
            return;
        }
        self.panes.directory = dir.to_owned();
        if dir != root
            && let Some(parent) = dir.parent()
        {
            self.panes.entries.push((parent.to_owned(), true));
        }
        if let Ok(entries) = dir.read_dir() {
            let mut files: Vec<_> = entries
                .flatten()
                .take(1000)
                .filter_map(|e| {
                    let t = e.file_type().ok()?;
                    (t.is_dir() || t.is_file()).then(|| (e.path(), t.is_dir()))
                })
                .collect();
            files.sort_by(|(a, x), (b, y)| y.cmp(x).then(a.cmp(b)));
            self.panes.entries.extend(files);
        }
    }

    fn editor_focus(&self) -> Task<Message> {
        if !self.editor_visible() {
            return focus("editor-toggle");
        }
        match &self.inspected_file {
            Some(f) if f.edit_mode => focus("document"),
            Some(_) => focus("file-tab"),
            None => focus(RIGHT_SEARCH_ID),
        }
    }

    pub fn update(&mut self, msg: Message) -> Task<Message> {
        let pending = self.pending_inspector_nav.is_some();
        if pending {
            // Revalidate before the prompt can save or clear the current draft.
            if matches!(
                msg,
                Message::ConfirmPendingSaveAndContinue | Message::ConfirmPendingDiscardAndContinue
            ) && let Some(PendingInspectorNav::WorkspaceFile(path)) = &self.pending_inspector_nav
                && !self.can_open_workspace_file(path)
            {
                self.set_status("File no longer available. Your draft is unchanged.", true);
                return self.update(Message::CancelPendingNav);
            }
            match msg {
                Message::DismissTop => return self.update(Message::CancelPendingNav),
                Message::CycleFocus(reverse) => {
                    self.panes.prompt_focus =
                        (self.panes.prompt_focus + if reverse { 2 } else { 1 }) % 3;
                    return focus(PROMPT[self.panes.prompt_focus]);
                }
                Message::RequestExit
                | Message::ToggleEditMode
                | Message::ToggleSidebar
                | Message::ToggleRightSidebar
                | Message::ToggleSettings
                | Message::OpenCreateProject
                | Message::FocusSearch
                | Message::NavigateBack
                | Message::NavigateForward
                | Message::EditorAction(_)
                | Message::SaveShortcut => return Task::none(),
                _ => {}
            }
        }
        if !matches!(
            self.overlay,
            OverlayModal::None | OverlayModal::WorkspaceMenu
        ) && matches!(
            msg,
            Message::ToggleSidebar
                | Message::ToggleRightSidebar
                | Message::SaveShortcut
                | Message::NavigateBack
                | Message::NavigateForward
        ) {
            return Task::none();
        }
        let resize = matches!(msg, Message::WindowResized(..));
        let rail = self.rail_visible() || self.panes.projects;
        let editor = self.editor_visible();
        let files = self.files_visible();
        let restoring = matches!(
            msg,
            Message::CancelPendingNav
                | Message::ToggleEditMode
                | Message::ToggleRightSidebar
                | Message::CloseInspector
                | Message::DismissTop
        );
        let mode_change = matches!(msg, Message::ToggleEditMode);
        let toggling = matches!(msg, Message::ToggleSidebar);
        let previous = self.inspected_id.clone();
        let project = self.active_project_idx;
        if matches!(
            msg,
            Message::OpenProjectSub(..)
                | Message::SelectProject(_)
                | Message::QuickAddToProject(_)
                | Message::OpenInstallPreview
                | Message::OpenPluginsCatalog
                | Message::OpenPluginsInstalled
                | Message::OpenDiffView
                | Message::OpenCreateProject
                | Message::OpenSettings(_)
        ) {
            self.panes.projects = false;
            self.panes.editor = false;
            self.panes.rename = false;
        }
        let had_overlay = self.overlay != OverlayModal::None;
        let task = self.dispatch(msg);
        if !self.right_sidebar_open {
            self.panes.editor = false;
        }
        if project != self.active_project_idx {
            self.panes.previous = None;
            self.panes.rename = false;
            self.panes.entries.clear();
        }
        if self.pending_inspector_nav.is_some() {
            if !pending || self.panes.save_failure.is_some() && !resize {
                self.panes.prompt_focus = 0;
                return task.chain(focus(if self.panes.save_failure.is_some() {
                    "save-error"
                } else {
                    "cancel"
                }));
            }
            return task;
        }
        if self.overlay != OverlayModal::None {
            if !had_overlay {
                // Clear keyboard focus behind the overlay before its first Tab.
                return task.chain(focus("modal-start"));
            }
            return task;
        }
        if previous != self.inspected_id
            && project == self.active_project_idx
            && let Some(InspectedTarget::FilePath(path)) = &previous
        {
            self.panes.previous = self.can_open_workspace_file(path).then(|| path.clone());
        }
        if mode_change && self.inspected_file.as_ref().is_some_and(|f| !f.edit_mode) {
            return task.chain(focus("document-mode"));
        }
        if files
            && !self.files_visible()
            && self.editor_visible()
            && self.inspected_file.is_some()
            && !pending
            && !self.panes.projects
        {
            return task.chain(focus("files-toggle"));
        }
        if resize
            && rail
            && !self.rail_visible()
            && self.editor_visible()
            && self.inspected_file.as_ref().is_some_and(|f| f.edit_mode)
        {
            return task.chain(self.editor_focus());
        }
        if toggling
            || (rail && !(self.rail_visible() || self.panes.projects) && (resize || restoring))
        {
            return task.chain(focus(if self.panes.projects || self.rail_visible() {
                "active-project"
            } else {
                "projects-toggle"
            }));
        }
        if editor && !self.editor_visible()
            || pending
            || restoring
            || previous != self.inspected_id
            || !editor && self.editor_visible() && !resize
        {
            return task.chain(self.editor_focus());
        }
        task
    }

    pub(super) fn handle_workspace(&mut self, msg: Message) -> Task<Message> {
        match msg {
            Message::CycleFocus(reverse) => {
                let scope = if self.overlay != OverlayModal::None {
                    Some("active-overlay")
                } else if self.panes.projects {
                    Some("folded-projects")
                } else {
                    None
                };
                return crate::focus::cycle(reverse, scope);
            }
            Message::SaveShortcut => {
                if self.editor_visible()
                    && !self.panes.projects
                    && (!self.files_visible() || self.editor_width() >= 556.)
                    && self.overlay == OverlayModal::None
                    && self
                        .inspected_file
                        .as_ref()
                        .is_some_and(|f| f.editable && f.dirty && !f.external_conflict)
                {
                    self.save_inspected_file(false);
                }
            }
            Message::ToggleFiles => {
                self.set_files_visible(!self.files_visible());
                if self.files_visible() {
                    self.refresh_files();
                    return focus("files-filter");
                }
            }
            Message::OpenWorkspaceFile(path) => {
                if !self.can_open_workspace_file(&path) {
                    self.set_status("File unavailable. Choose a file inside this project.", true);
                } else if !self.guard_dirty_editor(PendingInspectorNav::WorkspaceFile(path.clone()))
                {
                    self.open_inspected_target(InspectedTarget::FilePath(path));
                }
            }
            Message::BrowseFolder(path) => {
                self.panes.filter.clear();
                self.list_folder(&path);
            }
            Message::FileFilter(q) => self.panes.filter = q,
            Message::RenameProject => {
                self.panes.rename = !self.panes.rename;
                if self.panes.rename {
                    return focus("rename");
                }
            }
            Message::DraftNameChanged(name) => self.draft_name = name,
            Message::QuickAction(action) => {
                self.overlay = OverlayModal::None;
                let Some(path) = self
                    .active_project()
                    .and_then(|p| action.resolve(&p.primary_path()))
                else {
                    self.set_status("Project folder or document unavailable. Check that it exists inside this project.",true);
                    return Task::none();
                };
                if action == WorkspaceAction::Terminal {
                    if !super::os::open_terminal(&path) {
                        self.set_status("Could not launch a terminal for this folder.", true);
                    }
                } else {
                    return self.update(Message::InspectFilePath(path));
                }
            }
            _ => unreachable!(),
        }
        Task::none()
    }
}

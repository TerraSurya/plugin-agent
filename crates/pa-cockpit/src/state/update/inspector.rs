//! Right-sidebar inspector and embedded editor handlers.

use iced::Task;
use iced::widget::text_editor;
use pa_core::{parse_skill_markdown, sha256_hex};

use crate::config;
use crate::state::Cockpit;
use crate::state::inspector::{compute_inspected_tokens, draft_size_error};
use crate::state::os::{open_in_file_manager, pick_file_native, spawn_blocking_task};
use crate::state::types::{InspectedTarget, Message, PendingInspectorNav};

impl Cockpit {
    pub(super) fn handle_inspector_msg(&mut self, msg: Message) -> Task<Message> {
        match msg {
            Message::RequestExit => {
                if !self.guard_dirty_editor(PendingInspectorNav::Exit) {
                    return iced::exit();
                }
                self.overlay = crate::state::OverlayModal::None;
                self.panes.show_editor(self.viewport_size.0);
                self.panes.split_files = false;
            }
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
                let needs_save = self
                    .inspected_file
                    .as_ref()
                    .is_some_and(|f| f.editable && f.edit_mode && f.dirty);
                if needs_save && !self.save_inspected_file(false) {
                    return Task::none();
                }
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
                    && f.edit_mode
                {
                    f.content.perform(action);
                    if is_edit {
                        if f.size_error.as_ref() == Some(&self.status_message) {
                            self.status_dismissed = true;
                        }
                        f.save_error = None;
                        let text = f.content.text();
                        f.size_error = draft_size_error(&text);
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
            Message::RevertInspectedFile => {
                self.guard_dirty_editor(PendingInspectorNav::Revert);
            }
            Message::ReloadInspectedFileFromDisk => {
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
                if !self.save_inspected_file(false) {
                    self.panes.save_failure = Some(self.status_message.clone());
                } else if let Some(nav) = self.pending_inspector_nav.take() {
                    return self.execute_pending_nav(nav);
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
                    return self.execute_pending_nav(nav);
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

            _ => unreachable!("unexpected message routed to handle_inspector_msg"),
        }
        Task::none()
    }
}

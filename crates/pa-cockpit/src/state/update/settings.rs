//! Settings, budget, platform default, and utility directory handlers.

use std::fs;
use std::path::Path;

use iced::Task;
use pa_core::{InjectionStrategy, parse_skill_markdown};

use crate::state::Cockpit;
use crate::state::os::open_in_file_manager;
use crate::state::types::{Message, PendingInspectorNav};

impl Cockpit {
    pub(super) fn handle_settings_msg(&mut self, msg: Message) -> Task<Message> {
        match msg {
            Message::SettingsSearchChanged(v) => self.settings_search = v,
            Message::SetThemeMode(mode) => {
                self.theme_mode = mode;
                crate::theme::set_theme(mode);
                self.persist();
            }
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

            _ => unreachable!("unexpected message routed to handle_settings_msg"),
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

//! Catalog filter, standalone skill, and source management handlers.

use iced::Task;

use crate::state::Cockpit;
use crate::state::types::Message;

impl Cockpit {
    pub(super) fn handle_source_msg(&mut self, msg: Message) -> Task<Message> {
        match msg {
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

            _ => unreachable!("unexpected message routed to handle_source_msg"),
        }
        Task::none()
    }
}

//! Upstream source indexing, offline reload, and async Git fetch orchestration.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use iced::Task;
use pa_adapters::{
    DEFAULT_ECC_REPO_URL, GitSource, UpstreamIndex, index_upstream_tree, resolve_head_sha,
    validate_source_id, xdg_sources_cache_dir,
};
use pa_core::ProviderKind;

use crate::config::{self, SourceConfig};

use super::Cockpit;
use super::os::spawn_blocking_task;
use super::types::{Message, OverlayModal, SourceReloadOutcome};

pub(super) fn default_sources() -> Vec<SourceConfig> {
    let mut sources = vec![SourceConfig {
        id: String::from("ecc"),
        provider: ProviderKind::Git,
        location: DEFAULT_ECC_REPO_URL.to_string(),
        git_ref: Some(String::from("main")),
        enabled: true,
        pinned_sha: None,
    }];
    if Path::new("plugins").is_dir() {
        sources.push(SourceConfig {
            id: String::from("local"),
            provider: ProviderKind::Local,
            location: String::from("plugins"),
            git_ref: None,
            enabled: true,
            pinned_sha: None,
        });
    }
    sources
}

pub(super) fn first_local_source_path(sources: &[SourceConfig]) -> String {
    sources
        .iter()
        .find(|s| s.enabled && s.provider == ProviderKind::Local)
        .map(|s| s.location.clone())
        .unwrap_or_else(|| String::from("plugins"))
}

impl Cockpit {
    pub(super) fn sync_local_source_path(&mut self) {
        let trimmed = self.source_path.trim().to_string();
        if let Some(local) = self
            .sources
            .iter_mut()
            .find(|s| s.id == "local" && s.provider == ProviderKind::Local)
        {
            local.location = trimmed;
            local.enabled = !local.location.is_empty();
        } else if !trimmed.is_empty() {
            self.sources.push(SourceConfig {
                id: String::from("local"),
                provider: ProviderKind::Local,
                location: trimmed,
                git_ref: None,
                enabled: true,
                pinned_sha: None,
            });
        }
    }

    pub fn reload_source_index(&mut self) {
        self.reload_all_sources();
    }

    /// Offline-safe reload of all enabled local and already-cached Git sources.
    /// Never runs network `git clone` or `git fetch`.
    pub fn reload_all_sources(&mut self) {
        let outcome = scan_sources_offline(&self.sources, self.cache_root.as_deref());
        self.apply_reload_outcome(outcome);
    }

    pub fn apply_reload_outcome(&mut self, outcome: SourceReloadOutcome) {
        self.source_indices = outcome.indices;
        self.source_roots = outcome.roots;
        for src in &mut self.sources {
            if let Some(sha) = outcome.pinned_shas.get(&src.id) {
                src.pinned_sha = Some(sha.clone());
            }
        }
        if self.in_flight_git_fetches.is_empty() {
            self.busy_task = None;
        }
        self.refresh_active_project_inventory();
        if outcome.loaded_sources == 0 {
            self.set_status(
                "No indexed sources yet — configure or fetch a source in Settings.",
                false,
            );
        } else {
            self.set_status(
                format!(
                    "Indexed {} item(s) across {} source(s)",
                    outcome.total_items, outcome.loaded_sources
                ),
                false,
            );
        }
    }

    /// Performs a shallow clone/fetch and rebuilds `index.json` inside `cache_root`.
    #[cfg(test)]
    pub fn fetch_git_source_with_cache_root(&mut self, source_id: &str, cache_root: &Path) {
        let Some((location, git_ref)) = self
            .sources
            .iter()
            .find(|s| s.id == source_id && s.provider == ProviderKind::Git)
            .map(|s| {
                (
                    s.location.clone(),
                    s.git_ref
                        .clone()
                        .filter(|r| !r.trim().is_empty())
                        .unwrap_or_else(|| String::from("main")),
                )
            })
        else {
            self.set_status(format!("Git source '{source_id}' not found."), true);
            return;
        };

        let result = fetch_git_source_blocking(source_id, &location, &git_ref, cache_root);
        self.apply_git_fetch_result(source_id, result);
    }

    pub fn apply_git_fetch_result(
        &mut self,
        source_id: &str,
        result: Result<(UpstreamIndex, String, PathBuf), String>,
    ) {
        self.in_flight_git_fetches.remove(source_id);
        if self.in_flight_git_fetches.is_empty() {
            self.busy_task = None;
        }
        match result {
            Ok((idx, sha, checkout_dir)) => {
                let count = idx.components.len();
                let short_sha = pa_core::truncate_prefix(&sha, 7);
                if let Some(src) = self.sources.iter_mut().find(|s| s.id == source_id) {
                    src.pinned_sha = Some(sha.clone());
                    src.enabled = true;
                }
                self.source_roots
                    .insert(source_id.to_string(), checkout_dir);
                self.source_indices.insert(source_id.to_string(), idx);
                self.reload_generation = self.reload_generation.wrapping_add(1);
                self.refresh_active_project_inventory();
                self.refresh_derived_caches();
                self.persist();
                self.set_status(
                    format!("Fetched '{source_id}' @ {short_sha} ({count} item(s))"),
                    false,
                );
            }
            Err(err) => {
                self.set_status(err, true);
            }
        }
    }

    pub fn effective_cache_root(&self) -> Option<PathBuf> {
        self.cache_root
            .clone()
            .or_else(|| xdg_sources_cache_dir().ok())
    }

    pub(super) fn handle_reload_source(&mut self) -> Task<Message> {
        if matches!(self.overlay, OverlayModal::WorkspaceMenu) {
            self.overlay = OverlayModal::None;
        }
        self.sync_local_source_path();
        self.persist();
        let sources = self.sources.clone();
        let cache_root = self.cache_root.clone();
        self.reload_generation = self.reload_generation.wrapping_add(1);
        let generation = self.reload_generation;
        self.busy_task = Some(String::from("Scanning sources..."));
        self.set_status("Scanning configured sources...", false);
        spawn_blocking_task(
            move || scan_sources_offline(&sources, cache_root.as_deref()),
            move |opt| match opt {
                Some(outcome) => Message::SourcesReloaded {
                    generation,
                    outcome,
                },
                None => Message::SourcesReloaded {
                    generation,
                    outcome: SourceReloadOutcome {
                        indices: BTreeMap::new(),
                        roots: BTreeMap::new(),
                        pinned_shas: BTreeMap::new(),
                        total_items: 0,
                        loaded_sources: 0,
                    },
                },
            },
        )
    }

    pub(super) fn handle_fetch_git_source(&mut self, source_id: String) -> Task<Message> {
        if self.in_flight_git_fetches.contains(&source_id) {
            self.set_status(
                format!("Already fetching Git source '{source_id}'..."),
                false,
            );
            return Task::none();
        }
        let cache_root = match &self.cache_root {
            Some(root) => Ok(root.clone()),
            None => xdg_sources_cache_dir(),
        };
        let cache_root = match cache_root {
            Ok(root) => root,
            Err(err) => {
                self.set_status(format!("Failed resolving cache dir: {err}"), true);
                return Task::none();
            }
        };
        let Some((location, git_ref)) = self
            .sources
            .iter()
            .find(|s| s.id == source_id && s.provider == ProviderKind::Git)
            .map(|s| {
                (
                    s.location.clone(),
                    s.git_ref
                        .clone()
                        .filter(|r| !r.trim().is_empty())
                        .unwrap_or_else(|| String::from("main")),
                )
            })
        else {
            self.set_status(format!("Git source '{source_id}' not found."), true);
            return Task::none();
        };
        self.next_git_fetch_gen = self.next_git_fetch_gen.wrapping_add(1);
        let generation = self.next_git_fetch_gen;
        self.in_flight_git_fetches.insert(source_id.clone());
        self.git_fetch_generations
            .insert(source_id.clone(), generation);
        self.busy_task = Some(format!("Fetching '{source_id}'..."));
        self.set_status(format!("Fetching Git source '{source_id}'..."), false);
        let task_source_id = source_id.clone();
        spawn_blocking_task(
            move || {
                let res =
                    fetch_git_source_blocking(&task_source_id, &location, &git_ref, &cache_root);
                (task_source_id, res)
            },
            move |opt| match opt {
                Some((id, result)) => Message::GitSourceFetched {
                    source_id: id,
                    generation,
                    result,
                },
                None => Message::GitSourceFetched {
                    source_id,
                    generation,
                    result: Err(String::from("Background Git fetch task interrupted.")),
                },
            },
        )
    }

    pub(super) fn handle_add_source(&mut self) {
        let id = self.new_source_id.trim().to_string();
        let location = self.new_source_location.trim().to_string();
        if validate_source_id(&id).is_err() {
            self.form_feedback = Some(
                "Use 1–64 lowercase letters, digits, hyphens or underscores for the source ID."
                    .into(),
            );
            return;
        }
        if self.sources.iter().any(|s| s.id == id) {
            self.form_feedback = Some(format!(
                "Source ID '{id}' already exists. Choose another ID."
            ));
            return;
        }
        if location.is_empty() {
            self.form_feedback = Some("Enter a local path or Git repository URL.".into());
            return;
        }
        let is_git = self.new_source_is_git;
        let provider = if is_git {
            ProviderKind::Git
        } else {
            ProviderKind::Local
        };
        let git_ref = if is_git {
            let r = self.new_source_git_ref.trim();
            Some(if r.is_empty() {
                String::from("main")
            } else {
                r.to_string()
            })
        } else {
            None
        };
        self.sources.push(SourceConfig {
            id: id.clone(),
            provider,
            location,
            git_ref,
            enabled: true,
            pinned_sha: None,
        });
        self.reload_generation = self.reload_generation.wrapping_add(1);
        self.new_source_id.clear();
        self.new_source_location.clear();
        self.new_source_git_ref.clear();
        self.reload_all_sources();
        self.persist();
        if is_git {
            self.set_status(
                format!("Added Git source '{id}' — click Fetch to download."),
                false,
            );
        }
    }
}

fn scan_sources_offline(
    sources: &[SourceConfig],
    cache_root: Option<&Path>,
) -> SourceReloadOutcome {
    let mut indices = BTreeMap::new();
    let mut roots = BTreeMap::new();
    let mut pinned_shas = BTreeMap::new();
    let mut total_items = 0usize;
    let mut loaded_sources = 0usize;

    for src in sources {
        if !src.enabled {
            continue;
        }
        match src.provider {
            ProviderKind::Local => {
                let raw_root = config::expand_tilde(src.location.trim());
                let abs_root = if raw_root.is_absolute() {
                    raw_root
                } else {
                    std::env::current_dir()
                        .map(|cwd| cwd.join(&raw_root))
                        .unwrap_or(raw_root)
                };
                let root = std::fs::canonicalize(&abs_root)
                    .unwrap_or_else(|_| pa_core::normalize_lexical(&abs_root));
                let sha = resolve_head_sha(&root).ok();
                let git_ref = src.git_ref.as_deref().unwrap_or("main");
                if let Ok(idx) = index_upstream_tree(&src.id, &src.location, git_ref, sha, &root) {
                    if let Some(commit) = &idx.commit_sha {
                        pinned_shas.insert(src.id.clone(), commit.clone());
                    }
                    total_items += idx.components.len();
                    loaded_sources += 1;
                    indices.insert(src.id.clone(), idx);
                    roots.insert(src.id.clone(), root);
                }
            }
            ProviderKind::Git => {
                let Some(cache_root) = cache_root else {
                    continue;
                };
                let git_ref = src.git_ref.as_deref().unwrap_or("main");
                let Ok(git_src) = GitSource::new(&src.id, &src.location, git_ref, cache_root)
                else {
                    continue;
                };
                let checkout = git_src.checkout_dir();
                // Strictly offline-safe: never clone or fetch during boot/reload.
                if !checkout.exists() {
                    continue;
                }
                let loaded = UpstreamIndex::load_json(&git_src.index_path())
                    .or_else(|_| git_src.build_and_save_index());
                if let Ok(idx) = loaded {
                    if let Some(commit) = &idx.commit_sha {
                        pinned_shas.insert(src.id.clone(), commit.clone());
                    }
                    total_items += idx.components.len();
                    loaded_sources += 1;
                    indices.insert(src.id.clone(), idx);
                    roots.insert(src.id.clone(), checkout);
                }
            }
            _ => {}
        }
    }

    SourceReloadOutcome {
        indices,
        roots,
        pinned_shas,
        total_items,
        loaded_sources,
    }
}

fn fetch_git_source_blocking(
    source_id: &str,
    location: &str,
    git_ref: &str,
    cache_root: &Path,
) -> Result<(UpstreamIndex, String, PathBuf), String> {
    let git_src = GitSource::new(source_id, location, git_ref, cache_root)
        .map_err(|err| format!("Invalid Git source '{source_id}': {err}"))?;
    let sha = git_src
        .fetch_shallow()
        .map_err(|err| format!("Failed fetching '{source_id}': {err}"))?;
    let mut idx = git_src
        .build_and_save_index()
        .map_err(|err| format!("Failed indexing '{source_id}': {err}"))?;
    if idx.commit_sha.is_none() {
        idx.commit_sha = Some(sha.clone());
    }
    Ok((idx, sha, git_src.checkout_dir()))
}

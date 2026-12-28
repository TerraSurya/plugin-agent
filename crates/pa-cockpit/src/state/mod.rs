//! Application state, messages, domain wiring (`pa-core` + `pa-adapters`), and safe OS integration.

mod catalog;
mod inspector;
pub(crate) mod install;
mod os;
mod preview;
mod project;
mod sources;
mod sync;
mod types;
mod update;
mod workspace;
pub use workspace::{DESKTOP, Panes, SPLIT, WorkspaceAction, budget_hint};

use std::collections::{BTreeMap, BTreeSet};
#[cfg(test)]
use std::path::Path;
use std::path::PathBuf;

use pa_adapters::{DEFAULT_ECC_REPO_URL, UpstreamIndex, xdg_sources_cache_dir};
use pa_core::{ComponentKind, InjectionMode, InjectionStrategy, PlatformTarget};

use crate::config::{
    self, CONFIG_SCHEMA_VERSION, CockpitConfig, SourceConfig, StandaloneSkillRecord,
};

#[allow(unused_imports)]
pub use catalog::{component_matches_platform, is_component_selected, make_selection_key};
pub use project::{
    ProjectEntry, entry_collisions, entry_has_conflict, folder_attribution_label,
    inventory_folder_options,
};
pub use types::*;

use sources::{default_sources, first_local_source_path};

#[derive(Debug)]
pub struct Cockpit {
    pub panes: Panes,
    pub draft_name: String,
    pub install: install::Form,
    pub config_path: Option<PathBuf>,
    pub cache_root: Option<PathBuf>,
    pub sources: Vec<SourceConfig>,

    pub view: MainView,
    pub nav_back: Vec<MainView>,
    pub nav_forward: Vec<MainView>,
    pub overlay: OverlayModal,
    pub form_feedback: Option<String>,
    pub sidebar_collapsed: bool,
    pub right_sidebar_open: bool,
    pub right_sidebar_expanded: bool,
    pub right_search_query: String,
    pub sidebar_filter_open: bool,
    pub sidebar_filter_query: String,
    pub expanded_sidebar_projects: BTreeSet<usize>,
    pub expanded_sidebar_more: BTreeSet<usize>,
    pub pinned_expanded: bool,
    pub projects_expanded: bool,
    pub sources_expanded: bool,
    pub hovered_project: Option<usize>,

    pub source_path: String,
    pub search_query: String,
    pub catalog_filter_open: bool,
    pub kind_filter: Option<ComponentKind>,
    pub source_filter: Option<String>,
    pub platform_filter: Option<PlatformTarget>,
    pub expanded_plugins: BTreeSet<String>,
    pub pending_dep_recommendations: Option<DependencyRecommendation>,
    pub namespace_colliding_slugs: bool,
    pub standalone_skills: Vec<StandaloneSkillRecord>,
    pub source_indices: BTreeMap<String, UpstreamIndex>,
    pub source_roots: BTreeMap<String, PathBuf>,
    pub preview_cache: PreviewCache,
    pub reload_generation: u64,
    pub in_flight_git_fetches: BTreeSet<String>,
    pub next_git_fetch_gen: u64,
    pub git_fetch_generations: BTreeMap<String, u64>,
    pub new_source_id: String,
    pub new_source_location: String,
    pub new_source_git_ref: String,
    pub new_source_is_git: bool,
    pub inspected_id: Option<InspectedTarget>,
    pub inspected_file: Option<InspectedFileState>,
    pub pending_inspector_nav: Option<PendingInspectorNav>,
    pub catalog_expanded: bool,

    // Unified Project Inventory Filters
    pub inventory_origin_filter: InventoryOriginFilter,
    pub inventory_folder_filter: Option<PathBuf>,
    pub inventory_platform_filter: InventoryPlatformFilter,
    pub inventory_kind_filter: Option<ComponentKind>,
    pub inventory_conflicts_only: bool,

    // Accordions on Plugins -> Installed
    pub acc_skills_open: bool,
    pub acc_agents_open: bool,
    pub acc_mcp_open: bool,
    pub acc_hooks_open: bool,

    // Projects
    pub projects: Vec<ProjectEntry>,
    pub active_project_idx: usize,
    pub expanded_breakdown: Option<BreakdownCategory>,

    // Create Project Modal Draft
    pub draft_folder_input: String,
    pub draft_folders: Vec<String>,

    // Member folder fallback inline input
    pub member_input: String,

    // Settings
    pub settings_search: String,
    pub theme_mode: config::AppTheme,
    pub default_mode: InjectionMode,
    pub default_strategy: InjectionStrategy,
    pub default_platform: PlatformTarget,
    pub prompt_tier1: bool,
    pub include_tier3: bool,
    pub conflict_ask: bool,
    pub budget_limit_input: String,
    pub project_budget_input: String,
    pub validate_skill_on_save: bool,
    pub allow_sidebar_file_edits: bool,

    // Toast / status line & viewport
    pub config_load_error: Option<String>,
    pub status_message: String,
    pub status_is_error: bool,
    pub status_dismissed: bool,
    pub busy_task: Option<String>,
    pub viewport_size: (f32, f32),
}

impl Cockpit {
    pub fn boot() -> Self {
        Self::boot_with_paths(config::default_config_path(), xdg_sources_cache_dir().ok())
    }

    /// Boots Cockpit using an explicit config path and an isolated sibling `sources-cache`
    /// directory so tests never read or write the real `$XDG_CACHE_HOME`.
    #[cfg(test)]
    pub fn boot_with_config_path(config_path: Option<PathBuf>) -> Self {
        let isolated_cache = config_path
            .as_deref()
            .and_then(Path::parent)
            .filter(|p| !p.as_os_str().is_empty())
            .map(|dir| dir.join("sources-cache"));
        Self::boot_with_paths(config_path, isolated_cache)
    }

    pub fn boot_with_paths(config_path: Option<PathBuf>, cache_root: Option<PathBuf>) -> Self {
        let (loaded, config_load_error) = match config_path.as_deref() {
            Some(path) => match config::load_config_checked(path) {
                Ok(cfg) => (cfg, None),
                Err(err) => (None, Some(err)),
            },
            None => (None, None),
        };

        let (
            sources,
            projects,
            active_project_idx,
            sidebar_collapsed,
            right_sidebar_open,
            right_sidebar_expanded,
            default_mode,
            default_strategy,
            default_platform,
            prompt_tier1,
            include_tier3,
            conflict_ask,
            default_budget_limit,
            validate_skill_on_save,
            allow_sidebar_file_edits,
            theme_mode,
            standalone_skills,
        ) = if let Some(cfg) = loaded {
            let sources = if cfg.sources.is_empty() {
                default_sources()
            } else {
                cfg.sources
            };
            let projects: Vec<ProjectEntry> = cfg
                .projects
                .into_iter()
                .map(ProjectEntry::from_persisted)
                .collect();
            let active_project_idx = if projects.is_empty() {
                0
            } else {
                cfg.active_project_idx.min(projects.len() - 1)
            };
            let default_budget_limit = if cfg.default_budget_limit == 0 {
                DEFAULT_CONTEXT_LIMIT
            } else {
                cfg.default_budget_limit
            };
            (
                sources,
                projects,
                active_project_idx,
                cfg.sidebar_collapsed,
                cfg.right_sidebar_open,
                cfg.right_sidebar_expanded,
                cfg.default_mode,
                cfg.default_strategy,
                cfg.default_platform,
                cfg.prompt_tier1,
                cfg.include_tier3,
                cfg.conflict_ask,
                default_budget_limit,
                cfg.validate_skill_on_save,
                cfg.allow_sidebar_file_edits,
                cfg.theme_mode,
                cfg.standalone_skills,
            )
        } else {
            (
                default_sources(),
                Vec::new(),
                0,
                false,
                true,
                false,
                InjectionMode::TeamCommitted,
                InjectionStrategy::ManagedCopy,
                PlatformTarget::Antigravity,
                true,
                false,
                true,
                DEFAULT_CONTEXT_LIMIT,
                true,
                true,
                config::AppTheme::Dark,
                Vec::new(),
            )
        };
        crate::theme::set_theme(theme_mode);

        let source_path = first_local_source_path(&sources);
        let initial_project_budget = projects
            .get(active_project_idx)
            .map(|p| p.budget_limit)
            .unwrap_or(default_budget_limit);
        let mut expanded_sidebar_projects = BTreeSet::new();
        if !projects.is_empty() {
            expanded_sidebar_projects.insert(active_project_idx);
        }

        let mut app = Self {
            config_path,
            cache_root,
            sources,
            view: MainView::PluginsCatalog,
            panes: Panes::default(),
            draft_name: String::new(),
            install: install::Form::new(default_platform),
            nav_back: Vec::new(),
            nav_forward: Vec::new(),
            overlay: OverlayModal::None,
            form_feedback: None,
            sidebar_collapsed,
            right_sidebar_open,
            right_sidebar_expanded,
            right_search_query: String::new(),
            sidebar_filter_open: false,
            sidebar_filter_query: String::new(),
            expanded_sidebar_projects,
            expanded_sidebar_more: BTreeSet::new(),
            pinned_expanded: true,
            projects_expanded: true,
            sources_expanded: true,
            hovered_project: None,
            source_path,
            search_query: String::new(),
            catalog_filter_open: false,
            kind_filter: None,
            source_filter: None,
            platform_filter: None,
            expanded_plugins: BTreeSet::new(),
            pending_dep_recommendations: None,
            namespace_colliding_slugs: false,
            standalone_skills,
            source_indices: BTreeMap::new(),
            source_roots: BTreeMap::new(),
            preview_cache: PreviewCache::default(),
            reload_generation: 0,
            in_flight_git_fetches: BTreeSet::new(),
            next_git_fetch_gen: 0,
            git_fetch_generations: BTreeMap::new(),
            new_source_id: String::new(),
            new_source_location: String::new(),
            new_source_git_ref: String::new(),
            new_source_is_git: true,
            inspected_id: None,
            inspected_file: None,
            pending_inspector_nav: None,
            catalog_expanded: false,
            inventory_origin_filter: InventoryOriginFilter::All,
            inventory_folder_filter: None,
            inventory_platform_filter: InventoryPlatformFilter::All,
            inventory_kind_filter: None,
            inventory_conflicts_only: false,
            acc_skills_open: true,
            acc_agents_open: false,
            acc_mcp_open: false,
            acc_hooks_open: false,
            projects,
            active_project_idx,
            expanded_breakdown: Some(BreakdownCategory::Rules),
            draft_folder_input: String::new(),
            draft_folders: Vec::new(),
            member_input: String::new(),
            settings_search: String::new(),
            theme_mode,
            default_mode,
            default_strategy,
            default_platform,
            prompt_tier1,
            include_tier3,
            conflict_ask,
            budget_limit_input: default_budget_limit.to_string(),
            project_budget_input: initial_project_budget.to_string(),
            validate_skill_on_save,
            allow_sidebar_file_edits,
            config_load_error: config_load_error.clone(),
            status_message: format!("Ready · ECC upstream: {DEFAULT_ECC_REPO_URL}"),
            status_is_error: false,
            status_dismissed: false,
            busy_task: None,
            viewport_size: (1280.0, 800.0),
        };
        app.reload_source_index();
        if !app.projects.is_empty() {
            app.refresh_active_project_inventory();
        }
        app.refresh_derived_caches();
        if let Some(err) = config_load_error {
            app.set_status(
                format!(
                    "Failed to load cockpit.toml (auto-save paused to prevent overwrite): {err}"
                ),
                true,
            );
        }
        app
    }

    pub fn to_config(&self) -> CockpitConfig {
        let active_project_idx = if self.projects.is_empty() {
            0
        } else {
            self.active_project_idx.min(self.projects.len() - 1)
        };
        let default_budget_limit = self
            .budget_limit_input
            .trim()
            .parse::<usize>()
            .map(|n| n.max(500))
            .unwrap_or(DEFAULT_CONTEXT_LIMIT);
        CockpitConfig {
            schema_version: CONFIG_SCHEMA_VERSION,
            sources: self.sources.clone(),
            projects: self
                .projects
                .iter()
                .map(ProjectEntry::to_persisted)
                .collect(),
            active_project_idx,
            sidebar_collapsed: self.sidebar_collapsed,
            right_sidebar_open: self.right_sidebar_open,
            right_sidebar_expanded: self.right_sidebar_expanded,
            default_mode: self.default_mode,
            default_strategy: self.default_strategy,
            default_platform: self.default_platform,
            prompt_tier1: self.prompt_tier1,
            include_tier3: self.include_tier3,
            conflict_ask: self.conflict_ask,
            default_budget_limit,
            validate_skill_on_save: self.validate_skill_on_save,
            allow_sidebar_file_edits: self.allow_sidebar_file_edits,
            theme_mode: self.theme_mode,
            standalone_skills: self.standalone_skills.clone(),
        }
    }

    pub fn persist(&mut self) {
        if self.config_load_error.is_some() {
            return;
        }
        let Some(path) = self.config_path.clone() else {
            return;
        };
        if let Err(err) = config::save_config(&path, &self.to_config()) {
            self.set_status(format!("Failed to save config: {err}"), true);
        }
    }

    pub fn set_status(&mut self, msg: impl Into<String>, is_error: bool) {
        self.status_message = msg.into();
        self.status_is_error = is_error;
        self.status_dismissed = false;
    }
}

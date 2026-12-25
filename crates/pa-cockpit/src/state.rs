//! Application state, messages, domain wiring (`pa-core` + `pa-adapters`), and safe OS folder picker.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use iced::Task;
use iced::widget::{Id, operation};
use pa_adapters::{
    DEFAULT_ECC_REPO_URL, DiscoveredComponent, GitSource, UpstreamIndex, adapter_for,
    collect_component_config_patch, collect_component_emitted_files, index_upstream_tree,
    resolve_head_sha, scan_project_inventory, validate_source_id, xdg_sources_cache_dir,
};
use pa_core::{
    BudgetSummary, BudgetWarning, ComponentKind, ComponentOrigin, ComponentOwnership,
    ComponentSelection, DesiredInjection, FolderRole, GraphPreview, InjectionMode, InjectionReport,
    MemberFolderKind, MultiTargetInjectionReport, NativeCollisionWarning, NativeComponentEntry,
    PlatformTarget, ProjectInventory, ProjectLockfile, ProviderKind, RiskTier, SyncActionKind,
    UpstreamSpec, apply_multi_target_injection_with_patches, build_project_manifest,
    canonical_value_hash, classify_member_folders, detect_overlapping_scopes,
    estimate_skill_dir_tokens, estimate_text_tokens, load_lockfile, parse_skill_markdown,
    sha256_hex, summarize_budget,
};

use crate::config::{
    self, CONFIG_SCHEMA_VERSION, CockpitConfig, PersistedProject, SourceConfig,
    StandaloneSkillRecord,
};

pub const DEFAULT_CONTEXT_LIMIT: usize = 20_000;
pub const CATALOG_SEARCH_ID: &str = "pa-catalog-search";
pub const SETTINGS_SEARCH_ID: &str = "pa-settings-search";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MainView {
    #[default]
    PluginsCatalog,
    PluginsInstalled,
    ProjectOverview,
    ProjectInjected,
    DiffAndSync,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsSection {
    #[default]
    General,
    Defaults,
    Permissions,
    TokenLimits,
    GitCache,
    Project(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CreateProjectTab {
    #[default]
    LocalMachine,
    Remote,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BreakdownCategory {
    Rules,
    Skills,
    McpTools,
    Hooks,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OverlayModal {
    None,
    Settings(SettingsSection),
    CreateProject,
    ProjectContextMenu(usize),
    DeleteProjectConfirm(usize),
    Tier1Approval(String),
    Tier2Bootstrap(String),
}

/// Target shown in the right contextual inspector drawer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InspectedTarget {
    Catalog(String),
    Inventory {
        folder_root: PathBuf,
        relative_path: String,
    },
}

/// Origin filter for the unified `ProjectInjected` components view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InventoryOriginFilter {
    #[default]
    All,
    Managed,
    Native,
}

/// Platform filter for the unified `ProjectInjected` components view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InventoryPlatformFilter {
    #[default]
    All,
    Platform(PlatformTarget),
    Shared,
}

/// Returns a concise folder attribution label for a scanned project entry.
pub fn folder_attribution_label(role: &FolderRole) -> String {
    match role {
        FolderRole::Primary => String::from("Primary"),
        FolderRole::MonorepoSubfolder { rel_glob } => {
            let trimmed = rel_glob.trim_end_matches("/**");
            format!("Member: {trimmed}")
        }
        FolderRole::ExternalTarget { root } => {
            let name = root
                .file_name()
                .and_then(|n| n.to_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("external");
            format!("Member: {name}")
        }
    }
}

/// Returns collision warnings affecting a specific disk inventory entry.
pub fn entry_collisions<'a>(
    project: &'a ProjectEntry,
    entry: &NativeComponentEntry,
) -> Vec<&'a NativeCollisionWarning> {
    project
        .cached_inventory
        .collisions
        .iter()
        .filter(|w| {
            let same_root = w.target_root == entry.folder_root;
            let exact_rel = w.relative_path == entry.relative_path;
            let other_rel = w.other_path.as_deref() == Some(entry.relative_path.as_str());
            (same_root && (exact_rel || other_rel))
                || (matches!(entry.folder_role, FolderRole::Primary)
                    && other_rel
                    && w.kind == pa_core::NativeCollisionKind::MonorepoFolderOverlap)
        })
        .collect()
}

/// Checks whether a disk inventory entry has either a collision warning or a local-edit conflict.
pub fn entry_has_conflict(project: &ProjectEntry, entry: &NativeComponentEntry) -> bool {
    project.cached_disk_conflicts.contains(&entry.relative_path)
        || !entry_collisions(project, entry).is_empty()
}

/// Lists unique `(folder_root, label)` options available for filtering the active project inventory.
pub fn inventory_folder_options(project: &ProjectEntry) -> Vec<(PathBuf, String)> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    let primary_path = config::expand_tilde(project.primary_folder.trim());
    seen.insert(primary_path.clone());
    out.push((primary_path, String::from("Primary")));

    for entry in &project.cached_inventory.components {
        if seen.insert(entry.folder_root.clone()) {
            out.push((
                entry.folder_root.clone(),
                folder_attribution_label(&entry.folder_role),
            ));
        }
    }
    out
}

/// Builds a canonical composite selection key (`"<source_id>::<comp_id>"`).
pub fn make_selection_key(source_id: &str, comp_id: &str) -> String {
    format!("{source_id}::{comp_id}")
}

/// Checks whether a component from `source_id` is selected (supports composite keys and legacy bare IDs).
pub fn is_component_selected(project: &ProjectEntry, source_id: &str, comp_id: &str) -> bool {
    let composite = make_selection_key(source_id, comp_id);
    project.selected_ids.contains(&composite) || project.selected_ids.contains(comp_id)
}

/// Sync status of a catalog/workspace component relative to the active project on disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComponentSyncState {
    NotSelected,
    /// Selected in Cockpit, pending `Apply Sync` (not yet written/matching disk).
    Staged,
    /// Written to disk and matching the project's lockfile or local overlay hash.
    Synced,
    /// Local file on disk diverged from the recorded lockfile/overlay hash.
    Conflict,
}

#[derive(Debug, Clone)]
pub struct ProjectEntry {
    pub name: String,
    pub pinned: bool,
    pub primary_folder: String,
    pub member_folders: Vec<String>,
    pub scope_glob: String,
    pub injection_mode: InjectionMode,
    pub target_platform: PlatformTarget,
    pub selected_ids: BTreeSet<String>,
    pub budget_limit: usize,
    pub overlay_hashes: BTreeMap<String, BTreeMap<String, String>>,
    pub cached_lockfile: Option<ProjectLockfile>,
    pub cached_disk_conflicts: BTreeSet<String>,
    pub cached_inventory: ProjectInventory,
    pub last_report: Option<InjectionReport>,
    pub last_multi_report: Option<MultiTargetInjectionReport>,
}

impl ProjectEntry {
    pub fn new(name: impl Into<String>, primary_folder: impl Into<String>, pinned: bool) -> Self {
        let mut entry = Self {
            name: name.into(),
            pinned,
            primary_folder: primary_folder.into(),
            member_folders: Vec::new(),
            scope_glob: String::new(),
            injection_mode: InjectionMode::TeamCommitted,
            target_platform: PlatformTarget::Antigravity,
            selected_ids: BTreeSet::new(),
            budget_limit: DEFAULT_CONTEXT_LIMIT,
            overlay_hashes: BTreeMap::new(),
            cached_lockfile: None,
            cached_disk_conflicts: BTreeSet::new(),
            cached_inventory: ProjectInventory::default(),
            last_report: None,
            last_multi_report: None,
        };
        entry.refresh_disk_sync_cache();
        entry
    }

    fn from_persisted(p: PersistedProject) -> Self {
        let mut entry = Self {
            name: p.name,
            pinned: p.pinned,
            primary_folder: p.primary_folder,
            member_folders: p.member_folders,
            scope_glob: p.scope_glob,
            injection_mode: p.injection_mode,
            target_platform: p.target_platform,
            selected_ids: p.selected_ids,
            budget_limit: if p.budget_limit == 0 {
                DEFAULT_CONTEXT_LIMIT
            } else {
                p.budget_limit
            },
            overlay_hashes: p.overlay_hashes,
            cached_lockfile: None,
            cached_disk_conflicts: BTreeSet::new(),
            cached_inventory: ProjectInventory::default(),
            last_report: None,
            last_multi_report: None,
        };
        entry.refresh_disk_sync_cache();
        entry
    }

    /// Reloads `.plugin-agent/lock.json` and detects any locally modified emitted files on disk.
    pub fn refresh_disk_sync_cache(&mut self) {
        let primary_path = config::expand_tilde(self.primary_folder.trim());
        self.cached_lockfile = load_lockfile(&primary_path).ok();
        self.cached_disk_conflicts.clear();

        match self.injection_mode {
            InjectionMode::TeamCommitted => {
                if let Some(lockfile) = &self.cached_lockfile {
                    for entry in lockfile.entries.values() {
                        for (rel_path, expected_hash) in &entry.emitted_files {
                            let full = primary_path.join(rel_path);
                            if let Ok(bytes) = fs::read(&full)
                                && sha256_hex(&bytes) != *expected_hash
                            {
                                self.cached_disk_conflicts.insert(rel_path.clone());
                            }
                        }
                    }
                }
            }
            InjectionMode::LocalOverlay => {
                let target_key = primary_path.to_string_lossy().into_owned();
                if let Some(hashes) = self.overlay_hashes.get(&target_key) {
                    for (rel_path, expected_hash) in hashes {
                        let full = primary_path.join(rel_path);
                        if let Ok(bytes) = fs::read(&full)
                            && sha256_hex(&bytes) != *expected_hash
                        {
                            self.cached_disk_conflicts.insert(rel_path.clone());
                        }
                    }
                }
            }
        }
    }

    fn to_persisted(&self) -> PersistedProject {
        PersistedProject {
            name: self.name.clone(),
            pinned: self.pinned,
            primary_folder: self.primary_folder.clone(),
            member_folders: self.member_folders.clone(),
            scope_glob: self.scope_glob.clone(),
            injection_mode: self.injection_mode,
            target_platform: self.target_platform,
            selected_ids: self.selected_ids.clone(),
            budget_limit: self.budget_limit,
            overlay_hashes: self.overlay_hashes.clone(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct CategoryBreakdown {
    pub rules_tokens: usize,
    pub skills_tokens: usize,
    pub mcp_tokens: usize,
    pub hooks_tokens: usize,
    pub rules_items: Vec<(String, usize)>,
    pub skills_items: Vec<(String, usize)>,
    pub mcp_items: Vec<(String, usize)>,
    pub hooks_items: Vec<(String, usize)>,
}

impl CategoryBreakdown {
    pub fn other_total(&self) -> usize {
        self.skills_tokens + self.mcp_tokens + self.hooks_tokens
    }
}

#[derive(Debug, Clone)]
pub enum Message {
    // Navigation & Sidebar
    Noop,
    WindowResized(f32, f32),
    DismissStatus,
    OpenPluginsCatalog,
    OpenPluginsInstalled,
    OpenDiffView,
    NavigateBack,
    NavigateForward,
    SelectProject(usize),
    /// Switches the active target project without leaving the current view (e.g., Catalog).
    SetActiveProject(usize),
    QuickAddToProject(usize),
    OpenProjectSub(usize, MainView),
    ToggleSidebar,
    TogglePinnedSection,
    ToggleProjectsSection,
    ToggleSourcesSection,
    HoverProject(Option<usize>),
    OpenProjectContextMenu(usize),
    TogglePinProject(usize),
    CopyProjectName(usize),
    OpenFileManager(usize),
    PromptDeleteProject(usize),
    ConfirmDeleteProject(usize),

    // Overlays, Modals & Shortcuts
    CloseOverlay,
    DismissTop,
    ToggleSettings,
    FocusSearch,
    OpenSettings(SettingsSection),
    OpenCreateProject,
    SelectCreateTab(CreateProjectTab),
    DraftFolderInputChanged(String),
    PickDraftFolderNative,
    DraftFolderPicked(Option<String>),
    AddDraftFolderFromInput,
    RemoveDraftFolder(usize),
    ConfirmCreateProject,

    // Catalog & Inspector
    SearchChanged(String),
    ToggleCatalogFilter,
    SetKindFilter(Option<ComponentKind>),
    SetSourceFilter(Option<String>),
    SetCatalogPlatformFilter(Option<PlatformTarget>),
    ToggleExpandPlugin(String),
    SaveStandaloneSkill {
        key: String,
        detach: bool,
    },
    DetachStandaloneSkill(String),
    RemoveStandaloneSkill(String),
    SourcePathChanged(String),
    ReloadSource,
    SourcesReloaded(SourceReloadOutcome),
    FetchGitSource(String),
    GitSourceFetched {
        source_id: String,
        result: Result<(UpstreamIndex, String, PathBuf), String>,
    },
    ToggleSourceEnabled(String),
    RemoveSource(String),
    NewSourceIdChanged(String),
    NewSourceLocationChanged(String),
    NewSourceGitRefChanged(String),
    ToggleNewSourceIsGit,
    AddSource,
    InspectComponent(String),
    InspectInventory {
        folder_root: PathBuf,
        relative_path: String,
    },
    OpenContainingFolder(PathBuf),
    CloseInspector,
    CopyComponentId(String),
    RequestToggleComponent(String),
    ApproveTier1(String),
    ApproveTier2(String),
    ToggleAccordionSkills,
    ToggleAccordionAgents,
    ToggleAccordionMcp,
    ToggleAccordionHooks,
    ToggleExpandCatalog,

    // Unified Project Inventory Filters
    SetInventoryOriginFilter(InventoryOriginFilter),
    SetInventoryFolderFilter(Option<PathBuf>),
    SetInventoryPlatformFilter(InventoryPlatformFilter),
    SetInventoryKindFilter(Option<ComponentKind>),
    ToggleInventoryConflictsOnly,
    ResetInventoryFilters,

    // Project Workspace
    ProjectNameChanged(String),
    PickAddMemberFolderNative,
    MemberFolderPicked(Option<String>),
    MemberInputChanged(String),
    AddMemberFolder,
    RemoveMemberFolder(usize),
    ScopeGlobChanged(String),
    SelectPlatform(PlatformTarget),
    SelectMode(InjectionMode),
    ToggleBreakdown(BreakdownCategory),
    ComputeDryRun,
    ApplySync,

    // Global Settings
    SettingsSearchChanged(String),
    SetDefaultMode(InjectionMode),
    ToggleTier1Prompt,
    ToggleIncludeTier3,
    SetConflictPolicyAsk(bool),
    BudgetLimitChanged(String),
}

#[derive(Debug, Clone)]
pub struct SourceReloadOutcome {
    pub indices: BTreeMap<String, UpstreamIndex>,
    pub roots: BTreeMap<String, PathBuf>,
    pub pinned_shas: BTreeMap<String, String>,
    pub total_items: usize,
    pub loaded_sources: usize,
}

#[derive(Debug)]
pub struct Cockpit {
    pub config_path: Option<PathBuf>,
    pub cache_root: Option<PathBuf>,
    pub sources: Vec<SourceConfig>,

    pub view: MainView,
    pub nav_back: Vec<MainView>,
    pub nav_forward: Vec<MainView>,
    pub overlay: OverlayModal,
    pub sidebar_collapsed: bool,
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
    pub standalone_skills: Vec<StandaloneSkillRecord>,
    pub source_indices: BTreeMap<String, UpstreamIndex>,
    pub source_roots: BTreeMap<String, PathBuf>,
    pub new_source_id: String,
    pub new_source_location: String,
    pub new_source_git_ref: String,
    pub new_source_is_git: bool,
    pub inspected_id: Option<InspectedTarget>,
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
    pub create_tab: CreateProjectTab,
    pub draft_folder_input: String,
    pub draft_folders: Vec<String>,

    // Member folder fallback inline input
    pub member_input: String,

    // Settings
    pub settings_search: String,
    pub default_mode: InjectionMode,
    pub prompt_tier1: bool,
    pub include_tier3: bool,
    pub conflict_ask: bool,
    pub budget_limit_input: String,

    // Toast / status line & viewport
    pub status_message: String,
    pub status_is_error: bool,
    pub status_dismissed: bool,
    pub busy_task: Option<String>,
    pub viewport_size: (f32, f32),
}

fn default_sources() -> Vec<SourceConfig> {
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

fn first_local_source_path(sources: &[SourceConfig]) -> String {
    sources
        .iter()
        .find(|s| s.enabled && s.provider == ProviderKind::Local)
        .map(|s| s.location.clone())
        .unwrap_or_else(|| String::from("plugins"))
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
        let loaded = config_path.as_deref().and_then(config::load_config);

        let (
            sources,
            projects,
            active_project_idx,
            sidebar_collapsed,
            default_mode,
            prompt_tier1,
            include_tier3,
            conflict_ask,
            default_budget_limit,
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
                cfg.default_mode,
                cfg.prompt_tier1,
                cfg.include_tier3,
                cfg.conflict_ask,
                default_budget_limit,
                cfg.standalone_skills,
            )
        } else {
            (
                default_sources(),
                Vec::new(),
                0,
                false,
                InjectionMode::TeamCommitted,
                true,
                false,
                true,
                DEFAULT_CONTEXT_LIMIT,
                Vec::new(),
            )
        };

        let source_path = first_local_source_path(&sources);

        let mut app = Self {
            config_path,
            cache_root,
            sources,
            view: MainView::PluginsCatalog,
            nav_back: Vec::new(),
            nav_forward: Vec::new(),
            overlay: OverlayModal::None,
            sidebar_collapsed,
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
            standalone_skills,
            source_indices: BTreeMap::new(),
            source_roots: BTreeMap::new(),
            new_source_id: String::new(),
            new_source_location: String::new(),
            new_source_git_ref: String::new(),
            new_source_is_git: true,
            inspected_id: None,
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
            create_tab: CreateProjectTab::LocalMachine,
            draft_folder_input: String::new(),
            draft_folders: Vec::new(),
            member_input: String::new(),
            settings_search: String::new(),
            default_mode,
            prompt_tier1,
            include_tier3,
            conflict_ask,
            budget_limit_input: default_budget_limit.to_string(),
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
            default_mode: self.default_mode,
            prompt_tier1: self.prompt_tier1,
            include_tier3: self.include_tier3,
            conflict_ask: self.conflict_ask,
            default_budget_limit,
            standalone_skills: self.standalone_skills.clone(),
        }
    }

    pub fn persist(&mut self) {
        let Some(path) = self.config_path.clone() else {
            return;
        };
        if let Err(err) = config::save_config(&path, &self.to_config()) {
            self.status_message = format!("Failed to save config: {err}");
        }
    }

    fn sync_local_source_path(&mut self) {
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

    pub fn active_project(&self) -> Option<&ProjectEntry> {
        self.projects.get(self.active_project_idx)
    }

    pub fn active_project_mut(&mut self) -> Option<&mut ProjectEntry> {
        self.projects.get_mut(self.active_project_idx)
    }

    /// Computes whether a component is `NotSelected`, `Staged`, `Synced`, or `Conflict`
    /// relative to the given project's lockfile / overlay hashes and latest sync report.
    pub fn component_sync_state(
        &self,
        project: &ProjectEntry,
        source_id: &str,
        comp_id: &str,
        kind: Option<ComponentKind>,
    ) -> ComponentSyncState {
        if !is_component_selected(project, source_id, comp_id) {
            return ComponentSyncState::NotSelected;
        }

        let primary_path = config::expand_tilde(project.primary_folder.trim());
        let adapter = adapter_for(project.target_platform);
        let expected_config_rel = kind
            .and_then(|k| adapter.config_target_for(&primary_path, k))
            .map(|(p, _)| p.to_string_lossy().replace('\\', "/"));
        let expected_rel = kind
            .and_then(|k| adapter.target_path_for(Path::new(""), k, comp_id))
            .map(|p| p.to_string_lossy().replace('\\', "/"));

        if let Some(multi) = &project.last_multi_report
            && let Some(rel) = expected_rel.as_deref().or(expected_config_rel.as_deref())
        {
            let is_config_patch = expected_rel.is_none() && expected_config_rel.is_some();
            let key_prefix = format!("{rel}#");
            let mut saw_conflict = false;
            let mut saw_staged = false;
            let mut saw_synced = false;
            for target in &multi.targets {
                if target
                    .report
                    .skipped_conflicts
                    .iter()
                    .any(|p| p == rel || (is_config_patch && p.starts_with(key_prefix.as_str())))
                {
                    saw_conflict = true;
                }
                for change in &target.report.plan.changes {
                    let matches_change = change.relative_path == rel
                        || (is_config_patch
                            && change.relative_path.starts_with(key_prefix.as_str()));
                    if !matches_change {
                        continue;
                    }
                    match change.action {
                        SyncActionKind::ConflictLocalModified => saw_conflict = true,
                        SyncActionKind::Create | SyncActionKind::Update => {
                            if !target.report.dry_run
                                && target.report.written_files.iter().any(|w| w == rel)
                            {
                                saw_synced = true;
                            } else {
                                saw_staged = true;
                            }
                        }
                        SyncActionKind::Unchanged => saw_synced = true,
                        SyncActionKind::Remove => {}
                    }
                }
            }
            if saw_conflict {
                return ComponentSyncState::Conflict;
            }
            if saw_staged {
                return ComponentSyncState::Staged;
            }
            if saw_synced {
                return ComponentSyncState::Synced;
            }
        }

        if let Some(rel) = expected_rel.as_deref()
            && project.cached_disk_conflicts.contains(rel)
        {
            return ComponentSyncState::Conflict;
        }
        if let Some(rel) = expected_config_rel.as_deref() {
            let key_prefix = format!("{rel}#");
            if project
                .cached_disk_conflicts
                .iter()
                .any(|c| c == rel || c.starts_with(key_prefix.as_str()))
            {
                return ComponentSyncState::Conflict;
            }
        }

        match project.injection_mode {
            InjectionMode::TeamCommitted => {
                if let Some(lockfile) = &project.cached_lockfile {
                    for entry in lockfile.entries.values() {
                        if entry.component_id != comp_id || entry.source_id != source_id {
                            continue;
                        }
                        if let Some(rel) = expected_config_rel.as_deref() {
                            if let Some(keys) = entry.owned_config_keys.get(rel)
                                && !keys.is_empty()
                            {
                                if keys.iter().any(|k| {
                                    project
                                        .cached_disk_conflicts
                                        .contains(&format!("{rel}#{}", k.key_path))
                                }) {
                                    return ComponentSyncState::Conflict;
                                }
                                return if primary_path.join(rel).exists() {
                                    ComponentSyncState::Synced
                                } else {
                                    ComponentSyncState::Staged
                                };
                            }
                            continue;
                        }
                        if let Some(rel) = expected_rel.as_deref()
                            && !entry.emitted_files.contains_key(rel)
                        {
                            continue;
                        }
                        if entry
                            .emitted_files
                            .keys()
                            .any(|k| project.cached_disk_conflicts.contains(k))
                        {
                            return ComponentSyncState::Conflict;
                        }
                        let all_present = !entry.emitted_files.is_empty()
                            && entry
                                .emitted_files
                                .keys()
                                .all(|k| primary_path.join(k).exists());
                        return if all_present {
                            ComponentSyncState::Synced
                        } else {
                            ComponentSyncState::Staged
                        };
                    }
                }
                ComponentSyncState::Staged
            }
            InjectionMode::LocalOverlay => {
                let target_key = primary_path.to_string_lossy().into_owned();
                if let Some(rel) = expected_rel.as_deref()
                    && project
                        .overlay_hashes
                        .get(&target_key)
                        .is_some_and(|m| m.contains_key(rel))
                    && primary_path.join(rel).exists()
                {
                    return ComponentSyncState::Synced;
                }
                if let Some(rel) = expected_config_rel.as_deref() {
                    let key_prefix = format!("{rel}#");
                    if project.overlay_hashes.get(&target_key).is_some_and(|m| {
                        m.keys()
                            .any(|k| k == rel || k.starts_with(key_prefix.as_str()))
                    }) && primary_path.join(rel).exists()
                    {
                        return ComponentSyncState::Synced;
                    }
                }
                ComponentSyncState::Staged
            }
        }
    }

    /// Counts how many selected components in `project` are still `Staged` or `Conflict`.
    pub fn project_staged_and_conflict_counts(&self, project: &ProjectEntry) -> (usize, usize) {
        let mut staged = 0usize;
        let mut conflicts = 0usize;
        for id in &project.selected_ids {
            let resolved = self.resolve_component(id);
            let (source_id, comp_id, kind) = if let Some((_, _, _, c)) = resolved {
                (c.source_id.as_str(), c.id.as_str(), Some(c.kind))
            } else if let Some((src, cid)) = id.split_once("::") {
                (src, cid, None)
            } else {
                ("", id.as_str(), None)
            };
            match self.component_sync_state(project, source_id, comp_id, kind) {
                ComponentSyncState::Staged => staged += 1,
                ComponentSyncState::Conflict => conflicts += 1,
                ComponentSyncState::Synced | ComponentSyncState::NotSelected => {}
            }
        }
        (staged, conflicts)
    }

    pub fn resolve_inspected_inventory(&self) -> Option<&NativeComponentEntry> {
        let Some(InspectedTarget::Inventory {
            folder_root,
            relative_path,
        }) = &self.inspected_id
        else {
            return None;
        };
        let project = self.active_project()?;
        project
            .cached_inventory
            .components
            .iter()
            .find(|c| &c.folder_root == folder_root && &c.relative_path == relative_path)
    }

    pub fn compute_desired_collision_targets(
        &self,
        project: &ProjectEntry,
    ) -> Vec<(PathBuf, String, String)> {
        if project.selected_ids.is_empty() || self.source_indices.is_empty() {
            return Vec::new();
        }
        let primary_path = config::expand_tilde(project.primary_folder.trim());
        let member_paths: Vec<PathBuf> = project
            .member_folders
            .iter()
            .map(|m| config::expand_tilde(m.trim()))
            .collect();
        let mut target_roots = vec![primary_path.clone()];
        for (_, kind) in classify_member_folders(&primary_path, &member_paths) {
            if let MemberFolderKind::ExternalTarget { root, .. } = kind
                && !target_roots.contains(&root)
            {
                target_roots.push(root);
            }
        }

        let adapter = adapter_for(project.target_platform);
        let (_, target_keys) = self.resolve_selected_with_deps(project);
        let mut desired = Vec::new();
        for key in &target_keys {
            let Some((_, _, _, comp)) = self.resolve_component(key) else {
                continue;
            };
            let Some(rel) = adapter
                .target_path_for(Path::new(""), comp.kind, &comp.id)
                .or_else(|| {
                    adapter
                        .config_target_for(&primary_path, comp.kind)
                        .map(|(p, _)| p)
                })
            else {
                continue;
            };
            let rel_posix = rel.to_string_lossy().replace('\\', "/");
            for root in &target_roots {
                desired.push((root.clone(), comp.id.clone(), rel_posix.clone()));
            }
        }
        desired
    }

    /// Runs a strictly read-only native scan for project `idx` and caches the inventory
    /// and collision warnings on the `ProjectEntry`.
    pub fn refresh_project_inventory(&mut self, idx: usize) {
        let Some(project_snapshot) = self.projects.get(idx).cloned() else {
            return;
        };
        let primary_path = config::expand_tilde(project_snapshot.primary_folder.trim());
        let member_paths: Vec<PathBuf> = project_snapshot
            .member_folders
            .iter()
            .map(|m| config::expand_tilde(m.trim()))
            .collect();
        let desired_targets = self.compute_desired_collision_targets(&project_snapshot);
        let inventory = scan_project_inventory(
            &primary_path,
            &member_paths,
            &project_snapshot.overlay_hashes,
            &desired_targets,
        )
        .unwrap_or_default();
        if let Some(p) = self.projects.get_mut(idx) {
            p.cached_inventory = inventory;
        }
    }

    pub fn refresh_active_project_inventory(&mut self) {
        if !self.projects.is_empty() {
            self.refresh_project_inventory(self.active_project_idx);
        }
    }

    pub fn filtered_project_inventory<'a>(
        &self,
        project: &'a ProjectEntry,
    ) -> Vec<&'a NativeComponentEntry> {
        project
            .cached_inventory
            .components
            .iter()
            .filter(|entry| {
                let origin_ok = match self.inventory_origin_filter {
                    InventoryOriginFilter::All => true,
                    InventoryOriginFilter::Managed => matches!(
                        entry.ownership,
                        ComponentOwnership::ManagedTeam | ComponentOwnership::ManagedLocalOverlay
                    ),
                    InventoryOriginFilter::Native => {
                        entry.ownership == ComponentOwnership::NativeUnmanaged
                    }
                };
                let folder_ok = self
                    .inventory_folder_filter
                    .as_ref()
                    .is_none_or(|f| &entry.folder_root == f);
                let platform_ok = match self.inventory_platform_filter {
                    InventoryPlatformFilter::All => true,
                    InventoryPlatformFilter::Platform(p) => entry.platform == Some(p),
                    InventoryPlatformFilter::Shared => entry.platform.is_none(),
                };
                let kind_ok = self.inventory_kind_filter.is_none_or(|k| entry.kind == k);
                let conflict_ok =
                    !self.inventory_conflicts_only || entry_has_conflict(project, entry);
                origin_ok && folder_ok && platform_ok && kind_ok && conflict_ok
            })
            .collect()
    }

    pub fn reset_inventory_filters(&mut self) {
        self.inventory_origin_filter = InventoryOriginFilter::All;
        self.inventory_folder_filter = None;
        self.inventory_platform_filter = InventoryPlatformFilter::All;
        self.inventory_kind_filter = None;
        self.inventory_conflicts_only = false;
    }

    pub fn resolve_component(
        &self,
        key: &str,
    ) -> Option<(&SourceConfig, &Path, &UpstreamIndex, &DiscoveredComponent)> {
        if let Some((source_id, comp_id)) = key.split_once("::") {
            let src = self.sources.iter().find(|s| s.id == source_id)?;
            let root = self.source_roots.get(source_id)?.as_path();
            let idx = self.source_indices.get(source_id)?;
            let comp = idx.components.iter().find(|c| c.id == comp_id)?;
            return Some((src, root, idx, comp));
        }
        for (source_id, idx) in &self.source_indices {
            if let Some(comp) = idx.components.iter().find(|c| c.id == key) {
                let src = self.sources.iter().find(|s| &s.id == source_id)?;
                let root = self.source_roots.get(source_id)?.as_path();
                return Some((src, root, idx, comp));
            }
        }
        None
    }

    pub fn set_status(&mut self, msg: impl Into<String>, is_error: bool) {
        self.status_message = msg.into();
        self.status_is_error = is_error;
        self.status_dismissed = false;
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
        self.busy_task = None;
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
        self.busy_task = None;
        match result {
            Ok((idx, sha, checkout_dir)) => {
                let count = idx.components.len();
                let short_sha = &sha[..sha.len().min(7)];
                if let Some(src) = self.sources.iter_mut().find(|s| s.id == source_id) {
                    src.pinned_sha = Some(sha.clone());
                    src.enabled = true;
                }
                self.source_roots
                    .insert(source_id.to_string(), checkout_dir);
                self.source_indices.insert(source_id.to_string(), idx);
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

    pub fn filtered_components(&self) -> Vec<&DiscoveredComponent> {
        let q = self.search_query.trim().to_ascii_lowercase();
        self.source_indices
            .iter()
            .filter(|(src_id, _)| {
                self.source_filter
                    .as_deref()
                    .is_none_or(|f| f == src_id.as_str())
            })
            .flat_map(|(_, idx)| idx.components.iter())
            .filter(|c| {
                let kind_match = match self.kind_filter {
                    None => true,
                    Some(ComponentKind::Hook | ComponentKind::Command) => {
                        matches!(c.kind, ComponentKind::Hook | ComponentKind::Command)
                    }
                    Some(kind) => c.kind == kind,
                };
                let platform_match = self
                    .platform_filter
                    .is_none_or(|target| component_matches_platform(c, target));
                kind_match
                    && platform_match
                    && (q.is_empty()
                        || c.id.to_ascii_lowercase().contains(&q)
                        || c.source_id.to_ascii_lowercase().contains(&q)
                        || c.plugin_id
                            .as_deref()
                            .is_some_and(|p| p.to_ascii_lowercase().contains(&q))
                        || c.description.to_ascii_lowercase().contains(&q))
            })
            .collect()
    }

    /// Groups multi-component plugins (those declaring `plugin_id` with >1 item) for cherry-picking.
    pub fn multi_component_plugins(&self) -> Vec<(String, Vec<&DiscoveredComponent>)> {
        let mut groups: BTreeMap<String, Vec<&DiscoveredComponent>> = BTreeMap::new();
        for comp in self.filtered_components() {
            if let Some(pid) = comp.plugin_id.as_deref() {
                let group_key = make_selection_key(&comp.source_id, pid);
                groups.entry(group_key).or_default().push(comp);
            }
        }
        groups
            .into_iter()
            .filter(|(_, items)| items.len() > 1)
            .collect()
    }

    fn standalone_skills_dir(&self) -> Option<PathBuf> {
        self.config_path
            .as_deref()
            .and_then(Path::parent)
            .filter(|p| !p.as_os_str().is_empty())
            .map(|dir| dir.join("standalone-skills"))
    }

    /// Saves a catalog component as a standalone skill entry.
    /// Defaults to `ComponentOrigin::PinnedUpstream`; when `detach` is true, copies the
    /// component file(s) locally and records `ComponentOrigin::DetachedLocal`.
    pub fn save_standalone_skill(&mut self, key: &str, detach: bool) {
        let Some((src_id, comp_id, plugin_id, commit_sha, src_path)) =
            self.resolve_component(key).map(|(_, root, idx, comp)| {
                (
                    comp.source_id.clone(),
                    comp.id.clone(),
                    comp.plugin_id.clone(),
                    idx.commit_sha.clone(),
                    root.join(&comp.relative_path),
                )
            })
        else {
            self.set_status(
                format!("Component '{key}' not found in indexed sources."),
                true,
            );
            return;
        };

        let pinned_origin = ComponentOrigin::PinnedUpstream {
            source_id: src_id.clone(),
            plugin_id,
            commit_sha,
        };

        let (origin, local_path) = if detach {
            let Some(base_dir) = self.standalone_skills_dir() else {
                self.set_status("No config directory available for detached copy.", true);
                return;
            };
            match copy_component_detached(&src_path, &base_dir.join(&comp_id)) {
                Ok(dest) => (
                    pinned_origin.detach(&comp_id),
                    Some(dest.to_string_lossy().into_owned()),
                ),
                Err(err) => {
                    self.set_status(format!("Failed detaching '{comp_id}': {err}"), true);
                    return;
                }
            }
        } else {
            (pinned_origin, None)
        };

        let label = if origin.is_detached() {
            format!("Saved '{comp_id}' as detached local standalone skill")
        } else {
            format!("Saved '{comp_id}' as pinned upstream standalone skill")
        };

        if let Some(existing) = self
            .standalone_skills
            .iter_mut()
            .find(|r| r.id == comp_id && r.source_id == src_id)
        {
            existing.origin = origin;
            existing.local_path = local_path;
        } else {
            self.standalone_skills.push(StandaloneSkillRecord {
                id: comp_id,
                source_id: src_id,
                origin,
                local_path,
            });
        }
        self.persist();
        self.set_status(label, false);
    }

    /// Converts an existing pinned standalone skill record into a detached local copy.
    pub fn detach_standalone_skill(&mut self, id: &str) {
        let Some(idx) = self.standalone_skills.iter().position(|r| r.id == id) else {
            return;
        };
        if self.standalone_skills[idx].origin.is_detached() {
            return;
        }
        let key = make_selection_key(
            &self.standalone_skills[idx].source_id,
            &self.standalone_skills[idx].id,
        );
        self.save_standalone_skill(&key, true);
    }

    pub fn resolve_selected_with_deps(
        &self,
        project: &ProjectEntry,
    ) -> (Option<GraphPreview>, Vec<String>) {
        let mut skills_by_source: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut non_skill_keys: Vec<String> = Vec::new();

        for raw_key in &project.selected_ids {
            if let Some((src, _, _, comp)) = self.resolve_component(raw_key) {
                if comp.kind == ComponentKind::Skill {
                    skills_by_source
                        .entry(src.id.clone())
                        .or_default()
                        .push(comp.id.clone());
                } else {
                    non_skill_keys.push(make_selection_key(&src.id, &comp.id));
                }
            }
        }

        let mut merged_requested = Vec::new();
        let mut merged_resolved = Vec::new();
        let mut merged_transitive = Vec::new();
        let mut merged_edges = Vec::new();
        let mut ordered_keys = Vec::new();
        let mut seen = BTreeSet::new();

        for (source_id, requested_skills) in &skills_by_source {
            let Some(idx) = self.source_indices.get(source_id) else {
                continue;
            };
            let graph = idx.to_skill_graph();
            if let Ok(gp) = graph.preview_selection(requested_skills) {
                for id in &gp.requested {
                    merged_requested.push(make_selection_key(source_id, id));
                }
                for id in &gp.resolved_order {
                    let key = make_selection_key(source_id, id);
                    if seen.insert(key.clone()) {
                        ordered_keys.push(key.clone());
                    }
                    merged_resolved.push(key);
                }
                for pulled in &gp.transitive_additions {
                    merged_transitive.push(make_selection_key(source_id, pulled));
                }
                for (from, to) in &gp.edges {
                    merged_edges.push((
                        make_selection_key(source_id, from),
                        make_selection_key(source_id, to),
                    ));
                }
            } else {
                for id in requested_skills {
                    let key = make_selection_key(source_id, id);
                    if seen.insert(key.clone()) {
                        ordered_keys.push(key);
                    }
                }
            }
        }

        for key in non_skill_keys {
            if seen.insert(key.clone()) {
                ordered_keys.push(key);
            }
        }

        let preview = if merged_resolved.is_empty() {
            None
        } else {
            Some(GraphPreview {
                requested: merged_requested,
                resolved_order: merged_resolved,
                transitive_additions: merged_transitive,
                edges: merged_edges,
            })
        };

        (preview, ordered_keys)
    }

    pub fn compute_preview(&self) -> (Option<GraphPreview>, BudgetSummary, CategoryBreakdown) {
        let mut breakdown = CategoryBreakdown::default();
        let Some(project) = self.active_project() else {
            return (
                None,
                summarize_budget(&[], Some(DEFAULT_CONTEXT_LIMIT)),
                breakdown,
            );
        };
        if self.source_indices.is_empty()
            && project
                .cached_inventory
                .components
                .iter()
                .all(|c| c.ownership != ComponentOwnership::NativeUnmanaged)
        {
            return (
                None,
                summarize_budget(&[], Some(project.budget_limit)),
                breakdown,
            );
        }

        let (preview, resolved_keys) = if self.source_indices.is_empty() {
            (None, Vec::new())
        } else {
            self.resolve_selected_with_deps(project)
        };

        let mut estimates = Vec::new();
        let mut extra_tier1_tokens = 0usize;
        let mut extra_tier2_tokens = 0usize;
        let mut extra_warnings = Vec::new();
        let mut scope_items: Vec<(String, Vec<String>)> = Vec::new();
        let mut seen = BTreeSet::new();

        for key in &resolved_keys {
            if !seen.insert(key.clone()) {
                continue;
            }
            let Some((_, src_root, _, comp)) = self.resolve_component(key) else {
                continue;
            };
            let full_path = src_root.join(&comp.relative_path);
            let tok = match comp.kind {
                ComponentKind::Skill => match estimate_skill_dir_tokens(&full_path) {
                    Ok(rep) => {
                        let active = rep.estimate.total_tokens
                            + if self.include_tier3 {
                                rep.estimate.tier3_references_tokens
                            } else {
                                0
                            };
                        if !rep.paths.is_empty() {
                            scope_items.push((key.clone(), rep.paths));
                        }
                        extra_warnings.extend(rep.warnings);
                        estimates.push(rep.estimate);
                        active
                    }
                    Err(_) => {
                        let fallback = estimate_text_tokens(&comp.description);
                        extra_tier2_tokens += fallback;
                        fallback
                    }
                },
                ComponentKind::Rule => {
                    let content = fs::read_to_string(&full_path).unwrap_or_default();
                    if let Ok(doc) = parse_skill_markdown(&content)
                        && !doc.paths.is_empty()
                    {
                        scope_items.push((key.clone(), doc.paths));
                    }
                    let t =
                        estimate_text_tokens(&content).max(estimate_text_tokens(&comp.description));
                    extra_tier1_tokens += t;
                    t
                }
                _ => {
                    let content = fs::read_to_string(&full_path).unwrap_or_default();
                    let t =
                        estimate_text_tokens(&content).max(estimate_text_tokens(&comp.description));
                    extra_tier2_tokens += t;
                    t
                }
            };

            match comp.kind {
                ComponentKind::Rule => {
                    breakdown.rules_tokens += tok;
                    breakdown.rules_items.push((comp.id.clone(), tok));
                }
                ComponentKind::Skill => {
                    breakdown.skills_tokens += tok;
                    breakdown.skills_items.push((comp.id.clone(), tok));
                }
                ComponentKind::McpServer => {
                    breakdown.mcp_tokens += tok;
                    breakdown.mcp_items.push((comp.id.clone(), tok));
                }
                ComponentKind::Hook | ComponentKind::Command => {
                    breakdown.hooks_tokens += tok;
                    breakdown.hooks_items.push((comp.id.clone(), tok));
                }
                ComponentKind::Agent => {
                    breakdown.skills_tokens += tok;
                    breakdown.skills_items.push((comp.id.clone(), tok));
                }
            }
        }

        // Include pre-existing NativeUnmanaged disk components so Estimated Context Cost
        // reflects the real workspace footprint without double-counting managed items.
        for entry in &project.cached_inventory.components {
            if entry.ownership != ComponentOwnership::NativeUnmanaged {
                continue;
            }
            let folder_tag = folder_attribution_label(&entry.folder_role);
            let label = format!("{} (native · {})", entry.id, folder_tag);
            let t3_extra = if self.include_tier3 && entry.kind == ComponentKind::Skill {
                entry.token_estimate.tier3_references_tokens
            } else {
                0
            };
            let tok = entry.token_estimate.total_tokens + t3_extra;
            match entry.kind {
                ComponentKind::Rule => {
                    extra_tier1_tokens += entry.token_estimate.total_tokens;
                    breakdown.rules_tokens += tok;
                    breakdown.rules_items.push((label.clone(), tok));
                }
                ComponentKind::Skill => {
                    extra_tier1_tokens += entry.token_estimate.tier1_metadata_tokens;
                    extra_tier2_tokens += entry.token_estimate.tier2_body_tokens + t3_extra;
                    breakdown.skills_tokens += tok;
                    breakdown.skills_items.push((label.clone(), tok));
                }
                ComponentKind::Agent => {
                    extra_tier2_tokens += entry.token_estimate.total_tokens;
                    breakdown.skills_tokens += tok;
                    breakdown.skills_items.push((label.clone(), tok));
                }
                ComponentKind::McpServer => {
                    extra_tier2_tokens += entry.token_estimate.total_tokens;
                    breakdown.mcp_tokens += tok;
                    breakdown.mcp_items.push((label.clone(), tok));
                }
                ComponentKind::Hook | ComponentKind::Command => {
                    extra_tier2_tokens += entry.token_estimate.total_tokens;
                    breakdown.hooks_tokens += tok;
                    breakdown.hooks_items.push((label.clone(), tok));
                }
            }
            if !entry.paths.is_empty() {
                scope_items.push((label, entry.paths.clone()));
            }
        }

        if let Some(gp) = &preview {
            for pulled in &gp.transitive_additions {
                let required_by: Vec<String> = gp
                    .edges
                    .iter()
                    .filter(|(_, to)| to == pulled)
                    .map(|(from, _)| from.clone())
                    .collect();
                extra_warnings.push(BudgetWarning::TransitiveDependency {
                    pulled_id: pulled.clone(),
                    required_by,
                });
            }
        }

        let mut summary = summarize_budget(&estimates, Some(project.budget_limit));
        summary.tier1_always_on_tokens += extra_tier1_tokens;
        summary.tier2_on_demand_tokens += extra_tier2_tokens;
        summary.total_active_tokens =
            summary.tier1_always_on_tokens + summary.tier2_on_demand_tokens;
        summary.over_budget = summary
            .budget_limit
            .is_some_and(|limit| summary.total_active_tokens > limit);
        if summary.over_budget
            && let Some(limit) = summary.budget_limit
            && !summary
                .warnings
                .iter()
                .any(|w| matches!(w, BudgetWarning::OverBudget { .. }))
        {
            summary.warnings.push(BudgetWarning::OverBudget {
                total_active_tokens: summary.total_active_tokens,
                budget_limit: limit,
            });
        }
        summary.warnings.extend(extra_warnings);
        summary
            .warnings
            .extend(detect_overlapping_scopes(&scope_items, false));
        (preview, summary, breakdown)
    }

    pub fn run_injection(&mut self, dry_run: bool) {
        let Some(project) = self.active_project().cloned() else {
            return;
        };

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
            self.status_message = String::from("Select at least one skill/rule in Plugins first.");
            return;
        }
        if !project.selected_ids.is_empty() && self.source_indices.is_empty() {
            self.status_message = String::from("Load a valid source directory before syncing.");
            return;
        }

        let adapter = adapter_for(project.target_platform);
        let (_, target_keys) = self.resolve_selected_with_deps(&project);
        let target_mode = project.injection_mode;

        let mut desired = Vec::new();
        let mut desired_patches = Vec::new();
        let mut upstreams_map: BTreeMap<String, UpstreamSpec> = BTreeMap::new();
        let mut selections = Vec::new();

        for key in &target_keys {
            let Some((src, src_root, idx, comp)) = self.resolve_component(key) else {
                continue;
            };
            if let Some(reason) = adapter.unsupported_reason(comp.kind) {
                self.status_message = format!(
                    "Cannot sync: '{}' ({:?}) is unsupported on {}: {reason}",
                    comp.id,
                    comp.kind,
                    project.target_platform.as_str()
                );
                return;
            }
            let full_src = src_root.join(&comp.relative_path);
            if adapter
                .config_target_for(&primary_path, comp.kind)
                .is_some()
            {
                match collect_component_config_patch(
                    adapter.as_ref(),
                    &primary_path,
                    comp,
                    &full_src,
                    target_mode,
                ) {
                    Ok(Some(mut patch)) => {
                        patch.source_url = idx.source_url.clone();
                        patch.commit_sha = idx.commit_sha.clone().unwrap_or_default();
                        desired_patches.push(patch);
                    }
                    Ok(None) => {}
                    Err(err) => {
                        self.status_message = format!("Failed collecting '{}': {err}", comp.id);
                        return;
                    }
                }
            } else {
                let include_scripts = is_component_selected(&project, &comp.source_id, &comp.id);
                let emitted = match collect_component_emitted_files(
                    adapter.as_ref(),
                    comp.kind,
                    &comp.id,
                    &full_src,
                    include_scripts,
                ) {
                    Ok(files) => files,
                    Err(err) => {
                        self.status_message = format!("Failed collecting '{}': {err}", comp.id);
                        return;
                    }
                };

                for (target_rel_path, content) in emitted {
                    desired.push(DesiredInjection {
                        component_id: comp.id.clone(),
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
                    risk_tier: comp.risk_tier,
                    license: None,
                });
            selections.push(ComponentSelection {
                id: comp.id.clone(),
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

        let manifest = build_project_manifest(
            Some(project.budget_limit),
            upstreams_map.into_values().collect(),
            selections,
        );

        match apply_multi_target_injection_with_patches(
            &primary_path,
            &member_paths,
            &explicit_scopes,
            &desired,
            &desired_patches,
            &project.overlay_hashes,
            Some(&manifest),
            dry_run,
        ) {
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
                        for target_res in &multi_report.targets {
                            let target_key = target_res.target_root.to_string_lossy().into_owned();
                            let prev_for_target = p.overlay_hashes.get(&target_key);
                            let skipped_set: BTreeSet<&str> = target_res
                                .report
                                .skipped_conflicts
                                .iter()
                                .map(String::as_str)
                                .collect();
                            let mut next_hashes = BTreeMap::new();
                            for d in &desired {
                                if d.mode != InjectionMode::LocalOverlay {
                                    continue;
                                }
                                if skipped_set.contains(d.target_rel_path.as_str()) {
                                    if let Some(prev_hash) =
                                        prev_for_target.and_then(|m| m.get(&d.target_rel_path))
                                    {
                                        next_hashes
                                            .insert(d.target_rel_path.clone(), prev_hash.clone());
                                    }
                                    continue;
                                }
                                let mut scoped = d.clone();
                                scoped.scope_paths = target_res.effective_scopes.clone();
                                next_hashes.insert(
                                    d.target_rel_path.clone(),
                                    sha256_hex(&scoped.rendered_bytes()),
                                );
                            }
                            for patch in &desired_patches {
                                if patch.mode != InjectionMode::LocalOverlay {
                                    continue;
                                }
                                for kp in &patch.patches {
                                    let compound =
                                        format!("{}#{}", patch.target_rel_path, kp.key_path);
                                    if skipped_set.contains(compound.as_str()) {
                                        if let Some(prev_hash) =
                                            prev_for_target.and_then(|m| m.get(&compound))
                                        {
                                            next_hashes.insert(compound, prev_hash.clone());
                                        }
                                        continue;
                                    }
                                    if let Ok(hash) =
                                        canonical_value_hash(patch.format, &kp.serialized_value)
                                    {
                                        next_hashes.insert(compound, hash);
                                    }
                                }
                            }
                            if let Some(prev_map) = prev_for_target {
                                for (rel, prev_hash) in prev_map {
                                    if skipped_set.contains(rel.as_str())
                                        && !next_hashes.contains_key(rel)
                                    {
                                        next_hashes.insert(rel.clone(), prev_hash.clone());
                                    }
                                }
                            }
                            if next_hashes.is_empty() {
                                p.overlay_hashes.remove(&target_key);
                            } else {
                                p.overlay_hashes.insert(target_key, next_hashes);
                            }
                        }
                    }
                    p.last_report = primary_report;
                    p.last_multi_report = Some(multi_report);
                    p.refresh_disk_sync_cache();
                }

                self.refresh_active_project_inventory();

                if !dry_run {
                    self.persist();
                }

                let msg = if dry_run {
                    if conflicts > 0 {
                        format!(
                            "Dry-run ({target_count} target(s)): {writes} write(s), {removals} removal(s), {conflicts} conflict(s) (kept local)"
                        )
                    } else {
                        format!(
                            "Dry-run ({target_count} target(s)): {writes} write(s), {removals} removal(s), {conflicts} conflict(s)"
                        )
                    }
                } else if conflicts > 0 {
                    format!(
                        "Synced ({target_count} target(s)): {writes} written, {removals} removed, {overlays} local overlay, {conflicts} conflict(s) kept local"
                    )
                } else {
                    format!(
                        "Synced ({target_count} target(s)): {writes} written, {removals} removed, {overlays} local overlay, {conflicts} conflict(s)"
                    )
                };
                self.set_status(msg, conflicts > 0 && !dry_run);
            }
            Err(err) => {
                self.set_status(format!("Sync failed: {err}"), true);
            }
        }
    }

    fn invalidate_active_reports(&mut self) {
        if let Some(p) = self.active_project_mut() {
            p.last_report = None;
            p.last_multi_report = None;
        }
    }

    pub fn toggle_component_unchecked(&mut self, key: &str) {
        let bare_id = key.split_once("::").map(|(_, comp_id)| comp_id);
        if let Some(p) = self.active_project_mut() {
            let removed_composite = p.selected_ids.remove(key);
            let removed_bare = bare_id.is_some_and(|b| p.selected_ids.remove(b));
            if !removed_composite && !removed_bare {
                p.selected_ids.insert(key.to_string());
            }
            p.last_report = None;
            p.last_multi_report = None;
        }
        self.inspected_id = Some(InspectedTarget::Catalog(key.to_string()));
        self.refresh_active_project_inventory();
        self.persist();
    }

    fn navigate_to(&mut self, next: MainView) {
        if self.view != next {
            self.nav_back.push(self.view);
            self.nav_forward.clear();
            self.view = next;
        }
    }

    pub fn update(&mut self, msg: Message) -> Task<Message> {
        match msg {
            Message::Noop => {}
            Message::WindowResized(w, h) => {
                self.viewport_size = (w.max(320.0), h.max(240.0));
            }
            Message::DismissStatus => {
                self.status_dismissed = true;
            }
            Message::OpenPluginsCatalog => self.navigate_to(MainView::PluginsCatalog),
            Message::OpenPluginsInstalled => self.navigate_to(MainView::PluginsInstalled),
            Message::OpenDiffView => {
                self.navigate_to(MainView::DiffAndSync);
                if self
                    .active_project()
                    .is_some_and(|p| !p.selected_ids.is_empty())
                {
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
            Message::SelectProject(idx) => {
                if idx < self.projects.len() {
                    if self.active_project_idx != idx {
                        self.inventory_folder_filter = None;
                    }
                    self.active_project_idx = idx;
                    if let Some(p) = self.projects.get_mut(idx) {
                        p.refresh_disk_sync_cache();
                    }
                    self.refresh_project_inventory(idx);
                    self.navigate_to(MainView::ProjectOverview);
                    self.persist();
                }
            }
            Message::SetActiveProject(idx) => {
                if idx < self.projects.len() {
                    if self.active_project_idx != idx {
                        self.inventory_folder_filter = None;
                    }
                    self.active_project_idx = idx;
                    if let Some(p) = self.projects.get_mut(idx) {
                        p.refresh_disk_sync_cache();
                    }
                    self.refresh_project_inventory(idx);
                    self.persist();
                }
            }
            Message::QuickAddToProject(idx) => {
                if idx < self.projects.len() {
                    if self.active_project_idx != idx {
                        self.inventory_folder_filter = None;
                    }
                    self.active_project_idx = idx;
                    if let Some(p) = self.projects.get_mut(idx) {
                        p.refresh_disk_sync_cache();
                    }
                    self.refresh_project_inventory(idx);
                    self.navigate_to(MainView::PluginsCatalog);
                    self.persist();
                }
            }
            Message::OpenProjectSub(idx, sub) => {
                if idx < self.projects.len() {
                    if self.active_project_idx != idx {
                        self.inventory_folder_filter = None;
                    }
                    self.active_project_idx = idx;
                    if let Some(p) = self.projects.get_mut(idx) {
                        p.refresh_disk_sync_cache();
                    }
                    self.refresh_project_inventory(idx);
                    self.navigate_to(sub);
                    if sub == MainView::DiffAndSync {
                        self.run_injection(true);
                    }
                    self.persist();
                }
            }
            Message::ToggleSidebar => {
                self.sidebar_collapsed = !self.sidebar_collapsed;
                self.persist();
            }
            Message::TogglePinnedSection => self.pinned_expanded = !self.pinned_expanded,
            Message::ToggleProjectsSection => self.projects_expanded = !self.projects_expanded,
            Message::ToggleSourcesSection => self.sources_expanded = !self.sources_expanded,
            Message::HoverProject(idx) => self.hovered_project = idx,
            Message::OpenProjectContextMenu(idx) => {
                self.overlay = OverlayModal::ProjectContextMenu(idx);
            }
            Message::TogglePinProject(idx) => {
                if let Some(p) = self.projects.get_mut(idx) {
                    p.pinned = !p.pinned;
                    let state = if p.pinned { "Pinned" } else { "Unpinned" };
                    self.status_message = format!("{state} project '{}'", p.name);
                }
                self.overlay = OverlayModal::None;
                self.persist();
            }
            Message::CopyProjectName(idx) => {
                if let Some(p) = self.projects.get(idx) {
                    if copy_to_clipboard(&p.name) {
                        self.status_message = format!("Copied project name '{}'", p.name);
                    } else {
                        self.status_message =
                            format!("Clipboard unavailable — failed to copy '{}'", p.name);
                    }
                }
                self.overlay = OverlayModal::None;
            }
            Message::OpenFileManager(idx) => {
                if let Some(p) = self.projects.get(idx) {
                    let path = config::expand_tilde(p.primary_folder.trim());
                    let _ = Command::new("xdg-open").arg(&path).spawn();
                    self.status_message = format!("Opening {} in file manager", path.display());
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
                    let removed = self.projects.remove(idx);
                    if self.active_project_idx >= self.projects.len() && !self.projects.is_empty() {
                        self.active_project_idx = self.projects.len() - 1;
                    }
                    if self.projects.is_empty() {
                        self.active_project_idx = 0;
                        self.view = MainView::PluginsCatalog;
                    } else {
                        self.refresh_active_project_inventory();
                    }
                    self.inventory_folder_filter = None;
                    self.status_message = format!(
                        "Removed '{}' from Cockpit (disk files untouched)",
                        removed.name
                    );
                }
                self.overlay = OverlayModal::None;
                self.persist();
            }
            Message::CloseOverlay => self.overlay = OverlayModal::None,
            Message::DismissTop => {
                if self.overlay != OverlayModal::None {
                    self.overlay = OverlayModal::None;
                } else if self.inspected_id.is_some() {
                    self.inspected_id = None;
                }
            }
            Message::ToggleSettings => {
                if matches!(self.overlay, OverlayModal::Settings(_)) {
                    self.overlay = OverlayModal::None;
                } else {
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
                    self.active_project_idx = idx;
                    self.persist();
                }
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
                if let Some(raw_primary) = self.draft_folders.first().cloned() {
                    let primary = config::expand_tilde(raw_primary.trim())
                        .to_string_lossy()
                        .into_owned();
                    let name = Path::new(&primary)
                        .file_name()
                        .and_then(|s| s.to_str())
                        .filter(|s| !s.is_empty())
                        .unwrap_or("new-project")
                        .to_string();
                    let mut entry = ProjectEntry::new(&name, primary, false);
                    entry.injection_mode = self.default_mode;
                    entry.member_folders = self
                        .draft_folders
                        .iter()
                        .skip(1)
                        .map(|f| {
                            config::expand_tilde(f.trim())
                                .to_string_lossy()
                                .into_owned()
                        })
                        .collect();
                    entry.budget_limit = self
                        .budget_limit_input
                        .trim()
                        .parse::<usize>()
                        .map(|n| n.max(500))
                        .unwrap_or(DEFAULT_CONTEXT_LIMIT);
                    self.projects.push(entry);
                    self.active_project_idx = self.projects.len() - 1;
                    self.inventory_folder_filter = None;
                    self.refresh_active_project_inventory();
                    self.view = MainView::ProjectOverview;
                    self.status_message = format!("Created project '{name}'");
                    self.persist();
                }
                self.overlay = OverlayModal::None;
            }
            Message::SearchChanged(v) => self.search_query = v,
            Message::ToggleCatalogFilter => {
                self.catalog_filter_open = !self.catalog_filter_open;
            }
            Message::SetKindFilter(kind) => {
                self.kind_filter = kind;
            }
            Message::SetSourceFilter(source_id) => {
                self.source_filter = source_id;
            }
            Message::SetCatalogPlatformFilter(platform) => {
                self.platform_filter = platform;
            }
            Message::ToggleExpandPlugin(group_key) => {
                if !self.expanded_plugins.remove(&group_key) {
                    self.expanded_plugins.insert(group_key);
                }
            }
            Message::SaveStandaloneSkill { key, detach } => {
                self.save_standalone_skill(&key, detach);
            }
            Message::DetachStandaloneSkill(id) => {
                self.detach_standalone_skill(&id);
            }
            Message::RemoveStandaloneSkill(id) => {
                let before = self.standalone_skills.len();
                self.standalone_skills.retain(|r| r.id != id);
                if self.standalone_skills.len() != before {
                    self.persist();
                    self.set_status(format!("Removed standalone skill '{id}'"), false);
                }
            }
            Message::SourcePathChanged(v) => {
                self.source_path = v;
                self.sync_local_source_path();
                self.persist();
            }
            Message::ReloadSource => {
                self.sync_local_source_path();
                self.persist();
                let sources = self.sources.clone();
                let cache_root = self.cache_root.clone();
                self.busy_task = Some(String::from("Scanning sources..."));
                self.set_status("Scanning configured sources...", false);
                return spawn_blocking_task(
                    move || scan_sources_offline(&sources, cache_root.as_deref()),
                    |opt| match opt {
                        Some(outcome) => Message::SourcesReloaded(outcome),
                        None => Message::SourcesReloaded(SourceReloadOutcome {
                            indices: BTreeMap::new(),
                            roots: BTreeMap::new(),
                            pinned_shas: BTreeMap::new(),
                            total_items: 0,
                            loaded_sources: 0,
                        }),
                    },
                );
            }
            Message::SourcesReloaded(outcome) => {
                self.apply_reload_outcome(outcome);
                self.persist();
            }
            Message::FetchGitSource(source_id) => {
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
                self.busy_task = Some(format!("Fetching '{source_id}'..."));
                self.set_status(format!("Fetching Git source '{source_id}'..."), false);
                return spawn_blocking_task(
                    move || {
                        let res =
                            fetch_git_source_blocking(&source_id, &location, &git_ref, &cache_root);
                        (source_id, res)
                    },
                    move |opt| match opt {
                        Some((id, result)) => Message::GitSourceFetched {
                            source_id: id,
                            result,
                        },
                        None => Message::GitSourceFetched {
                            source_id: String::new(),
                            result: Err(String::from("Background Git fetch task interrupted.")),
                        },
                    },
                );
            }
            Message::GitSourceFetched { source_id, result } => {
                self.apply_git_fetch_result(&source_id, result);
            }
            Message::ToggleSourceEnabled(source_id) => {
                if let Some(src) = self.sources.iter_mut().find(|s| s.id == source_id) {
                    src.enabled = !src.enabled;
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
                    self.reload_all_sources();
                    self.persist();
                }
            }
            Message::NewSourceIdChanged(v) => self.new_source_id = v,
            Message::NewSourceLocationChanged(v) => self.new_source_location = v,
            Message::NewSourceGitRefChanged(v) => self.new_source_git_ref = v,
            Message::ToggleNewSourceIsGit => self.new_source_is_git = !self.new_source_is_git,
            Message::AddSource => {
                let id = self.new_source_id.trim().to_string();
                let location = self.new_source_location.trim().to_string();
                if let Err(err) = validate_source_id(&id) {
                    self.status_message = format!("Invalid source ID '{id}': {err}");
                    return Task::none();
                }
                if self.sources.iter().any(|s| s.id == id) {
                    self.status_message = format!("Source ID '{id}' already exists.");
                    return Task::none();
                }
                if location.is_empty() {
                    self.status_message = String::from("Enter a local path or Git repository URL.");
                    return Task::none();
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
                self.new_source_id.clear();
                self.new_source_location.clear();
                self.new_source_git_ref.clear();
                self.reload_all_sources();
                self.persist();
                if is_git {
                    self.status_message =
                        format!("Added Git source '{id}' — click Fetch to download.");
                }
            }
            Message::InspectComponent(id) => {
                self.inspected_id = Some(InspectedTarget::Catalog(id));
            }
            Message::InspectInventory {
                folder_root,
                relative_path,
            } => {
                self.inspected_id = Some(InspectedTarget::Inventory {
                    folder_root,
                    relative_path,
                });
            }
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
            Message::CloseInspector => self.inspected_id = None,
            Message::CopyComponentId(id) => {
                if copy_to_clipboard(&id) {
                    self.status_message = format!("Copied component ID '{id}'");
                } else {
                    self.status_message = format!("Clipboard unavailable — failed to copy '{id}'");
                }
            }
            Message::RequestToggleComponent(id) => {
                if self.projects.is_empty() {
                    self.status_message =
                        String::from("Create a project before injecting components.");
                    self.create_tab = CreateProjectTab::LocalMachine;
                    self.draft_folders.clear();
                    self.draft_folder_input.clear();
                    self.overlay = OverlayModal::CreateProject;
                    return Task::none();
                }
                let already_selected = self.active_project().is_some_and(|p| {
                    p.selected_ids.contains(&id)
                        || id
                            .split_once("::")
                            .is_some_and(|(_, bare)| p.selected_ids.contains(bare))
                });
                if already_selected {
                    self.toggle_component_unchecked(&id);
                    return Task::none();
                }
                let resolved = self
                    .resolve_component(&id)
                    .map(|(_, _, _, c)| (c.id.clone(), c.kind, c.risk_tier));
                if let Some((comp_id, kind, _)) = &resolved
                    && let Some(project) = self.active_project()
                    && let Some(reason) =
                        adapter_for(project.target_platform).unsupported_reason(*kind)
                {
                    self.status_message = format!(
                        "'{comp_id}' is unsupported on {}: {reason}",
                        project.target_platform.as_str()
                    );
                    return Task::none();
                }
                match resolved.map(|(_, _, risk)| risk) {
                    Some(RiskTier::Tier1Executable) if self.prompt_tier1 => {
                        self.overlay = OverlayModal::Tier1Approval(id);
                    }
                    Some(RiskTier::Tier2Runtime) => {
                        self.overlay = OverlayModal::Tier2Bootstrap(id);
                    }
                    _ => self.toggle_component_unchecked(&id),
                }
            }
            Message::ApproveTier1(id) | Message::ApproveTier2(id) => {
                self.toggle_component_unchecked(&id);
                self.overlay = OverlayModal::None;
                self.status_message = format!("Explicitly approved '{id}' for this project");
            }
            Message::ToggleAccordionSkills => self.acc_skills_open = !self.acc_skills_open,
            Message::ToggleAccordionAgents => self.acc_agents_open = !self.acc_agents_open,
            Message::ToggleAccordionMcp => self.acc_mcp_open = !self.acc_mcp_open,
            Message::ToggleAccordionHooks => self.acc_hooks_open = !self.acc_hooks_open,
            Message::ToggleExpandCatalog => self.catalog_expanded = !self.catalog_expanded,
            Message::SetInventoryOriginFilter(filter) => {
                self.inventory_origin_filter = filter;
            }
            Message::SetInventoryFolderFilter(folder) => {
                self.inventory_folder_filter = folder;
            }
            Message::SetInventoryPlatformFilter(platform) => {
                self.inventory_platform_filter = platform;
            }
            Message::SetInventoryKindFilter(kind) => {
                self.inventory_kind_filter = kind;
            }
            Message::ToggleInventoryConflictsOnly => {
                self.inventory_conflicts_only = !self.inventory_conflicts_only;
            }
            Message::ResetInventoryFilters => {
                self.reset_inventory_filters();
            }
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
                    p.member_folders.remove(idx);
                    p.last_report = None;
                    p.last_multi_report = None;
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
            Message::ComputeDryRun => self.run_injection(true),
            Message::ApplySync => self.run_injection(false),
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
                self.persist();
            }
            Message::SetConflictPolicyAsk(v) => {
                self.conflict_ask = v;
                self.persist();
            }
            Message::BudgetLimitChanged(v) => {
                self.budget_limit_input = v.clone();
                if let Ok(limit) = v.trim().parse::<usize>()
                    && let Some(p) = self.active_project_mut()
                {
                    p.budget_limit = limit.max(500);
                }
                self.persist();
            }
        }
        Task::none()
    }
}

fn spawn_blocking_task<T, F, M>(
    work: F,
    map: impl FnOnce(Option<T>) -> M + Send + 'static,
) -> Task<M>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
    M: Send + 'static,
{
    let (tx, rx) = iced::futures::channel::oneshot::channel();
    std::thread::spawn(move || {
        let _ = tx.send(work());
    });
    Task::perform(async move { rx.await.ok() }, map)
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
                let root = config::expand_tilde(src.location.trim());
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

fn pick_folder_native() -> Option<String> {
    if let Ok(out) = Command::new("zenity")
        .args([
            "--file-selection",
            "--directory",
            "--title=Select Project Folder",
        ])
        .output()
        && out.status.success()
    {
        let p = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !p.is_empty() {
            return Some(p);
        }
    }
    if let Ok(out) = Command::new("kdialog")
        .args(["--getexistingdirectory", "."])
        .output()
        && out.status.success()
    {
        let p = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !p.is_empty() {
            return Some(p);
        }
    }
    None
}

#[cfg(test)]
fn copy_to_clipboard(_value: &str) -> bool {
    true
}

#[cfg(not(test))]
fn copy_to_clipboard(value: &str) -> bool {
    let Ok(mut child) = Command::new("wl-copy")
        .stdin(std::process::Stdio::piped())
        .spawn()
    else {
        return false;
    };
    use std::io::Write;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(value.as_bytes());
    }
    child.wait().is_ok_and(|s| s.success())
}

#[cfg(test)]
fn open_in_file_manager(_path: &Path) -> bool {
    true
}

#[cfg(not(test))]
fn open_in_file_manager(path: &Path) -> bool {
    Command::new("xdg-open").arg(path).spawn().is_ok()
}

/// Checks whether a catalog component declares compatibility with `target`.
/// Components without `supported_platforms` metadata (legacy sources) remain visible on all targets.
pub fn component_matches_platform(comp: &DiscoveredComponent, target: PlatformTarget) -> bool {
    comp.supported_platforms.is_empty() || comp.supported_platforms.contains(&target)
}

fn copy_component_detached(src: &Path, dest_dir: &Path) -> Result<PathBuf, String> {
    let meta = fs::symlink_metadata(src).map_err(|e| e.to_string())?;
    if meta.file_type().is_symlink() {
        return Err(String::from("refusing to detach symlinked source path"));
    }
    fs::create_dir_all(dest_dir).map_err(|e| e.to_string())?;
    if meta.is_file() {
        let name = src
            .file_name()
            .ok_or_else(|| String::from("source file has no filename"))?;
        let dest_file = dest_dir.join(name);
        fs::copy(src, &dest_file).map_err(|e| e.to_string())?;
        return Ok(dest_file);
    }
    if meta.is_dir() {
        let entries = fs::read_dir(src).map_err(|e| e.to_string())?;
        for entry in entries.flatten() {
            let child = entry.path();
            let child_meta = fs::symlink_metadata(&child).map_err(|e| e.to_string())?;
            if child_meta.file_type().is_symlink() {
                continue;
            }
            if child_meta.is_file() {
                fs::copy(&child, dest_dir.join(entry.file_name())).map_err(|e| e.to_string())?;
            }
        }
        return Ok(dest_dir.to_path_buf());
    }
    Err(String::from("unsupported source file type"))
}

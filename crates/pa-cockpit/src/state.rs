//! Application state, messages, domain wiring (`pa-core` + `pa-adapters`), and safe OS folder picker.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

use iced::Task;
use iced::widget::{Id, operation, text_editor};
use pa_adapters::{
    DEFAULT_ECC_REPO_URL, DiscoveredComponent, GatewaySavingsPreview, GitSource,
    MCP_GATEWAY_FIXED_OVERHEAD_TOKENS, MCP_GATEWAY_SERVER_ID, UpstreamIndex, adapter_for,
    build_mcp_gateway_config_patch, collect_component_config_patch,
    collect_component_emitted_files, estimate_gateway_savings, index_upstream_tree,
    infer_component_group_label, resolve_head_sha, scan_project_inventory, validate_source_id,
    xdg_sources_cache_dir,
};
use pa_core::{
    BudgetSummary, BudgetWarning, ComponentKind, ComponentOrigin, ComponentOwnership,
    ComponentSelection, CrossSourceSlugCollision, DesiredInjection, FolderRole, GraphPreview,
    InjectionMode, InjectionReport, InjectionStrategy, MemberFolderKind,
    MultiTargetInjectionReport, NativeCollisionWarning, NativeComponentEntry, OwnedKeyEntry,
    PlatformTarget, ProjectInventory, ProjectLockfile, ProviderKind, RiskTier,
    SlugCollisionStrategy, SyncActionKind, UpstreamSpec, apply_multi_target_injection_with_patches,
    build_project_manifest, canonical_value_hash, classify_member_folders,
    decode_overlay_config_key, detect_cross_source_slug_collisions, detect_overlapping_scopes,
    encode_overlay_config_key, estimate_skill_dir_tokens, estimate_text_tokens,
    infer_config_format, load_lockfile, merge_config_file, parse_skill_markdown,
    resolve_effective_slug, sha256_hex, summarize_budget,
};

use crate::config::{
    self, CONFIG_SCHEMA_VERSION, CockpitConfig, PersistedProject, SourceConfig,
    StandaloneSkillRecord,
};

pub const DEFAULT_CONTEXT_LIMIT: usize = 20_000;
pub const MAX_INSPECTED_FILE_BYTES: u64 = 524_288;
pub const CATALOG_SEARCH_ID: &str = "pa-catalog-search";
pub const SETTINGS_SEARCH_ID: &str = "pa-settings-search";
pub const RIGHT_SEARCH_ID: &str = "pa-right-search";
pub const SIDEBAR_FILTER_ID: &str = "pa-sidebar-filter";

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

/// Preview summary shown before staging a whole sub-plugin or category group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupStagePreview {
    pub group_key: String,
    pub label: String,
    pub candidate_keys: Vec<String>,
    pub skipped_unsupported: Vec<String>,
    pub tier1_or_higher_ids: Vec<String>,
    pub collision_ids: Vec<String>,
    pub incremental_tokens: usize,
    pub projected_total_tokens: usize,
    pub budget_limit: usize,
    pub over_budget: bool,
}

/// Non-blocking recommendation surfaced when a newly staged skill references missing dependencies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DependencyRecommendation {
    pub root_key: String,
    pub root_id: String,
    /// `(selection_key, component_id, estimated_tokens)` for each missing transitive dependency.
    pub missing_deps: Vec<(String, String, usize)>,
    pub incremental_tokens: usize,
    pub projected_total_tokens: usize,
    pub budget_limit: usize,
    pub over_budget: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OverlayModal {
    None,
    Settings(SettingsSection),
    CreateProject,
    ProjectContextMenu(usize),
    WorkspaceMenu,
    DeleteProjectConfirm(usize),
    Tier1Approval(String),
    Tier2Bootstrap(String),
    GroupStageConfirm(GroupStagePreview),
}

/// Target shown in the right contextual inspector drawer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InspectedTarget {
    Catalog(String),
    Inventory {
        folder_root: PathBuf,
        relative_path: String,
    },
    FilePath(PathBuf),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PendingInspectorNav {
    InspectTarget(InspectedTarget),
    OpenProjectItem {
        project_idx: usize,
        target: InspectedTarget,
    },
    BackToRightHome,
    CloseInspector,
    CloseRightSidebar,
    SelectProject(usize),
    SetActiveProject(usize),
    QuickAddToProject(usize),
    OpenProjectSub(usize, MainView),
    OpenProjectSettings(usize),
    ConfirmCreateProject,
    ConfirmDeleteProject(usize),
    DisableSidebarFileEdits,
}

#[derive(Debug)]
pub struct InspectedFileState {
    pub path: PathBuf,
    pub display_path: String,
    pub source_label: String,
    pub editable: bool,
    pub read_only_reason: Option<String>,
    pub content: text_editor::Content,
    pub original_hash: String,
    pub dirty: bool,
    pub external_conflict: bool,
    pub edit_mode: bool,
    pub validation_error: Option<String>,
    pub is_skill_md: bool,
    pub line_count: usize,
    pub token_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RightSearchResult {
    pub label: String,
    pub subtitle: String,
    pub badge: String,
    pub target: InspectedTarget,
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
    project
        .sync_state_cache
        .disk_conflicts
        .contains(&(entry.folder_root.clone(), entry.relative_path.clone()))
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

/// Derived preview data cached outside Iced's `view()` render loop so rendering
/// never reads `SKILL.md` / `references/**` or probes the filesystem.
#[derive(Debug, Clone)]
pub struct PreviewCache {
    pub graph_preview: Option<GraphPreview>,
    pub budget: BudgetSummary,
    pub breakdown: CategoryBreakdown,
    pub gateway_savings: GatewaySavingsPreview,
    pub member_folders: Vec<(PathBuf, MemberFolderKind)>,
    pub inspected_component_deps: usize,
    pub revision: u64,
}

impl Default for PreviewCache {
    fn default() -> Self {
        Self {
            graph_preview: None,
            budget: summarize_budget(&[], Some(DEFAULT_CONTEXT_LIMIT)),
            breakdown: CategoryBreakdown::default(),
            gateway_savings: GatewaySavingsPreview::default(),
            member_folders: Vec::new(),
            inspected_component_deps: 0,
            revision: 0,
        }
    }
}

/// Derived sync status and scoped disk conflict sets cached on each `ProjectEntry`.
#[derive(Debug, Clone, Default)]
pub struct SyncStateCache {
    pub component_sync_states: BTreeMap<String, ComponentSyncState>,
    pub disk_conflicts: BTreeSet<(PathBuf, String)>,
    pub present_disk_paths: BTreeSet<String>,
}

#[derive(Debug, Clone)]
pub struct ProjectEntry {
    pub name: String,
    pub pinned: bool,
    pub primary_folder: String,
    pub member_folders: Vec<String>,
    pub scope_glob: String,
    pub injection_mode: InjectionMode,
    pub injection_strategy: InjectionStrategy,
    pub target_platform: PlatformTarget,
    pub selected_ids: BTreeSet<String>,
    pub budget_limit: usize,
    pub overlay_hashes: BTreeMap<String, BTreeMap<String, String>>,
    pub cached_lockfile: Option<ProjectLockfile>,
    pub cached_disk_conflicts: BTreeSet<String>,
    pub sync_state_cache: SyncStateCache,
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
            injection_strategy: InjectionStrategy::ManagedCopy,
            target_platform: PlatformTarget::Antigravity,
            selected_ids: BTreeSet::new(),
            budget_limit: DEFAULT_CONTEXT_LIMIT,
            overlay_hashes: BTreeMap::new(),
            cached_lockfile: None,
            cached_disk_conflicts: BTreeSet::new(),
            sync_state_cache: SyncStateCache::default(),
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
            injection_strategy: p.injection_strategy,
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
            sync_state_cache: SyncStateCache::default(),
            cached_inventory: ProjectInventory::default(),
            last_report: None,
            last_multi_report: None,
        };
        entry.refresh_disk_sync_cache();
        entry
    }

    /// Reloads `.plugin-agent/lock.json` and detects any locally modified emitted files
    /// or missing/drifted owned config keys on disk across primary and external member folders.
    pub fn refresh_disk_sync_cache(&mut self) {
        let primary_path = config::expand_tilde(self.primary_folder.trim());
        let member_paths: Vec<PathBuf> = self
            .member_folders
            .iter()
            .map(|m| config::expand_tilde(m.trim()))
            .collect();
        let mut roots = vec![(primary_path.clone(), true)];
        for (_, kind) in classify_member_folders(&primary_path, &member_paths) {
            if let MemberFolderKind::ExternalTarget { root, .. } = kind
                && !roots.iter().any(|(r, _)| r == &root)
            {
                roots.push((root, false));
            }
        }

        self.cached_lockfile = load_lockfile(&primary_path).ok();
        self.cached_disk_conflicts.clear();
        self.sync_state_cache.disk_conflicts.clear();
        self.sync_state_cache.present_disk_paths.clear();

        match self.injection_mode {
            InjectionMode::TeamCommitted => {
                for (root, is_primary) in &roots {
                    let lockfile = if *is_primary {
                        self.cached_lockfile.as_ref().cloned()
                    } else {
                        load_lockfile(root).ok()
                    };
                    let Some(lockfile) = lockfile else {
                        continue;
                    };
                    for entry in lockfile.entries.values() {
                        for (rel_path, expected_hash) in &entry.emitted_files {
                            let full = root.join(rel_path);
                            if full.exists() {
                                if *is_primary {
                                    self.sync_state_cache
                                        .present_disk_paths
                                        .insert(rel_path.clone());
                                }
                                if let Ok(bytes) = fs::read(&full)
                                    && sha256_hex(&bytes) != *expected_hash
                                {
                                    self.sync_state_cache
                                        .disk_conflicts
                                        .insert((root.clone(), rel_path.clone()));
                                    if *is_primary {
                                        self.cached_disk_conflicts.insert(rel_path.clone());
                                    }
                                }
                            }
                        }
                        for (rel_path, owned_keys) in &entry.owned_config_keys {
                            if *is_primary && root.join(rel_path).exists() {
                                self.sync_state_cache
                                    .present_disk_paths
                                    .insert(rel_path.clone());
                            }
                            let mut local_conflicts = BTreeSet::new();
                            check_owned_config_keys_drift(
                                root,
                                rel_path,
                                owned_keys,
                                &mut local_conflicts,
                            );
                            for c in local_conflicts {
                                self.sync_state_cache
                                    .disk_conflicts
                                    .insert((root.clone(), c.clone()));
                                if *is_primary {
                                    self.cached_disk_conflicts.insert(c);
                                }
                            }
                        }
                    }
                }
            }
            InjectionMode::LocalOverlay => {
                for (root, is_primary) in &roots {
                    let target_key = root.to_string_lossy().into_owned();
                    let Some(hashes) = self.overlay_hashes.get(&target_key) else {
                        continue;
                    };
                    let mut grouped_keys: BTreeMap<String, Vec<OwnedKeyEntry>> = BTreeMap::new();
                    for (raw_key, expected_hash) in hashes {
                        let decoded =
                            decode_overlay_config_key(raw_key).or_else(|| raw_key.split_once('#'));
                        if let Some((config_rel, key_path)) = decoded {
                            if *is_primary && root.join(config_rel).exists() {
                                self.sync_state_cache
                                    .present_disk_paths
                                    .insert(config_rel.to_string());
                            }
                            grouped_keys
                                .entry(config_rel.to_string())
                                .or_default()
                                .push(OwnedKeyEntry {
                                    key_path: key_path.to_string(),
                                    value_hash: expected_hash.clone(),
                                });
                        } else {
                            let full = root.join(raw_key);
                            if full.exists() {
                                if *is_primary {
                                    self.sync_state_cache
                                        .present_disk_paths
                                        .insert(raw_key.clone());
                                }
                                if let Ok(bytes) = fs::read(&full)
                                    && sha256_hex(&bytes) != *expected_hash
                                {
                                    self.sync_state_cache
                                        .disk_conflicts
                                        .insert((root.clone(), raw_key.clone()));
                                    if *is_primary {
                                        self.cached_disk_conflicts.insert(raw_key.clone());
                                    }
                                }
                            }
                        }
                    }
                    for (config_rel, owned_keys) in grouped_keys {
                        let mut local_conflicts = BTreeSet::new();
                        check_owned_config_keys_drift(
                            root,
                            &config_rel,
                            &owned_keys,
                            &mut local_conflicts,
                        );
                        for c in local_conflicts {
                            self.sync_state_cache
                                .disk_conflicts
                                .insert((root.clone(), c.clone()));
                            if *is_primary {
                                self.cached_disk_conflicts.insert(c);
                            }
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
            injection_strategy: self.injection_strategy,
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
    ToggleRightSidebar,
    ToggleRightSidebarExpanded,
    ToggleSidebarFilter,
    SidebarFilterChanged(String),
    ToggleProjectExpand(usize),
    ToggleProjectShowMore(usize),
    OpenProjectSidebarItem {
        project_idx: usize,
        target: InspectedTarget,
    },
    TogglePinnedSection,
    ToggleProjectsSection,
    ToggleSourcesSection,
    HoverProject(Option<usize>),
    OpenProjectContextMenu(usize),
    OpenWorkspaceMenu,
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
    DetachStandaloneSkill {
        id: String,
        source_id: String,
    },
    RemoveStandaloneSkill {
        id: String,
        source_id: String,
    },
    SourcePathChanged(String),
    ReloadSource,
    SourcesReloaded {
        generation: u64,
        outcome: SourceReloadOutcome,
    },
    FetchGitSource(String),
    GitSourceFetched {
        source_id: String,
        generation: u64,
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
    InspectFilePath(PathBuf),
    RightSearchChanged(String),
    SubmitRightSearch,
    BackToRightHome,
    PickOpenFileNative,
    OpenFilePicked(Option<String>),
    ToggleEditMode,
    EditorAction(text_editor::Action),
    SaveInspectedFile,
    OverwriteExternalChange,
    ReloadInspectedFileFromDisk,
    RevertInspectedFile,
    ConfirmPendingSaveAndContinue,
    ConfirmPendingDiscardAndContinue,
    CancelPendingNav,
    OpenContainingFolder(PathBuf),
    CloseInspector,
    CopyComponentId(String),
    RequestToggleComponent(String),
    RequestStageGroup(String),
    ConfirmStageGroup(String),
    StageRecommendedDependencies,
    DismissDependencyRecommendations,
    ToggleNamespaceCollidingSlugs,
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

    // Global Settings & Per-Project Settings
    SettingsSearchChanged(String),
    SetDefaultMode(InjectionMode),
    SetDefaultPlatform(PlatformTarget),
    ToggleRightSidebarDefault,
    ToggleRightSidebarExpandedDefault,
    ToggleValidateSkillOnSave,
    ToggleAllowSidebarFileEdits,
    ToggleTier1Prompt,
    ToggleIncludeTier3,
    ToggleDefaultMcpGateway,
    ToggleProjectMcpGateway(usize),
    SetConflictPolicyAsk(bool),
    BudgetLimitChanged(String),
    ProjectBudgetLimitChanged(usize, String),
    OpenConfigFolder,
    OpenCacheFolder,
    OpenStandaloneSkillsFolder,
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
    pub create_tab: CreateProjectTab,
    pub draft_folder_input: String,
    pub draft_folders: Vec<String>,

    // Member folder fallback inline input
    pub member_input: String,

    // Settings
    pub settings_search: String,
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
                Vec::new(),
            )
        };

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
            nav_back: Vec::new(),
            nav_forward: Vec::new(),
            overlay: OverlayModal::None,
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
            create_tab: CreateProjectTab::LocalMachine,
            draft_folder_input: String::new(),
            draft_folders: Vec::new(),
            member_input: String::new(),
            settings_search: String::new(),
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
    /// Strictly in-memory (zero filesystem syscalls); relies on `refresh_disk_sync_cache()`.
    #[cfg(test)]
    pub fn component_sync_state(
        &self,
        project: &ProjectEntry,
        source_id: &str,
        comp_id: &str,
        kind: Option<ComponentKind>,
    ) -> ComponentSyncState {
        let colliding = if self.namespace_colliding_slugs {
            self.active_cross_source_collisions()
                .into_iter()
                .map(|c| (c.kind, c.slug))
                .collect()
        } else {
            BTreeSet::new()
        };
        self.component_sync_state_with_collisions(project, source_id, comp_id, kind, &colliding)
    }

    fn component_sync_state_with_collisions(
        &self,
        project: &ProjectEntry,
        source_id: &str,
        comp_id: &str,
        kind: Option<ComponentKind>,
        colliding_pairs: &BTreeSet<(ComponentKind, String)>,
    ) -> ComponentSyncState {
        if !is_component_selected(project, source_id, comp_id) {
            return ComponentSyncState::NotSelected;
        }

        let is_gateway_skill = project.injection_strategy == InjectionStrategy::McpGateway
            && kind == Some(ComponentKind::Skill);
        let is_colliding =
            kind.is_some_and(|k| colliding_pairs.contains(&(k, comp_id.to_string())));
        let effective_slug = if self.namespace_colliding_slugs && !is_gateway_skill {
            resolve_effective_slug(
                source_id,
                comp_id,
                is_colliding,
                SlugCollisionStrategy::PrefixWithSourceId,
            )
        } else {
            comp_id.to_string()
        };

        let primary_path = config::expand_tilde(project.primary_folder.trim());
        let adapter = adapter_for(project.target_platform);
        let expected_config_rel = if is_gateway_skill {
            adapter
                .config_target_for(&primary_path, ComponentKind::McpServer)
                .map(|(p, _)| p.to_string_lossy().replace('\\', "/"))
        } else {
            kind.and_then(|k| adapter.config_target_for(&primary_path, k))
                .map(|(p, _)| p.to_string_lossy().replace('\\', "/"))
        };
        let expected_rel = if is_gateway_skill {
            None
        } else {
            kind.and_then(|k| adapter.target_path_for(Path::new(""), k, &effective_slug))
                .map(|p| p.to_string_lossy().replace('\\', "/"))
        };

        if let Some(multi) = &project.last_multi_report
            && let Some(rel) = expected_rel.as_deref().or(expected_config_rel.as_deref())
        {
            let is_config_patch = expected_rel.is_none() && expected_config_rel.is_some();
            let key_prefix = format!("{rel}#");
            let match_key = |path: &str| {
                if is_gateway_skill {
                    path.starts_with(key_prefix.as_str()) && path.contains(MCP_GATEWAY_SERVER_ID)
                } else {
                    path == rel || (is_config_patch && path.starts_with(key_prefix.as_str()))
                }
            };
            let mut saw_conflict = false;
            let mut saw_staged = false;
            let mut saw_synced = false;
            for target in &multi.targets {
                if target.report.skipped_conflicts.iter().any(|p| match_key(p)) {
                    saw_conflict = true;
                }
                for change in &target.report.plan.changes {
                    if !match_key(&change.relative_path) {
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
            if project.cached_disk_conflicts.iter().any(|c| {
                if is_gateway_skill {
                    c.starts_with(key_prefix.as_str()) && c.contains(MCP_GATEWAY_SERVER_ID)
                } else {
                    c == rel || c.starts_with(key_prefix.as_str())
                }
            }) {
                return ComponentSyncState::Conflict;
            }
        }

        match project.injection_mode {
            InjectionMode::TeamCommitted => {
                if let Some(lockfile) = &project.cached_lockfile {
                    for entry in lockfile.entries.values() {
                        let matches_entry = if is_gateway_skill {
                            entry.component_id == MCP_GATEWAY_SERVER_ID
                        } else {
                            entry.component_id == effective_slug && entry.source_id == source_id
                        };
                        if !matches_entry {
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
                                return if project.sync_state_cache.present_disk_paths.contains(rel)
                                {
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
                                .all(|k| project.sync_state_cache.present_disk_paths.contains(k));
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
                    && project.sync_state_cache.present_disk_paths.contains(rel)
                {
                    return ComponentSyncState::Synced;
                }
                if let Some(rel) = expected_config_rel.as_deref() {
                    let has_overlay_key =
                        project.overlay_hashes.get(&target_key).is_some_and(|m| {
                            m.keys().any(|raw| {
                                if raw == rel && !is_gateway_skill {
                                    return true;
                                }
                                decode_overlay_config_key(raw)
                                    .or_else(|| raw.split_once('#'))
                                    .is_some_and(|(r, kp)| {
                                        r == rel
                                            && (!is_gateway_skill
                                                || kp.contains(MCP_GATEWAY_SERVER_ID))
                                    })
                            })
                        });
                    if has_overlay_key && project.sync_state_cache.present_disk_paths.contains(rel)
                    {
                        return ComponentSyncState::Synced;
                    }
                }
                ComponentSyncState::Staged
            }
        }
    }

    /// Zero-I/O cached lookup for `views.rs`.
    pub fn cached_component_sync_state(
        &self,
        project: &ProjectEntry,
        source_id: &str,
        comp_id: &str,
    ) -> ComponentSyncState {
        if !is_component_selected(project, source_id, comp_id) {
            return ComponentSyncState::NotSelected;
        }
        let key = make_selection_key(source_id, comp_id);
        project
            .sync_state_cache
            .component_sync_states
            .get(&key)
            .copied()
            .unwrap_or(ComponentSyncState::Staged)
    }

    /// Zero-I/O staged/conflict counts from `SyncStateCache` for `views.rs`.
    pub fn cached_project_staged_and_conflict_counts(
        &self,
        project: &ProjectEntry,
    ) -> (usize, usize) {
        let mut staged = 0usize;
        let mut conflicts = 0usize;
        for state in project.sync_state_cache.component_sync_states.values() {
            match state {
                ComponentSyncState::Staged => staged += 1,
                ComponentSyncState::Conflict => conflicts += 1,
                ComponentSyncState::Synced | ComponentSyncState::NotSelected => {}
            }
        }
        if project.sync_state_cache.component_sync_states.is_empty()
            && !project.selected_ids.is_empty()
        {
            return self.project_staged_and_conflict_counts(project);
        }
        (staged, conflicts)
    }

    /// Counts how many selected components in `project` are still `Staged` or `Conflict`.
    pub fn project_staged_and_conflict_counts(&self, project: &ProjectEntry) -> (usize, usize) {
        let mut staged = 0usize;
        let mut conflicts = 0usize;
        let colliding = if self.namespace_colliding_slugs {
            self.active_cross_source_collisions()
                .into_iter()
                .map(|c| (c.kind, c.slug))
                .collect()
        } else {
            BTreeSet::new()
        };
        for id in &project.selected_ids {
            let resolved = self.resolve_component(id);
            let (source_id, comp_id, kind) = if let Some((_, _, _, c)) = resolved {
                (c.source_id.as_str(), c.id.as_str(), Some(c.kind))
            } else if let Some((src, cid)) = id.split_once("::") {
                (src, cid, None)
            } else {
                ("", id.as_str(), None)
            };
            match self
                .component_sync_state_with_collisions(project, source_id, comp_id, kind, &colliding)
            {
                ComponentSyncState::Staged => staged += 1,
                ComponentSyncState::Conflict => conflicts += 1,
                ComponentSyncState::Synced | ComponentSyncState::NotSelected => {}
            }
        }
        (staged, conflicts)
    }

    /// Recomputes `preview_cache` and active project `sync_state_cache.component_sync_states`
    /// so Iced's `view()` performs zero filesystem I/O.
    pub fn refresh_derived_caches(&mut self) {
        let member_folders = if let Some(project) = self.active_project() {
            let primary_path = config::expand_tilde(project.primary_folder.trim());
            let member_paths: Vec<PathBuf> = project
                .member_folders
                .iter()
                .map(|m| config::expand_tilde(m.trim()))
                .collect();
            classify_member_folders(&primary_path, &member_paths)
        } else {
            Vec::new()
        };
        let (graph_preview, budget, breakdown) = self.compute_preview();
        let gateway_savings = self.active_gateway_savings_preview();
        let inspected_component_deps = self.compute_inspected_component_deps();

        self.preview_cache = PreviewCache {
            graph_preview,
            budget,
            breakdown,
            gateway_savings,
            member_folders,
            inspected_component_deps,
            revision: self.preview_cache.revision.wrapping_add(1),
        };

        if let Some(project_snapshot) = self.active_project().cloned() {
            let colliding = if self.namespace_colliding_slugs {
                self.active_cross_source_collisions()
                    .into_iter()
                    .map(|c| (c.kind, c.slug))
                    .collect()
            } else {
                BTreeSet::new()
            };
            let mut states = BTreeMap::new();
            for id in &project_snapshot.selected_ids {
                let resolved = self.resolve_component(id);
                let (source_id, comp_id, kind) = if let Some((_, _, _, c)) = resolved {
                    (c.source_id.as_str(), c.id.as_str(), Some(c.kind))
                } else if let Some((src, cid)) = id.split_once("::") {
                    (src, cid, None)
                } else {
                    ("", id.as_str(), None)
                };
                let state = self.component_sync_state_with_collisions(
                    &project_snapshot,
                    source_id,
                    comp_id,
                    kind,
                    &colliding,
                );
                states.insert(make_selection_key(source_id, comp_id), state);
            }
            if let Some(p) = self.active_project_mut() {
                p.sync_state_cache.component_sync_states = states;
            }
        }
    }

    fn compute_inspected_component_deps(&self) -> usize {
        let Some(InspectedTarget::Catalog(key)) = &self.inspected_id else {
            return 0;
        };
        let Some((_, _, idx, comp)) = self.resolve_component(key) else {
            return 0;
        };
        if comp.kind != ComponentKind::Skill {
            return 0;
        }
        let graph = idx.to_skill_graph();
        graph
            .preview_selection(std::slice::from_ref(&comp.id))
            .map(|p| p.transitive_additions.len())
            .unwrap_or(0)
    }

    fn refresh_inspected_deps_cache(&mut self) {
        self.preview_cache.inspected_component_deps = self.compute_inspected_component_deps();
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
        let use_gateway = project.injection_strategy == InjectionStrategy::McpGateway;
        let mut desired = Vec::new();
        for key in &target_keys {
            let Some((_, _, _, comp)) = self.resolve_component(key) else {
                continue;
            };
            if use_gateway && comp.kind == ComponentKind::Skill {
                continue;
            }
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
        if idx == self.active_project_idx {
            self.refresh_derived_caches();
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

    /// Groups multi-component plugins (by `plugin_id` when declared, else folder category)
    /// for structured large-pack browsing and guarded staging.
    pub fn multi_component_plugins(&self) -> Vec<(String, Vec<&DiscoveredComponent>)> {
        let mut groups: BTreeMap<String, Vec<&DiscoveredComponent>> = BTreeMap::new();
        for comp in self.filtered_components() {
            let label = infer_component_group_label(comp);
            let group_key = make_selection_key(&comp.source_id, &label);
            groups.entry(group_key).or_default().push(comp);
        }
        groups
            .into_iter()
            .filter(|(_, items)| items.len() > 1)
            .collect()
    }

    /// Detects cross-source `(kind, slug)` collisions among the active project's selected components.
    pub fn active_cross_source_collisions(&self) -> Vec<CrossSourceSlugCollision> {
        let Some(project) = self.active_project() else {
            return Vec::new();
        };
        let (_, target_keys) = self.resolve_selected_with_deps(project);
        let mut entries = Vec::new();
        for key in &target_keys {
            if let Some((src, _, _, comp)) = self.resolve_component(key) {
                entries.push((src.id.clone(), comp.kind, comp.id.clone()));
            }
        }
        detect_cross_source_slug_collisions(&entries)
    }

    /// Builds a dry-run preview before staging all compatible components in a group.
    pub fn compute_group_stage_preview(&self, group_key: &str) -> Option<GroupStagePreview> {
        let project = self.active_project()?;
        let adapter = adapter_for(project.target_platform);
        let (_, items) = self
            .multi_component_plugins()
            .into_iter()
            .find(|(k, _)| k == group_key)?;
        let label = group_key
            .split_once("::")
            .map(|(_, l)| l.to_string())
            .unwrap_or_else(|| group_key.to_string());

        let (_, current_budget, _) = self.compute_preview();
        let current_tokens = current_budget.total_active_tokens;

        let mut simulated_entries: Vec<(String, ComponentKind, String)> = Vec::new();
        for existing in &project.selected_ids {
            if let Some((src, _, _, comp)) = self.resolve_component(existing) {
                simulated_entries.push((src.id.clone(), comp.kind, comp.id.clone()));
            }
        }

        let mut candidate_keys = Vec::new();
        let mut skipped_unsupported = Vec::new();
        let mut tier1_or_higher_ids = Vec::new();
        let mut incremental_tokens = 0usize;

        for comp in items {
            let key = make_selection_key(&comp.source_id, &comp.id);
            let already =
                project.selected_ids.contains(&key) || project.selected_ids.contains(&comp.id);
            if already {
                continue;
            }
            if adapter.unsupported_reason(comp.kind).is_some() {
                skipped_unsupported.push(comp.id.clone());
                continue;
            }
            if comp.risk_tier != RiskTier::Tier0Declarative {
                tier1_or_higher_ids.push(comp.id.clone());
            }
            incremental_tokens += comp.estimated_tokens;
            simulated_entries.push((comp.source_id.clone(), comp.kind, comp.id.clone()));
            candidate_keys.push(key);
        }

        let collision_ids: Vec<String> = detect_cross_source_slug_collisions(&simulated_entries)
            .into_iter()
            .map(|c| c.slug)
            .collect();
        let projected_total_tokens = current_tokens + incremental_tokens;
        let budget_limit = project.budget_limit;
        let over_budget = projected_total_tokens > budget_limit;

        Some(GroupStagePreview {
            group_key: group_key.to_string(),
            label,
            candidate_keys,
            skipped_unsupported,
            tier1_or_higher_ids,
            collision_ids,
            incremental_tokens,
            projected_total_tokens,
            budget_limit,
            over_budget,
        })
    }

    /// Computes missing transitive skill dependencies and incremental token cost for `key`.
    pub fn compute_dependency_recommendations(
        &self,
        key: &str,
    ) -> Option<DependencyRecommendation> {
        let project = self.active_project()?;
        let (src, _, idx, comp) = self.resolve_component(key)?;
        if comp.kind != ComponentKind::Skill {
            return None;
        }
        let graph = idx.to_skill_graph();
        let gp = graph
            .preview_selection(std::slice::from_ref(&comp.id))
            .ok()?;
        let mut missing_deps = Vec::new();
        let mut incremental_tokens = 0usize;
        for dep_id in &gp.transitive_additions {
            let dep_key = make_selection_key(&src.id, dep_id);
            let already =
                project.selected_ids.contains(&dep_key) || project.selected_ids.contains(dep_id);
            if already {
                continue;
            }
            if let Some(dep_comp) = idx
                .components
                .iter()
                .find(|c| c.kind == ComponentKind::Skill && &c.id == dep_id)
            {
                incremental_tokens += dep_comp.estimated_tokens;
                missing_deps.push((dep_key, dep_comp.id.clone(), dep_comp.estimated_tokens));
            }
        }
        if missing_deps.is_empty() {
            return None;
        }
        let (_, current_budget, _) = self.compute_preview();
        let projected_total_tokens = current_budget.total_active_tokens + incremental_tokens;
        let budget_limit = project.budget_limit;
        Some(DependencyRecommendation {
            root_key: key.to_string(),
            root_id: comp.id.clone(),
            missing_deps,
            incremental_tokens,
            projected_total_tokens,
            budget_limit,
            over_budget: projected_total_tokens > budget_limit,
        })
    }

    pub fn standalone_skills_dir(&self) -> Option<PathBuf> {
        self.config_path
            .as_deref()
            .and_then(Path::parent)
            .filter(|p| !p.as_os_str().is_empty())
            .map(|dir| dir.join("standalone-skills"))
    }

    pub fn effective_cache_root(&self) -> Option<PathBuf> {
        self.cache_root
            .clone()
            .or_else(|| xdg_sources_cache_dir().ok())
    }

    /// Saves a catalog component as a standalone skill entry.
    /// Defaults to `ComponentOrigin::PinnedUpstream`; when `detach` is true, copies the
    /// component file(s) locally and records `ComponentOrigin::DetachedLocal`.
    pub fn save_standalone_skill(&mut self, key: &str, detach: bool) {
        let Some((src_id, comp_id, comp_kind, plugin_id, commit_sha, src_path)) =
            self.resolve_component(key).map(|(_, root, idx, comp)| {
                (
                    comp.source_id.clone(),
                    comp.id.clone(),
                    comp.kind,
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
            let is_single_normal = |seg: &str| {
                let mut comps = Path::new(seg).components();
                matches!(comps.next(), Some(Component::Normal(_))) && comps.next().is_none()
            };
            if !is_single_normal(&src_id) || !is_single_normal(&comp_id) {
                self.set_status(
                    format!("Refusing to detach unsafe identifier '{src_id}::{comp_id}'."),
                    true,
                );
                return;
            }
            let copy_src = if comp_kind == ComponentKind::Skill
                && src_path.is_file()
                && src_path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.eq_ignore_ascii_case("SKILL.md"))
            {
                src_path.parent().unwrap_or(src_path.as_path())
            } else {
                src_path.as_path()
            };
            let dest_dir = base_dir.join(&src_id).join(&comp_id);
            match copy_component_detached(copy_src, &dest_dir) {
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
    pub fn detach_standalone_skill(&mut self, id: &str, source_id: &str) {
        let Some(idx) = self
            .standalone_skills
            .iter()
            .position(|r| r.id == id && r.source_id == source_id)
        else {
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
        let use_gateway = project.injection_strategy == InjectionStrategy::McpGateway;
        let mut gateway_skill_count = 0usize;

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
                        if use_gateway {
                            gateway_skill_count += 1;
                            continue;
                        }
                        estimates.push(rep.estimate);
                        active
                    }
                    Err(_) => {
                        if use_gateway {
                            gateway_skill_count += 1;
                            continue;
                        }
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

        if use_gateway && gateway_skill_count > 0 {
            extra_tier2_tokens += MCP_GATEWAY_FIXED_OVERHEAD_TOKENS;
            breakdown.mcp_tokens += MCP_GATEWAY_FIXED_OVERHEAD_TOKENS;
            breakdown.mcp_items.push((
                String::from("plugin-agent-gateway (MCP Gateway)"),
                MCP_GATEWAY_FIXED_OVERHEAD_TOKENS,
            ));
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

    /// Estimates Copy-vs-MCP-Gateway token footprint across the active project's
    /// resolved selected skills (including Tier 3 references when enabled).
    pub fn active_gateway_savings_preview(&self) -> GatewaySavingsPreview {
        let Some(project) = self.active_project() else {
            return GatewaySavingsPreview::default();
        };
        if project.selected_ids.is_empty() || self.source_indices.is_empty() {
            return GatewaySavingsPreview::default();
        }
        let (_, resolved_keys) = self.resolve_selected_with_deps(project);
        let mut seen = BTreeSet::new();
        let mut skill_tokens = 0usize;
        let mut skill_count = 0usize;

        for key in &resolved_keys {
            if !seen.insert(key.clone()) {
                continue;
            }
            let Some((_, src_root, _, comp)) = self.resolve_component(key) else {
                continue;
            };
            if comp.kind != ComponentKind::Skill {
                continue;
            }
            skill_count += 1;
            let full_path = src_root.join(&comp.relative_path);
            let tok = match estimate_skill_dir_tokens(&full_path) {
                Ok(rep) => {
                    rep.estimate.total_tokens
                        + if self.include_tier3 {
                            rep.estimate.tier3_references_tokens
                        } else {
                            0
                        }
                }
                Err(_) => estimate_text_tokens(&comp.description),
            };
            skill_tokens += tok;
        }

        estimate_gateway_savings(skill_tokens, skill_count)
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
            self.set_status("Select at least one skill/rule in Plugins first.", true);
            return;
        }
        if !project.selected_ids.is_empty() && self.source_indices.is_empty() {
            self.set_status("Load a valid source directory before syncing.", true);
            return;
        }

        let adapter = adapter_for(project.target_platform);
        let (_, target_keys) = self.resolve_selected_with_deps(&project);
        let target_mode = project.injection_mode;

        let cross_collisions = self.active_cross_source_collisions();
        if !cross_collisions.is_empty() && !self.namespace_colliding_slugs {
            let summary: Vec<String> = cross_collisions.iter().map(|c| c.message.clone()).collect();
            self.set_status(
                format!(
                    "Cross-source slug collision — enable prefix namespacing or resolve: {}",
                    summary.join("; ")
                ),
                true,
            );
            return;
        }
        let colliding_pairs: BTreeSet<(ComponentKind, String)> = cross_collisions
            .iter()
            .map(|c| (c.kind, c.slug.clone()))
            .collect();
        let strategy = if self.namespace_colliding_slugs {
            SlugCollisionStrategy::PrefixWithSourceId
        } else {
            SlugCollisionStrategy::FailOnCollision
        };

        let mut desired = Vec::new();
        let mut desired_patches = Vec::new();
        let mut gateway_roots: BTreeSet<PathBuf> = BTreeSet::new();
        let use_gateway = project.injection_strategy == InjectionStrategy::McpGateway;
        let mut upstreams_map: BTreeMap<String, UpstreamSpec> = BTreeMap::new();
        let mut selections = Vec::new();

        for key in &target_keys {
            let Some((src, src_root, idx, comp)) = self.resolve_component(key) else {
                continue;
            };
            if let Some(reason) = adapter.unsupported_reason(comp.kind) {
                self.set_status(
                    format!(
                        "Cannot sync: '{}' ({:?}) is unsupported on {}: {reason}",
                        comp.id,
                        comp.kind,
                        project.target_platform.as_str()
                    ),
                    true,
                );
                return;
            }
            let is_colliding = colliding_pairs.contains(&(comp.kind, comp.id.clone()));
            let effective_slug = resolve_effective_slug(&src.id, &comp.id, is_colliding, strategy);
            let mut effective_comp = comp.clone();
            effective_comp.id = effective_slug.clone();
            let full_src = src_root.join(&comp.relative_path);
            if use_gateway && comp.kind == ComponentKind::Skill {
                gateway_roots.insert(src_root.to_path_buf());
            } else if adapter
                .config_target_for(&primary_path, comp.kind)
                .is_some()
            {
                match collect_component_config_patch(
                    adapter.as_ref(),
                    &primary_path,
                    &effective_comp,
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
                        self.set_status(
                            format!("Failed collecting '{}': {err}", effective_slug),
                            true,
                        );
                        return;
                    }
                }
            } else {
                let include_scripts = is_component_selected(&project, &comp.source_id, &comp.id);
                let emitted = match collect_component_emitted_files(
                    adapter.as_ref(),
                    comp.kind,
                    &effective_slug,
                    &full_src,
                    include_scripts,
                ) {
                    Ok(files) => files,
                    Err(err) => {
                        self.set_status(
                            format!("Failed collecting '{}': {err}", effective_slug),
                            true,
                        );
                        return;
                    }
                };

                for (target_rel_path, content) in emitted {
                    desired.push(DesiredInjection {
                        component_id: effective_slug.clone(),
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
                    runner: None,
                    risk_tier: comp.risk_tier,
                    license: None,
                });
            selections.push(ComponentSelection {
                id: effective_slug,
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

        if use_gateway && !gateway_roots.is_empty() {
            let roots_vec: Vec<PathBuf> = gateway_roots.into_iter().collect();
            match build_mcp_gateway_config_patch(
                adapter.as_ref(),
                &primary_path,
                &roots_vec,
                target_mode,
                None,
            ) {
                Ok(gw_patch) => {
                    let collision = gw_patch.patches.iter().any(|p| {
                        desired_patches.iter().any(|existing| {
                            existing.target_rel_path == gw_patch.target_rel_path
                                && existing.patches.iter().any(|ep| ep.key_path == p.key_path)
                        })
                    });
                    if collision {
                        self.set_status(
                            format!(
                                "Cannot emit MCP gateway entry: duplicate key in `{}`",
                                gw_patch.target_rel_path
                            ),
                            true,
                        );
                        return;
                    }
                    desired_patches.push(gw_patch);
                }
                Err(err) => {
                    self.set_status(format!("Failed building MCP gateway config: {err}"), true);
                    return;
                }
            }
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
                        let active_target_keys: BTreeSet<String> = multi_report
                            .targets
                            .iter()
                            .map(|t| t.target_root.to_string_lossy().into_owned())
                            .collect();
                        p.overlay_hashes
                            .retain(|k, _| active_target_keys.contains(k));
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
                                    let display_key =
                                        format!("{}#{}", patch.target_rel_path, kp.key_path);
                                    let encoded_key = encode_overlay_config_key(
                                        &patch.target_rel_path,
                                        &kp.key_path,
                                    );
                                    if skipped_set.contains(display_key.as_str()) {
                                        if let Some(prev_hash) = prev_for_target.and_then(|m| {
                                            m.get(&encoded_key).or_else(|| m.get(&display_key))
                                        }) {
                                            next_hashes.insert(encoded_key, prev_hash.clone());
                                        }
                                        continue;
                                    }
                                    if let Ok(hash) =
                                        canonical_value_hash(patch.format, &kp.serialized_value)
                                    {
                                        next_hashes.insert(encoded_key, hash);
                                    }
                                }
                            }
                            if let Some(prev_map) = prev_for_target {
                                for (key, prev_hash) in prev_map {
                                    let is_skipped = match decode_overlay_config_key(key) {
                                        Some((rel, kp)) => {
                                            skipped_set.contains(format!("{rel}#{kp}").as_str())
                                        }
                                        None => skipped_set.contains(key.as_str()),
                                    };
                                    if is_skipped && !next_hashes.contains_key(key) {
                                        next_hashes.insert(key.clone(), prev_hash.clone());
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

                let (msg, is_error) = if dry_run {
                    if conflicts > 0 {
                        if self.conflict_ask {
                            (
                                format!(
                                    "Dry-run ({target_count} target(s)): {writes} write(s), {removals} removal(s), {conflicts} conflict(s) need review (Ask policy)"
                                ),
                                true,
                            )
                        } else {
                            (
                                format!(
                                    "Dry-run ({target_count} target(s)): {writes} write(s), {removals} removal(s), {conflicts} local edit(s) kept (Keep Local)"
                                ),
                                false,
                            )
                        }
                    } else {
                        (
                            format!(
                                "Dry-run ({target_count} target(s)): {writes} write(s), {removals} removal(s), {conflicts} conflict(s)"
                            ),
                            false,
                        )
                    }
                } else if conflicts > 0 {
                    if self.conflict_ask {
                        (
                            format!(
                                "Synced ({target_count} target(s)): {writes} written, {removals} removed, {overlays} local overlay, {conflicts} conflict(s) kept local — review in Diff & Sync"
                            ),
                            true,
                        )
                    } else {
                        (
                            format!(
                                "Synced ({target_count} target(s)): {writes} written, {removals} removed, {overlays} local overlay, {conflicts} local edit(s) kept per Keep Local policy"
                            ),
                            false,
                        )
                    }
                } else {
                    (
                        format!(
                            "Synced ({target_count} target(s)): {writes} written, {removals} removed, {overlays} local overlay, {conflicts} conflict(s)"
                        ),
                        false,
                    )
                };
                self.set_status(msg, is_error);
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
        let mut added = false;
        if let Some(p) = self.active_project_mut() {
            let removed_composite = p.selected_ids.remove(key);
            let removed_bare = bare_id.is_some_and(|b| p.selected_ids.remove(b));
            if !removed_composite && !removed_bare {
                p.selected_ids.insert(key.to_string());
                added = true;
            }
            p.last_report = None;
            p.last_multi_report = None;
        }
        if added {
            self.pending_dep_recommendations = self.compute_dependency_recommendations(key);
        } else if self
            .pending_dep_recommendations
            .as_ref()
            .is_some_and(|r| r.root_key == key)
        {
            self.pending_dep_recommendations = None;
        }
        if !self.inspected_file.as_ref().is_some_and(|f| f.dirty) {
            self.open_inspected_target(InspectedTarget::Catalog(key.to_string()));
        }
        self.refresh_active_project_inventory();
        self.persist();
    }

    pub fn sync_project_budget_input(&mut self) {
        if let Some(p) = self.active_project() {
            self.project_budget_input = p.budget_limit.to_string();
        }
    }

    pub fn guard_dirty_editor(&mut self, next: PendingInspectorNav) -> bool {
        if self.inspected_file.as_ref().is_some_and(|f| f.dirty) {
            self.pending_inspector_nav = Some(next);
            self.right_sidebar_open = true;
            true
        } else {
            false
        }
    }

    fn clear_inspector(&mut self) {
        self.inspected_id = None;
        self.inspected_file = None;
        self.pending_inspector_nav = None;
        self.preview_cache.inspected_component_deps = 0;
    }

    fn open_inspected_target(&mut self, target: InspectedTarget) {
        self.inspected_id = Some(target.clone());
        self.right_sidebar_open = true;
        self.pending_inspector_nav = None;
        self.load_inspected_file_for_target(&target);
        self.refresh_inspected_deps_cache();
    }

    fn switch_active_project_state(&mut self, idx: usize) {
        if idx >= self.projects.len() {
            return;
        }
        if self.active_project_idx != idx {
            self.inventory_folder_filter = None;
            self.pending_dep_recommendations = None;
            self.clear_inspector();
        }
        self.active_project_idx = idx;
        if let Some(p) = self.projects.get_mut(idx) {
            p.refresh_disk_sync_cache();
        }
        self.refresh_project_inventory(idx);
        self.sync_project_budget_input();
    }

    fn create_project_from_draft(&mut self) {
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
            entry.injection_strategy = self.default_strategy;
            entry.target_platform = self.default_platform;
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
            self.expanded_sidebar_projects
                .insert(self.active_project_idx);
            self.sync_project_budget_input();
            self.inventory_folder_filter = None;
            self.clear_inspector();
            self.refresh_active_project_inventory();
            self.view = MainView::ProjectOverview;
            self.set_status(format!("Created project '{name}'"), false);
            self.persist();
        }
        self.overlay = OverlayModal::None;
    }

    fn execute_pending_nav(&mut self, nav: PendingInspectorNav) {
        match nav {
            PendingInspectorNav::InspectTarget(target) => {
                self.open_inspected_target(target);
            }
            PendingInspectorNav::OpenProjectItem {
                project_idx,
                target,
            } => {
                self.switch_active_project_state(project_idx);
                self.expanded_sidebar_projects.insert(project_idx);
                self.open_inspected_target(target);
                self.persist();
            }
            PendingInspectorNav::BackToRightHome => {
                self.clear_inspector();
                self.right_sidebar_open = true;
            }
            PendingInspectorNav::CloseInspector => {
                self.clear_inspector();
            }
            PendingInspectorNav::CloseRightSidebar => {
                self.pending_inspector_nav = None;
                self.right_sidebar_open = false;
                self.persist();
            }
            PendingInspectorNav::SelectProject(idx) => {
                if idx < self.projects.len() {
                    self.switch_active_project_state(idx);
                    self.clear_inspector();
                    self.expanded_sidebar_projects.insert(idx);
                    self.navigate_to(MainView::ProjectOverview);
                    self.persist();
                }
            }
            PendingInspectorNav::SetActiveProject(idx) => {
                if idx < self.projects.len() {
                    self.switch_active_project_state(idx);
                    self.clear_inspector();
                    self.persist();
                }
            }
            PendingInspectorNav::QuickAddToProject(idx) => {
                if idx < self.projects.len() {
                    self.switch_active_project_state(idx);
                    self.clear_inspector();
                    self.navigate_to(MainView::PluginsCatalog);
                    self.persist();
                }
            }
            PendingInspectorNav::OpenProjectSub(idx, sub) => {
                if idx < self.projects.len() {
                    self.switch_active_project_state(idx);
                    self.clear_inspector();
                    self.navigate_to(sub);
                    if sub == MainView::DiffAndSync {
                        self.run_injection(true);
                    }
                    self.persist();
                }
            }
            PendingInspectorNav::OpenProjectSettings(idx) => {
                if idx < self.projects.len() {
                    self.switch_active_project_state(idx);
                    self.clear_inspector();
                    self.overlay = OverlayModal::Settings(SettingsSection::Project(idx));
                    self.persist();
                }
            }
            PendingInspectorNav::ConfirmCreateProject => {
                self.create_project_from_draft();
            }
            PendingInspectorNav::ConfirmDeleteProject(idx) => {
                self.delete_project_at(idx);
            }
            PendingInspectorNav::DisableSidebarFileEdits => {
                self.pending_inspector_nav = None;
                self.allow_sidebar_file_edits = false;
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
        }
    }

    fn delete_project_at(&mut self, idx: usize) {
        if idx < self.projects.len() {
            let removed = self.projects.remove(idx);
            self.expanded_sidebar_projects = self
                .expanded_sidebar_projects
                .iter()
                .filter_map(|&i| {
                    if i == idx {
                        None
                    } else if i > idx {
                        Some(i - 1)
                    } else {
                        Some(i)
                    }
                })
                .collect();
            self.expanded_sidebar_more = self
                .expanded_sidebar_more
                .iter()
                .filter_map(|&i| {
                    if i == idx {
                        None
                    } else if i > idx {
                        Some(i - 1)
                    } else {
                        Some(i)
                    }
                })
                .collect();
            if idx < self.active_project_idx {
                self.active_project_idx -= 1;
            } else if self.active_project_idx >= self.projects.len() && !self.projects.is_empty() {
                self.active_project_idx = self.projects.len() - 1;
            }
            self.pending_dep_recommendations = None;
            if self.projects.is_empty() {
                self.active_project_idx = 0;
                self.view = MainView::PluginsCatalog;
                self.refresh_derived_caches();
            } else {
                if let Some(p) = self.active_project_mut() {
                    p.refresh_disk_sync_cache();
                }
                self.refresh_active_project_inventory();
            }
            self.inventory_folder_filter = None;
            self.sync_project_budget_input();
            self.clear_inspector();
            self.set_status(
                format!(
                    "Removed '{}' from Cockpit (disk files untouched)",
                    removed.name
                ),
                false,
            );
        }
        self.overlay = OverlayModal::None;
        self.persist();
    }

    fn is_inside_git_cache(&self, canon_path: &Path) -> bool {
        if let Some(cache_root) = &self.cache_root
            && let Ok(canon_cache) = fs::canonicalize(cache_root)
            && canon_path.starts_with(&canon_cache)
        {
            return true;
        }
        if let Ok(xdg_cache) = xdg_sources_cache_dir()
            && let Ok(canon_xdg) = fs::canonicalize(&xdg_cache)
            && canon_path.starts_with(&canon_xdg)
        {
            return true;
        }
        for src in &self.sources {
            if src.provider == ProviderKind::Git
                && let Some(root) = self.source_roots.get(&src.id)
                && let Ok(canon_root) = fs::canonicalize(root)
                && canon_path.starts_with(&canon_root)
            {
                return true;
            }
        }
        false
    }

    pub fn authorize_file_edit(&self, path: &Path) -> (bool, Option<String>) {
        let meta = match fs::symlink_metadata(path) {
            Ok(m) => m,
            Err(err) => {
                return (
                    false,
                    Some(format!("Unable to inspect file metadata: {err}")),
                );
            }
        };
        if meta.file_type().is_symlink() || !meta.is_file() {
            return (
                false,
                Some(String::from(
                    "Symlinked or non-regular files cannot be edited in Cockpit",
                )),
            );
        }
        let canon_path = match fs::canonicalize(path) {
            Ok(p) => p,
            Err(err) => {
                return (
                    false,
                    Some(format!("Unable to resolve canonical file path: {err}")),
                );
            }
        };

        if self.is_inside_git_cache(&canon_path) {
            return (
                false,
                Some(String::from(
                    "Upstream Git cache is read-only — Stage to Project or Detach/Fork to edit",
                )),
            );
        }

        if !self.allow_sidebar_file_edits {
            return (
                false,
                Some(String::from("Editing disabled in Settings → Permissions")),
            );
        }

        if let Some(project) = self.active_project() {
            let primary = config::expand_tilde(project.primary_folder.trim());
            if let Ok(canon_primary) = fs::canonicalize(&primary)
                && canon_path.starts_with(&canon_primary)
            {
                return (true, None);
            }
            for m in &project.member_folders {
                let member = config::expand_tilde(m.trim());
                if let Ok(canon_member) = fs::canonicalize(&member)
                    && canon_path.starts_with(&canon_member)
                {
                    return (true, None);
                }
            }
        }

        if let Some(standalone_dir) = self.standalone_skills_dir()
            && let Ok(canon_standalone) = fs::canonicalize(&standalone_dir)
            && canon_path.starts_with(&canon_standalone)
        {
            return (true, None);
        }

        (
            false,
            Some(String::from(
                "Catalog source preview is read-only — Stage or Detach to edit locally",
            )),
        )
    }

    pub fn load_inspected_file_for_target(&mut self, target: &InspectedTarget) {
        let resolved: Option<(PathBuf, String, String)> = match target {
            InspectedTarget::Catalog(key) => {
                if let Some((src, root, _, comp)) = self.resolve_component(key) {
                    let raw = root.join(&comp.relative_path);
                    let file_path = if raw.is_dir() && raw.join("SKILL.md").exists() {
                        raw.join("SKILL.md")
                    } else {
                        raw
                    };
                    Some((
                        file_path,
                        comp.relative_path.to_string_lossy().into_owned(),
                        format!("Catalog · {}", src.id),
                    ))
                } else {
                    None
                }
            }
            InspectedTarget::Inventory {
                folder_root,
                relative_path,
            } => {
                let raw = folder_root.join(relative_path);
                let file_path = if raw.is_dir() && raw.join("SKILL.md").exists() {
                    raw.join("SKILL.md")
                } else {
                    raw
                };
                let source_label = self
                    .active_project()
                    .and_then(|p| {
                        p.cached_inventory
                            .components
                            .iter()
                            .find(|c| {
                                &c.folder_root == folder_root && &c.relative_path == relative_path
                            })
                            .map(|c| folder_attribution_label(&c.folder_role))
                    })
                    .unwrap_or_else(|| String::from("Project Disk"));
                Some((file_path, relative_path.clone(), source_label))
            }
            InspectedTarget::FilePath(path) => {
                let file_path = if path.is_dir() && path.join("SKILL.md").exists() {
                    path.join("SKILL.md")
                } else {
                    path.clone()
                };
                let display = self
                    .active_project()
                    .and_then(|p| {
                        let primary = config::expand_tilde(p.primary_folder.trim());
                        file_path
                            .strip_prefix(&primary)
                            .ok()
                            .map(|rel| rel.to_string_lossy().into_owned())
                    })
                    .unwrap_or_else(|| file_path.display().to_string());
                let source_label = if self
                    .standalone_skills_dir()
                    .is_some_and(|dir| file_path.starts_with(&dir))
                {
                    String::from("Detached Standalone")
                } else {
                    String::from("Workspace File")
                };
                Some((file_path, display, source_label))
            }
        };

        let Some((path, display_path, source_label)) = resolved else {
            self.inspected_file = None;
            return;
        };

        self.inspected_file =
            Some(self.read_inspected_file_state(path, display_path, source_label));
    }

    fn read_inspected_file_state(
        &self,
        path: PathBuf,
        display_path: String,
        source_label: String,
    ) -> InspectedFileState {
        let make_unavailable = |reason: String| InspectedFileState {
            path: path.clone(),
            display_path: display_path.clone(),
            source_label: source_label.clone(),
            editable: false,
            read_only_reason: Some(reason),
            content: text_editor::Content::new(),
            original_hash: String::new(),
            dirty: false,
            external_conflict: false,
            edit_mode: false,
            validation_error: None,
            is_skill_md: false,
            line_count: 0,
            token_count: 0,
        };

        let meta = match fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(err) => {
                return make_unavailable(format!("File preview unavailable: {err}"));
            }
        };
        if meta.file_type().is_symlink() || !meta.is_file() {
            return make_unavailable(String::from(
                "Symlinked or non-regular files cannot be edited in Cockpit",
            ));
        }
        if meta.len() > MAX_INSPECTED_FILE_BYTES {
            return make_unavailable(String::from(
                "File exceeds 512 KiB preview limit or is binary",
            ));
        }

        let bytes = match fs::read(&path) {
            Ok(b) => b,
            Err(err) => {
                return make_unavailable(format!("Failed reading file: {err}"));
            }
        };
        let Ok(text) = String::from_utf8(bytes.clone()) else {
            return make_unavailable(String::from(
                "File exceeds 512 KiB preview limit or is binary",
            ));
        };

        let (editable, read_only_reason) = self.authorize_file_edit(&path);
        let original_hash = sha256_hex(&bytes);
        let is_skill_md = path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.eq_ignore_ascii_case("SKILL.md"));
        let line_count = text.lines().count();
        let token_count = compute_inspected_tokens(&text, is_skill_md);
        let validation_error = if is_skill_md && self.validate_skill_on_save {
            parse_skill_markdown(&text).err().map(|e| e.to_string())
        } else {
            None
        };

        InspectedFileState {
            path,
            display_path,
            source_label,
            editable,
            read_only_reason,
            content: text_editor::Content::with_text(&text),
            original_hash,
            dirty: false,
            external_conflict: false,
            edit_mode: false,
            validation_error,
            is_skill_md,
            line_count,
            token_count,
        }
    }

    pub fn save_inspected_file(&mut self, force_overwrite: bool) -> bool {
        let Some((path, text, original_hash, is_skill_md, display_path)) =
            self.inspected_file.as_ref().map(|f| {
                (
                    f.path.clone(),
                    f.content.text(),
                    f.original_hash.clone(),
                    f.is_skill_md,
                    f.display_path.clone(),
                )
            })
        else {
            return false;
        };

        let (editable, reason) = self.authorize_file_edit(&path);
        if !editable {
            let msg = reason.unwrap_or_else(|| String::from("File is read-only"));
            if let Some(f) = self.inspected_file.as_mut() {
                f.editable = false;
                f.read_only_reason = Some(msg.clone());
                f.edit_mode = false;
            }
            self.set_status(msg, true);
            return false;
        }

        if is_skill_md
            && self.validate_skill_on_save
            && let Err(err) = parse_skill_markdown(&text)
        {
            let err_str = err.to_string();
            if let Some(f) = self.inspected_file.as_mut() {
                f.validation_error = Some(err_str.clone());
            }
            self.set_status(format!("Frontmatter validation failed: {err_str}"), true);
            return false;
        }

        match fs::read(&path) {
            Ok(disk_bytes) => {
                let disk_hash = sha256_hex(&disk_bytes);
                if disk_hash != original_hash && !force_overwrite {
                    if let Some(f) = self.inspected_file.as_mut() {
                        f.external_conflict = true;
                    }
                    self.set_status(
                        "File changed on disk since opened — reload or overwrite external change.",
                        true,
                    );
                    return false;
                }
            }
            Err(err) => {
                self.set_status(format!("Unable to verify file on disk: {err}"), true);
                return false;
            }
        }

        #[cfg(unix)]
        let orig_perms = fs::metadata(&path).ok().map(|m| m.permissions());

        let tmp_name = format!(
            "{}.{}.tmp",
            path.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| String::from("cockpit-edit")),
            std::process::id()
        );
        let tmp_path = path.with_file_name(tmp_name);
        if let Err(err) = fs::write(&tmp_path, text.as_bytes()) {
            let _ = fs::remove_file(&tmp_path);
            self.set_status(format!("Failed writing temp file: {err}"), true);
            return false;
        }
        #[cfg(unix)]
        if let Some(perms) = orig_perms {
            let _ = fs::set_permissions(&tmp_path, perms);
        }
        if let Err(err) = fs::rename(&tmp_path, &path) {
            let _ = fs::remove_file(&tmp_path);
            self.set_status(format!("Failed saving file atomically: {err}"), true);
            return false;
        }

        let new_hash = sha256_hex(text.as_bytes());
        if let Some(f) = self.inspected_file.as_mut() {
            f.original_hash = new_hash;
            f.dirty = false;
            f.external_conflict = false;
            f.validation_error = None;
            f.line_count = text.lines().count();
            f.token_count = compute_inspected_tokens(&text, is_skill_md);
        }

        self.invalidate_active_reports();
        if let Some(p) = self.active_project_mut() {
            p.refresh_disk_sync_cache();
        }
        self.refresh_active_project_inventory();
        self.set_status(format!("Saved {display_path}"), false);
        true
    }

    pub fn right_search_results(&self) -> Vec<RightSearchResult> {
        let q = self.right_search_query.trim().to_ascii_lowercase();
        if q.is_empty() {
            return Vec::new();
        }
        let mut results = Vec::new();
        let mut seen = BTreeSet::new();

        if let Some(project) = self.active_project() {
            for entry in &project.cached_inventory.components {
                if entry.id.to_ascii_lowercase().contains(&q)
                    || entry.relative_path.to_ascii_lowercase().contains(&q)
                {
                    let dedup = format!(
                        "inv::{}::{}",
                        entry.folder_root.display(),
                        entry.relative_path
                    );
                    if seen.insert(dedup) {
                        results.push(RightSearchResult {
                            label: entry.id.clone(),
                            subtitle: entry.relative_path.clone(),
                            badge: String::from("Project"),
                            target: InspectedTarget::Inventory {
                                folder_root: entry.folder_root.clone(),
                                relative_path: entry.relative_path.clone(),
                            },
                        });
                    }
                }
            }
        }

        for rec in &self.standalone_skills {
            if let Some(local) = &rec.local_path
                && (rec.id.to_ascii_lowercase().contains(&q)
                    || local.to_ascii_lowercase().contains(&q))
            {
                let p = PathBuf::from(local);
                let dedup = format!("file::{}", p.display());
                if seen.insert(dedup) {
                    results.push(RightSearchResult {
                        label: rec.id.clone(),
                        subtitle: local.clone(),
                        badge: String::from("Detached"),
                        target: InspectedTarget::FilePath(p),
                    });
                }
            }
        }

        for (src_id, idx) in &self.source_indices {
            for comp in &idx.components {
                if comp.id.to_ascii_lowercase().contains(&q)
                    || comp
                        .relative_path
                        .to_string_lossy()
                        .to_ascii_lowercase()
                        .contains(&q)
                    || comp.description.to_ascii_lowercase().contains(&q)
                {
                    let key = make_selection_key(src_id, &comp.id);
                    let dedup = format!("cat::{key}");
                    if seen.insert(dedup) {
                        results.push(RightSearchResult {
                            label: comp.id.clone(),
                            subtitle: format!(
                                "{src_id} · {}",
                                comp.relative_path.to_string_lossy()
                            ),
                            badge: String::from("Catalog"),
                            target: InspectedTarget::Catalog(key),
                        });
                    }
                }
                if results.len() >= 12 {
                    break;
                }
            }
            if results.len() >= 12 {
                break;
            }
        }

        results.truncate(12);
        results
    }

    fn is_authorized_right_search_path(&self, path: &Path) -> bool {
        let Ok(meta) = fs::symlink_metadata(path) else {
            return false;
        };
        if meta.file_type().is_symlink() {
            return false;
        }
        let target_path = if meta.is_dir() {
            let skill_md = path.join("SKILL.md");
            let Ok(skill_meta) = fs::symlink_metadata(&skill_md) else {
                return false;
            };
            if skill_meta.file_type().is_symlink() || !skill_meta.is_file() {
                return false;
            }
            skill_md
        } else if meta.is_file() {
            path.to_path_buf()
        } else {
            return false;
        };

        let Ok(canon_path) = fs::canonicalize(&target_path) else {
            return false;
        };
        if self.is_inside_git_cache(&canon_path) {
            return false;
        }

        if let Some(project) = self.active_project() {
            let primary = config::expand_tilde(project.primary_folder.trim());
            if let Ok(canon_primary) = fs::canonicalize(&primary)
                && canon_path.starts_with(&canon_primary)
            {
                return true;
            }
            for m in &project.member_folders {
                let member = config::expand_tilde(m.trim());
                if let Ok(canon_member) = fs::canonicalize(&member)
                    && canon_path.starts_with(&canon_member)
                {
                    return true;
                }
            }
        }

        if let Some(standalone_dir) = self.standalone_skills_dir()
            && let Ok(canon_standalone) = fs::canonicalize(&standalone_dir)
            && canon_path.starts_with(&canon_standalone)
        {
            return true;
        }

        false
    }

    fn resolve_right_search_target(&self) -> Option<InspectedTarget> {
        let raw = self.right_search_query.trim();
        if raw.is_empty() {
            return None;
        }
        let raw_path = Path::new(raw);
        if raw_path
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::Prefix(_)))
        {
            return None;
        }
        let expanded = config::expand_tilde(raw);
        if expanded.is_absolute() {
            if !expanded
                .components()
                .any(|c| matches!(c, Component::ParentDir))
                && self.is_authorized_right_search_path(&expanded)
            {
                return Some(InspectedTarget::FilePath(expanded));
            }
            return None;
        }
        if let Some(project) = self.active_project() {
            let primary = config::expand_tilde(project.primary_folder.trim());
            let candidate = primary.join(raw_path);
            if has_no_symlink_components(&primary, raw_path)
                && self.is_authorized_right_search_path(&candidate)
            {
                return Some(InspectedTarget::FilePath(candidate));
            }
            for m in &project.member_folders {
                let member_root = config::expand_tilde(m.trim());
                let member = member_root.join(raw_path);
                if has_no_symlink_components(&member_root, raw_path)
                    && self.is_authorized_right_search_path(&member)
                {
                    return Some(InspectedTarget::FilePath(member));
                }
            }
        }
        if let Some(standalone) = self.standalone_skills_dir() {
            let candidate = standalone.join(raw_path);
            if has_no_symlink_components(&standalone, raw_path)
                && self.is_authorized_right_search_path(&candidate)
            {
                return Some(InspectedTarget::FilePath(candidate));
            }
        }
        self.right_search_results()
            .into_iter()
            .next()
            .map(|r| r.target)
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
            Message::SelectProject(idx) => {
                if idx < self.projects.len() {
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
            }
            Message::SetActiveProject(idx) => {
                if idx < self.projects.len() {
                    if self.active_project_idx != idx
                        && self.guard_dirty_editor(PendingInspectorNav::SetActiveProject(idx))
                    {
                        return Task::none();
                    }
                    self.switch_active_project_state(idx);
                    self.persist();
                }
            }
            Message::QuickAddToProject(idx) => {
                if idx < self.projects.len() {
                    if self.active_project_idx != idx
                        && self.guard_dirty_editor(PendingInspectorNav::QuickAddToProject(idx))
                    {
                        return Task::none();
                    }
                    self.switch_active_project_state(idx);
                    self.navigate_to(MainView::PluginsCatalog);
                    self.persist();
                }
            }
            Message::OpenProjectSub(idx, sub) => {
                if idx < self.projects.len() {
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
            }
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
            Message::SidebarFilterChanged(q) => {
                self.sidebar_filter_query = q;
            }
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
            } => {
                if project_idx < self.projects.len() {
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
            }
            Message::TogglePinnedSection => self.pinned_expanded = !self.pinned_expanded,
            Message::ToggleProjectsSection => self.projects_expanded = !self.projects_expanded,
            Message::ToggleSourcesSection => self.sources_expanded = !self.sources_expanded,
            Message::HoverProject(idx) => self.hovered_project = idx,
            Message::OpenProjectContextMenu(idx) => {
                self.overlay = OverlayModal::ProjectContextMenu(idx);
            }
            Message::OpenWorkspaceMenu => {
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
                    let path = config::expand_tilde(p.primary_folder.trim());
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
            Message::ReloadSource => {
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
                return spawn_blocking_task(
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
                );
            }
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
            Message::FetchGitSource(source_id) => {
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
                return spawn_blocking_task(
                    move || {
                        let res = fetch_git_source_blocking(
                            &task_source_id,
                            &location,
                            &git_ref,
                            &cache_root,
                        );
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
                );
            }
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
                self.git_fetch_generations.remove(&source_id);
                self.in_flight_git_fetches.remove(&source_id);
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
                    self.git_fetch_generations.remove(&source_id);
                    self.in_flight_git_fetches.remove(&source_id);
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
                    self.set_status(format!("Invalid source ID '{id}': {err}"), true);
                    return Task::none();
                }
                if self.sources.iter().any(|s| s.id == id) {
                    self.set_status(format!("Source ID '{id}' already exists."), true);
                    return Task::none();
                }
                if location.is_empty() {
                    self.set_status("Enter a local path or Git repository URL.", true);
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
            Message::RightSearchChanged(q) => {
                self.right_search_query = q;
            }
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
            Message::CancelPendingNav => {
                self.pending_inspector_nav = None;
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
            Message::CloseInspector => {
                if !self.guard_dirty_editor(PendingInspectorNav::CloseInspector) {
                    self.clear_inspector();
                }
            }
            Message::CopyComponentId(id) => {
                self.set_status(format!("Copied component ID '{id}'"), false);
                return iced::clipboard::write(id);
            }
            Message::RequestToggleComponent(id) => {
                if self.projects.is_empty() {
                    self.set_status("Create a project before injecting components.", true);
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
                    self.set_status(
                        format!(
                            "'{comp_id}' is unsupported on {}: {reason}",
                            project.target_platform.as_str()
                        ),
                        true,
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
            Message::RequestStageGroup(group_key) => {
                if self.projects.is_empty() {
                    self.set_status("Create a project before staging a group.", false);
                    self.overlay = OverlayModal::CreateProject;
                    return Task::none();
                }
                if let Some(preview) = self.compute_group_stage_preview(&group_key) {
                    if preview.candidate_keys.is_empty() {
                        self.set_status(
                            format!(
                                "No additional compatible items to stage in '{}'.",
                                preview.label
                            ),
                            false,
                        );
                    } else {
                        self.overlay = OverlayModal::GroupStageConfirm(preview);
                    }
                }
            }
            Message::ConfirmStageGroup(group_key) => {
                if let Some(preview) = self.compute_group_stage_preview(&group_key) {
                    let count = preview.candidate_keys.len();
                    if let Some(p) = self.active_project_mut() {
                        for key in &preview.candidate_keys {
                            p.selected_ids.insert(key.clone());
                        }
                        p.last_report = None;
                        p.last_multi_report = None;
                    }
                    self.overlay = OverlayModal::None;
                    self.refresh_active_project_inventory();
                    self.persist();
                    self.set_status(
                        format!(
                            "Staged {count} component(s) from '{}' (~{} tok added).",
                            preview.label, preview.incremental_tokens
                        ),
                        false,
                    );
                } else {
                    self.overlay = OverlayModal::None;
                }
            }
            Message::StageRecommendedDependencies => {
                if let Some(rec) = self.pending_dep_recommendations.take() {
                    let target_platform = self.active_project().map(|p| p.target_platform);
                    let mut staged = 0usize;
                    let mut skipped_unsupported = 0usize;
                    let mut gated_key: Option<(String, RiskTier)> = None;
                    let mut remaining_deps: Vec<(String, String, usize)> = Vec::new();
                    let mut iter = rec.missing_deps.iter();
                    while let Some((dep_key, dep_id, dep_tokens)) = iter.next() {
                        let resolved = self
                            .resolve_component(dep_key)
                            .map(|(_, _, _, c)| (c.kind, c.risk_tier));
                        if let (Some(plat), Some((kind, _))) = (target_platform, resolved)
                            && adapter_for(plat).unsupported_reason(kind).is_some()
                        {
                            skipped_unsupported += 1;
                            continue;
                        }
                        match resolved.map(|(_, r)| r) {
                            Some(RiskTier::Tier1Executable) if self.prompt_tier1 => {
                                gated_key = Some((dep_key.clone(), RiskTier::Tier1Executable));
                                remaining_deps.extend(iter.cloned());
                                break;
                            }
                            Some(RiskTier::Tier2Runtime) => {
                                gated_key = Some((dep_key.clone(), RiskTier::Tier2Runtime));
                                remaining_deps.extend(iter.cloned());
                                break;
                            }
                            _ => {
                                if let Some(p) = self.active_project_mut() {
                                    p.selected_ids.insert(dep_key.clone());
                                    p.last_report = None;
                                    p.last_multi_report = None;
                                }
                                staged += 1;
                            }
                        }
                        let _ = (dep_id, dep_tokens);
                    }
                    if !remaining_deps.is_empty() {
                        let incremental_tokens: usize =
                            remaining_deps.iter().map(|(_, _, t)| *t).sum();
                        let budget_limit = self
                            .active_project()
                            .map(|p| p.budget_limit)
                            .unwrap_or(DEFAULT_CONTEXT_LIMIT);
                        self.pending_dep_recommendations = Some(DependencyRecommendation {
                            root_key: rec.root_key,
                            root_id: rec.root_id.clone(),
                            missing_deps: remaining_deps,
                            incremental_tokens,
                            projected_total_tokens: self.preview_cache.budget.total_active_tokens
                                + incremental_tokens,
                            budget_limit,
                            over_budget: self.preview_cache.budget.total_active_tokens
                                + incremental_tokens
                                > budget_limit,
                        });
                    }
                    self.refresh_active_project_inventory();
                    self.persist();
                    if let Some((key, RiskTier::Tier1Executable)) = gated_key {
                        self.overlay = OverlayModal::Tier1Approval(key);
                    } else if let Some((key, RiskTier::Tier2Runtime)) = gated_key {
                        self.overlay = OverlayModal::Tier2Bootstrap(key);
                    } else if skipped_unsupported > 0 {
                        self.set_status(
                            format!(
                                "Staged {staged} recommended dependency(ies) for '{}' ({skipped_unsupported} unsupported skipped).",
                                rec.root_id
                            ),
                            false,
                        );
                    } else {
                        self.set_status(
                            format!(
                                "Staged {staged} recommended dependency(ies) for '{}'.",
                                rec.root_id
                            ),
                            false,
                        );
                    }
                }
            }
            Message::DismissDependencyRecommendations => {
                self.pending_dep_recommendations = None;
            }
            Message::ToggleNamespaceCollidingSlugs => {
                self.namespace_colliding_slugs = !self.namespace_colliding_slugs;
                if let Some(p) = self.active_project_mut() {
                    p.last_report = None;
                    p.last_multi_report = None;
                }
                self.refresh_derived_caches();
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
                    let removed = p.member_folders.remove(idx);
                    let removed_key = config::expand_tilde(removed.trim())
                        .to_string_lossy()
                        .into_owned();
                    let primary_key = config::expand_tilde(p.primary_folder.trim())
                        .to_string_lossy()
                        .into_owned();
                    let still_referenced = removed_key == primary_key
                        || p.member_folders.iter().any(|m| {
                            config::expand_tilde(m.trim()).to_string_lossy() == removed_key
                        });
                    if !still_referenced {
                        p.overlay_hashes.remove(&removed_key);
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
                if let Some(dir) = self
                    .config_path
                    .as_deref()
                    .and_then(Path::parent)
                    .filter(|p| !p.as_os_str().is_empty())
                {
                    let _ = fs::create_dir_all(dir);
                    if open_in_file_manager(dir) {
                        self.set_status(format!("Opening {}", dir.display()), false);
                    } else {
                        self.set_status(format!("Failed opening {}", dir.display()), true);
                    }
                } else {
                    self.set_status("No config directory configured.", true);
                }
            }
            Message::OpenCacheFolder => {
                if let Some(dir) = self.effective_cache_root() {
                    let _ = fs::create_dir_all(&dir);
                    if open_in_file_manager(&dir) {
                        self.set_status(format!("Opening {}", dir.display()), false);
                    } else {
                        self.set_status(format!("Failed opening {}", dir.display()), true);
                    }
                } else {
                    self.set_status("No cache directory configured.", true);
                }
            }
            Message::OpenStandaloneSkillsFolder => {
                if let Some(dir) = self.standalone_skills_dir() {
                    let _ = fs::create_dir_all(&dir);
                    if open_in_file_manager(&dir) {
                        self.set_status(format!("Opening {}", dir.display()), false);
                    } else {
                        self.set_status(format!("Failed opening {}", dir.display()), true);
                    }
                } else {
                    self.set_status("No standalone-skills directory available.", true);
                }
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

fn has_no_symlink_components(base: &Path, rel: &Path) -> bool {
    let mut cur = base.to_path_buf();
    for comp in rel.components() {
        match comp {
            Component::Normal(seg) => {
                cur.push(seg);
                match fs::symlink_metadata(&cur) {
                    Ok(meta) => {
                        if meta.file_type().is_symlink() {
                            return false;
                        }
                    }
                    Err(_) => return false,
                }
            }
            Component::CurDir => {}
            _ => return false,
        }
    }
    true
}

fn check_owned_config_keys_drift(
    primary_path: &Path,
    rel_path: &str,
    keys: &[OwnedKeyEntry],
    conflicts: &mut BTreeSet<String>,
) {
    if keys.is_empty() {
        return;
    }
    let rel = Path::new(rel_path);
    if rel.is_absolute()
        || rel
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::Prefix(_)))
        || !has_no_symlink_components(primary_path, rel)
    {
        for k in keys {
            conflicts.insert(format!("{rel_path}#{}", k.key_path));
        }
        return;
    }
    let full_path = primary_path.join(rel);
    if !full_path.is_file() {
        for k in keys {
            conflicts.insert(format!("{rel_path}#{}", k.key_path));
        }
        return;
    }
    let format = infer_config_format(rel_path);
    match merge_config_file(primary_path, rel_path, format, keys, &[], true) {
        Ok(res) => {
            for change in res.changes {
                if change.action == SyncActionKind::ConflictLocalModified
                    || change.current_disk_hash.is_none()
                {
                    conflicts.insert(format!("{rel_path}#{}", change.key_path));
                }
            }
        }
        Err(_) => {
            for k in keys {
                conflicts.insert(format!("{rel_path}#{}", k.key_path));
            }
        }
    }
}

fn compute_inspected_tokens(text: &str, is_skill_md: bool) -> usize {
    if is_skill_md && let Ok(doc) = parse_skill_markdown(text) {
        return pa_core::estimate_skill_tokens(&doc).total_tokens;
    }
    estimate_text_tokens(text)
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

fn pick_file_native() -> Option<String> {
    if let Ok(out) = Command::new("zenity")
        .args(["--file-selection", "--title=Open Skill or Config File"])
        .output()
        && out.status.success()
    {
        let p = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !p.is_empty() {
            return Some(p);
        }
    }
    if let Ok(out) = Command::new("kdialog")
        .args(["--getopenfilename", "."])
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

fn copy_dir_recursive_safe(src_dir: &Path, dest_dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dest_dir).map_err(|e| e.to_string())?;
    let entries = fs::read_dir(src_dir).map_err(|e| e.to_string())?;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if matches!(name_str.as_ref(), ".git" | "__pycache__" | "node_modules") {
            continue;
        }
        let child = entry.path();
        let child_meta = fs::symlink_metadata(&child).map_err(|e| e.to_string())?;
        if child_meta.file_type().is_symlink() {
            continue;
        }
        let target = dest_dir.join(&name);
        if child_meta.is_file() {
            fs::copy(&child, &target).map_err(|e| e.to_string())?;
        } else if child_meta.is_dir() {
            copy_dir_recursive_safe(&child, &target)?;
        }
    }
    Ok(())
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
        copy_dir_recursive_safe(src, dest_dir)?;
        let skill_md = dest_dir.join("SKILL.md");
        if skill_md.is_file() {
            return Ok(skill_md);
        }
        return Ok(dest_dir.to_path_buf());
    }
    Err(String::from("unsupported source file type"))
}

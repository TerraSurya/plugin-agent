//! Core view, modal, filter, cache, and message types for `pa-cockpit`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use iced::widget::text_editor;
use pa_adapters::{GatewaySavingsPreview, UpstreamIndex};
use pa_core::{
    BudgetSummary, ComponentKind, InjectionMode, MemberFolderKind, PlatformTarget, summarize_budget,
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
    InstallPreview,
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
    Exit,
    Revert,
    InspectTarget(InspectedTarget),
    WorkspaceFile(PathBuf),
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
    pub markdown: Option<Vec<iced::widget::markdown::Item>>,
    pub size_error: Option<String>,
    pub save_error: Option<String>,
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
    pub targets: Vec<TargetDiskState>,
}

/// One entry per required root, including roots without any ownership records.
#[derive(Debug, Clone, Default)]
pub struct TargetDiskState {
    /// Paths and config keys use the same spelling as the sync plan.
    /// Team entries identify their source and component. Overlays store hashes only.
    pub owners: BTreeMap<String, Option<(String, String)>>,
    pub verified: BTreeSet<String>,
    pub synced_gateway_roots: BTreeSet<String>,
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
    CycleFocus(bool),
    SaveShortcut,
    ToggleFiles,
    FileFilter(String),
    OpenWorkspaceFile(PathBuf),
    BrowseFolder(PathBuf),
    QuickAction(super::WorkspaceAction),
    RailMenu,
    RenameProject,
    DraftNameChanged(String),
    // Navigation & Sidebar
    Noop,
    RequestExit,
    WindowResized(f32, f32),
    DismissStatus,
    OpenPluginsCatalog,
    OpenPluginsInstalled,
    OpenInstallPreview,
    ReviewProjectScope,
    Install(super::install::Action),
    OpenDiffView,
    NavigateBack,
    NavigateForward,
    SelectProject(usize),
    /// Switches the active target project without leaving the current view (e.g., Catalog).
    SetActiveProject(usize),
    QuickAddToProject(usize),
    OpenProjectSub(usize, MainView),
    ToggleSidebar,
    ToggleSidebarDefault,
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
    SetThemeMode(crate::config::AppTheme),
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

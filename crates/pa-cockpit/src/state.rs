//! Application state, messages, domain wiring (`pa-core` + `pa-adapters`), and safe OS folder picker.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use iced::Task;
use iced::widget::{Id, operation};
use pa_adapters::{
    DEFAULT_ECC_REPO_URL, DiscoveredComponent, UpstreamIndex, adapter_for, index_upstream_tree,
    resolve_head_sha,
};
use pa_core::{
    BudgetSummary, BudgetWarning, ComponentKind, DesiredInjection, GraphPreview, InjectionMode,
    InjectionReport, PlatformTarget, ProviderKind, RiskTier, apply_project_injection,
    estimate_skill_dir_tokens, estimate_text_tokens, load_lockfile, save_lockfile,
    summarize_budget,
};

use crate::config::{self, CONFIG_SCHEMA_VERSION, CockpitConfig, PersistedProject, SourceConfig};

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
    pub last_report: Option<InjectionReport>,
}

impl ProjectEntry {
    pub fn new(name: impl Into<String>, primary_folder: impl Into<String>, pinned: bool) -> Self {
        Self {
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
            last_report: None,
        }
    }

    fn from_persisted(p: PersistedProject) -> Self {
        Self {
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
            last_report: None,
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
    OpenPluginsCatalog,
    OpenPluginsInstalled,
    OpenDiffView,
    NavigateBack,
    NavigateForward,
    SelectProject(usize),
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
    AddDraftFolderFromInput,
    RemoveDraftFolder(usize),
    ConfirmCreateProject,

    // Catalog & Inspector
    SearchChanged(String),
    ToggleCatalogFilter,
    SetKindFilter(Option<ComponentKind>),
    SourcePathChanged(String),
    ReloadSource,
    InspectComponent(String),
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

    // Project Workspace
    ProjectNameChanged(String),
    PickAddMemberFolderNative,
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

#[derive(Debug)]
pub struct Cockpit {
    pub config_path: Option<PathBuf>,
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
    pub index: Option<UpstreamIndex>,
    pub inspected_id: Option<String>,
    pub catalog_expanded: bool,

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

    // Toast / status line
    pub status_message: String,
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
        Self::boot_with_config_path(config::default_config_path())
    }

    pub fn boot_with_config_path(config_path: Option<PathBuf>) -> Self {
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
            )
        };

        let source_path = first_local_source_path(&sources);

        let mut app = Self {
            config_path,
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
            index: None,
            inspected_id: None,
            catalog_expanded: false,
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
        };
        app.reload_source_index();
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

    pub fn reload_source_index(&mut self) {
        let root = config::expand_tilde(self.source_path.trim());
        let sha = resolve_head_sha(&root).ok();
        match index_upstream_tree("local", &self.source_path, "main", sha, &root) {
            Ok(idx) => {
                let count = idx.components.len();
                let short_sha = idx
                    .commit_sha
                    .as_deref()
                    .map(|s| &s[..s.len().min(7)])
                    .unwrap_or("unversioned");
                self.status_message = format!("Indexed {count} item(s) @ {short_sha}");
                self.index = Some(idx);
            }
            Err(err) => {
                self.status_message = format!("Offline / source unavailable: {err}");
                self.index = None;
            }
        }
    }

    pub fn filtered_components(&self) -> Vec<&DiscoveredComponent> {
        let Some(index) = &self.index else {
            return Vec::new();
        };
        let q = self.search_query.trim().to_ascii_lowercase();
        index
            .components
            .iter()
            .filter(|c| {
                let kind_match = match self.kind_filter {
                    None => true,
                    Some(ComponentKind::Hook | ComponentKind::Command) => {
                        matches!(c.kind, ComponentKind::Hook | ComponentKind::Command)
                    }
                    Some(kind) => c.kind == kind,
                };
                kind_match
                    && (q.is_empty()
                        || c.id.to_ascii_lowercase().contains(&q)
                        || c.description.to_ascii_lowercase().contains(&q))
            })
            .collect()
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
        let Some(index) = &self.index else {
            return (
                None,
                summarize_budget(&[], Some(project.budget_limit)),
                breakdown,
            );
        };

        let requested: Vec<String> = project
            .selected_ids
            .iter()
            .filter(|id| {
                index
                    .components
                    .iter()
                    .any(|c| &c.id == *id && c.kind == ComponentKind::Skill)
            })
            .cloned()
            .collect();

        let graph = index.to_skill_graph();
        let preview = if requested.is_empty() {
            None
        } else {
            graph.preview_selection(&requested).ok()
        };
        let resolved: BTreeSet<String> = preview
            .as_ref()
            .map(|p| p.resolved_order.iter().cloned().collect())
            .unwrap_or_else(|| project.selected_ids.clone());

        let src_root = config::expand_tilde(self.source_path.trim());
        let mut estimates = Vec::new();
        let mut extra_warnings = Vec::new();

        for id in project.selected_ids.iter().chain(resolved.iter()) {
            // Avoid double-counting items present in both sets
            let already = breakdown.rules_items.iter().any(|(k, _)| k == id)
                || breakdown.skills_items.iter().any(|(k, _)| k == id)
                || breakdown.mcp_items.iter().any(|(k, _)| k == id)
                || breakdown.hooks_items.iter().any(|(k, _)| k == id);
            if already {
                continue;
            }
            if let Some(comp) = index.components.iter().find(|c| &c.id == id) {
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
                            extra_warnings.extend(rep.warnings);
                            estimates.push(rep.estimate);
                            active
                        }
                        Err(_) => estimate_text_tokens(&comp.description),
                    },
                    _ => {
                        let content = fs::read_to_string(&full_path).unwrap_or_default();
                        estimate_text_tokens(&content).max(estimate_text_tokens(&comp.description))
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
        summary.warnings.extend(extra_warnings);
        (preview, summary, breakdown)
    }

    pub fn run_injection(&mut self, dry_run: bool) {
        let Some(index) = &self.index else {
            self.status_message = String::from("Load a valid source directory before syncing.");
            return;
        };
        let (preview, _, _) = self.compute_preview();
        let Some(project) = self.active_project() else {
            return;
        };
        if project.selected_ids.is_empty() {
            self.status_message = String::from("Select at least one skill/rule in Plugins first.");
            return;
        }

        let project_path = config::expand_tilde(project.primary_folder.trim());
        let src_root = config::expand_tilde(self.source_path.trim());
        let adapter = adapter_for(project.target_platform);
        let scope_paths: Vec<String> = project
            .scope_glob
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .collect();
        let target_mode = project.injection_mode;
        let target_ids: Vec<String> = preview
            .map(|p| p.resolved_order)
            .unwrap_or_else(|| project.selected_ids.iter().cloned().collect());

        let mut desired = Vec::new();
        for id in &target_ids {
            if let Some(comp) = index.components.iter().find(|c| &c.id == id) {
                let full_src = src_root.join(&comp.relative_path);
                let Ok(content) = fs::read(&full_src) else {
                    self.status_message = format!("Failed reading {}", full_src.display());
                    return;
                };
                let target_rel = adapter
                    .skill_target_path(Path::new(""), &comp.id)
                    .to_string_lossy()
                    .replace('\\', "/");
                desired.push(DesiredInjection {
                    component_id: comp.id.clone(),
                    source_id: index.source_id.clone(),
                    source_url: index.source_url.clone(),
                    commit_sha: index.commit_sha.clone(),
                    risk_tier: comp.risk_tier,
                    mode: target_mode,
                    target_rel_path: target_rel,
                    content,
                    scope_paths: scope_paths.clone(),
                });
            }
        }

        let prev_lock = match load_lockfile(&project_path) {
            Ok(lock) => lock,
            Err(err) => {
                self.status_message = format!("Failed reading lockfile: {err}");
                return;
            }
        };

        match apply_project_injection(
            &project_path,
            &prev_lock,
            &BTreeMap::new(),
            &desired,
            dry_run,
        ) {
            Ok(report) => {
                if !dry_run && target_mode == InjectionMode::TeamCommitted {
                    let _ = save_lockfile(&project_path, &report.updated_lockfile);
                }
                self.status_message = if dry_run {
                    format!(
                        "Dry-run: {} write(s), {} removal(s), {} conflict(s)",
                        report.written_files.len(),
                        report.removed_files.len(),
                        report.skipped_conflicts.len()
                    )
                } else {
                    format!(
                        "Synced: {} written, {} local overlay, {} conflict(s)",
                        report.written_files.len(),
                        report.excluded_overlay_paths.len(),
                        report.skipped_conflicts.len()
                    )
                };
                if let Some(p) = self.active_project_mut() {
                    p.last_report = Some(report);
                }
            }
            Err(err) => {
                self.status_message = format!("Sync failed: {err}");
            }
        }
    }

    pub fn toggle_component_unchecked(&mut self, id: &str) {
        if let Some(p) = self.active_project_mut() {
            if !p.selected_ids.remove(id) {
                p.selected_ids.insert(id.to_string());
            }
        }
        self.inspected_id = Some(id.to_string());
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
                    self.active_project_idx = idx;
                    self.navigate_to(MainView::ProjectOverview);
                    self.persist();
                }
            }
            Message::QuickAddToProject(idx) => {
                if idx < self.projects.len() {
                    self.active_project_idx = idx;
                    self.navigate_to(MainView::PluginsCatalog);
                    self.persist();
                }
            }
            Message::OpenProjectSub(idx, sub) => {
                if idx < self.projects.len() {
                    self.active_project_idx = idx;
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
                    copy_to_clipboard(&p.name);
                    self.status_message = format!("Copied project name '{}'", p.name);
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
                    }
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
                if let Some(dir) = pick_folder_native() {
                    let expanded = config::expand_tilde(dir.trim())
                        .to_string_lossy()
                        .into_owned();
                    if !self.draft_folders.contains(&expanded) {
                        self.draft_folders.push(expanded);
                    }
                } else {
                    self.status_message =
                        String::from("No OS picker found — type a folder path below and press +.");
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
            Message::SourcePathChanged(v) => {
                self.source_path = v;
                self.sync_local_source_path();
                self.persist();
            }
            Message::ReloadSource => {
                self.sync_local_source_path();
                self.reload_source_index();
                self.persist();
            }
            Message::InspectComponent(id) => self.inspected_id = Some(id),
            Message::CloseInspector => self.inspected_id = None,
            Message::CopyComponentId(id) => {
                copy_to_clipboard(&id);
                self.status_message = format!("Copied component ID '{id}'");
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
                let already_selected = self
                    .active_project()
                    .is_some_and(|p| p.selected_ids.contains(&id));
                if already_selected {
                    self.toggle_component_unchecked(&id);
                    return Task::none();
                }
                let risk = self
                    .index
                    .as_ref()
                    .and_then(|idx| idx.components.iter().find(|c| c.id == id))
                    .map(|c| c.risk_tier);
                match risk {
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
            Message::ProjectNameChanged(v) => {
                if let Some(p) = self.active_project_mut() {
                    p.name = v;
                }
                self.persist();
            }
            Message::PickAddMemberFolderNative => {
                if let Some(dir) = pick_folder_native() {
                    let expanded = config::expand_tilde(dir.trim())
                        .to_string_lossy()
                        .into_owned();
                    if let Some(p) = self.active_project_mut()
                        && !p.member_folders.contains(&expanded)
                    {
                        p.member_folders.push(expanded);
                    }
                    self.persist();
                } else {
                    self.status_message =
                        String::from("No OS picker found — type a path and click Add.");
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
                    }
                    self.member_input.clear();
                    self.persist();
                }
            }
            Message::RemoveMemberFolder(idx) => {
                if let Some(p) = self.active_project_mut()
                    && idx < p.member_folders.len()
                {
                    p.member_folders.remove(idx);
                }
                self.persist();
            }
            Message::ScopeGlobChanged(v) => {
                if let Some(p) = self.active_project_mut() {
                    p.scope_glob = v;
                }
                self.persist();
            }
            Message::SelectPlatform(t) => {
                if let Some(p) = self.active_project_mut() {
                    p.target_platform = t;
                }
                self.persist();
            }
            Message::SelectMode(m) => {
                if let Some(p) = self.active_project_mut() {
                    p.injection_mode = m;
                }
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

fn copy_to_clipboard(value: &str) {
    if let Ok(mut child) = Command::new("wl-copy")
        .stdin(std::process::Stdio::piped())
        .spawn()
    {
        use std::io::Write;
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(value.as_bytes());
        }
        let _ = child.wait();
    }
}

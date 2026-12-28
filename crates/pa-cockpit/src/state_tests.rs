use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use pa_adapters::{DiscoveredComponent, UpstreamIndex};
use pa_core::{
    BudgetWarning, ComponentKind, ComponentOwnership, InjectionMode, NativeCollisionKind,
    PlatformTarget, ProviderKind, RiskTier, load_lockfile, load_manifest,
};

use crate::config::{SourceConfig, expand_tilde, load_config};
use crate::state::{
    BreakdownCategory, Cockpit, ComponentSyncState, InspectedTarget, InventoryOriginFilter,
    InventoryPlatformFilter, MainView, Message, OverlayModal, SettingsSection,
    folder_attribution_label, is_component_selected, make_selection_key,
};

struct TempConfigGuard {
    path: PathBuf,
}

impl TempConfigGuard {
    fn folder(&self, name: &str) -> String {
        let path = self.path.parent().unwrap().join(name);
        fs::create_dir_all(&path).unwrap();
        path.to_string_lossy().into_owned()
    }

    fn new(label: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "pa-cockpit-test-{label}-{}-{nanos}",
            std::process::id()
        ));
        Self {
            path: dir.join("cockpit.toml"),
        }
    }
}

impl Drop for TempConfigGuard {
    fn drop(&mut self) {
        if let Some(parent) = self.path.parent() {
            let _ = fs::remove_dir_all(parent);
        }
    }
}

#[test]
fn expands_tilde_paths() {
    let home = std::env::var("HOME").expect("HOME env");
    assert_eq!(expand_tilde("~"), PathBuf::from(&home));
    assert_eq!(
        expand_tilde("~/projects/demo"),
        PathBuf::from(&home).join("projects/demo")
    );
    assert_eq!(
        expand_tilde("/tmp/absolute"),
        PathBuf::from("/tmp/absolute")
    );
    assert_eq!(
        expand_tilde("relative/path"),
        PathBuf::from("relative/path")
    );
    assert_eq!(expand_tilde("~other/path"), PathBuf::from("~other/path"));
}

#[test]
fn fresh_boot_has_no_demo_projects() {
    let cfg = TempConfigGuard::new("fresh-boot");
    let app = Cockpit::boot_with_config_path(Some(cfg.path.clone()));

    assert!(app.projects.is_empty());
    assert_eq!(app.active_project_idx, 0);
    assert_eq!(app.view, MainView::PluginsCatalog);
    assert!(
        app.sources
            .iter()
            .any(|s| s.id == "ecc" && s.provider == ProviderKind::Git && s.enabled)
    );
}

#[test]
fn persists_and_reloads_cockpit_config() {
    let cfg = TempConfigGuard::new("roundtrip");
    let mut app = Cockpit::boot_with_config_path(Some(cfg.path.clone()));

    let _ = app.update(Message::OpenCreateProject);
    let _ = app.update(Message::DraftFolderInputChanged(cfg.folder("pa-persist-a")));
    let _ = app.update(Message::AddDraftFolderFromInput);
    let _ = app.update(Message::ConfirmCreateProject);

    let _ = app.update(Message::TogglePinProject(0));
    let _ = app.update(Message::ToggleSidebar);
    let _ = app.update(Message::ScopeGlobChanged("crates/**".into()));
    let _ = app.update(Message::SourcePathChanged("~/custom-plugins".into()));

    assert!(cfg.path.is_file());
    let saved = load_config(&cfg.path).expect("saved config");
    assert_eq!(saved.projects.len(), 1);
    assert!(saved.projects[0].pinned);
    assert_eq!(saved.projects[0].scope_glob, "crates/**");
    assert!(saved.sidebar_collapsed);
    assert!(
        saved
            .sources
            .iter()
            .any(|s| s.id == "local" && s.location == "~/custom-plugins")
    );

    let reloaded = Cockpit::boot_with_config_path(Some(cfg.path.clone()));
    assert_eq!(reloaded.projects.len(), 1);
    assert_eq!(reloaded.projects[0].name, "pa-persist-a");
    assert!(reloaded.projects[0].pinned);
    assert_eq!(reloaded.projects[0].scope_glob, "crates/**");
    assert!(reloaded.sidebar_collapsed);
    assert_eq!(reloaded.source_path, "~/custom-plugins");
}

#[test]
fn persists_theme_mode_and_switches_palette_tokens() {
    let cfg = TempConfigGuard::new("theme-mode");
    let mut app = Cockpit::boot_with_config_path(Some(cfg.path.clone()));
    assert_eq!(app.theme_mode, crate::config::AppTheme::Dark);
    let dark = crate::theme::palette();
    assert!(dark.canvas.r < dark.fg.r);

    let _ = app.update(Message::SetThemeMode(crate::config::AppTheme::Light));
    assert_eq!(app.theme_mode, crate::config::AppTheme::Light);
    assert!(crate::theme::is_light_mode());
    let light = crate::theme::palette();
    assert!(light.canvas.r > light.fg.r);

    let saved = load_config(&cfg.path).expect("saved config");
    assert_eq!(saved.theme_mode, crate::config::AppTheme::Light);

    let reloaded = Cockpit::boot_with_config_path(Some(cfg.path.clone()));
    assert_eq!(reloaded.theme_mode, crate::config::AppTheme::Light);
    assert_eq!(crate::theme::palette().canvas, crate::theme::LIGHT.canvas);

    crate::theme::set_theme(crate::config::AppTheme::Dark);
    assert_eq!(crate::theme::palette().canvas, crate::theme::DARK.canvas);
}

#[test]
fn parallel_cockpit_boot_preserves_the_test_palette() {
    use crate::config::AppTheme;
    use crate::theme;

    theme::set_theme(AppTheme::Light);
    // Reproduce another test booting between a theme change and a palette read.
    std::thread::spawn(|| {
        let cfg = TempConfigGuard::new("parallel-dark");
        let app = Cockpit::boot_with_config_path(Some(cfg.path.clone()));
        assert_eq!(app.theme_mode, AppTheme::Dark);
        assert_eq!(theme::palette().canvas, theme::DARK.canvas);
    })
    .join()
    .expect("independent Dark boot");
    assert_eq!(theme::palette().canvas, theme::LIGHT.canvas);
}

#[test]
fn switches_views_and_manages_pinned_projects() {
    let cfg = TempConfigGuard::new("views-and-pins");
    let mut app = Cockpit::boot_with_config_path(Some(cfg.path.clone()));
    assert_eq!(app.view, MainView::PluginsCatalog);
    assert!(app.projects.is_empty());

    // Create two test projects
    let _ = app.update(Message::OpenCreateProject);
    let _ = app.update(Message::DraftFolderInputChanged(cfg.folder("pa-proj-one")));
    let _ = app.update(Message::AddDraftFolderFromInput);
    let _ = app.update(Message::ConfirmCreateProject);

    let _ = app.update(Message::OpenCreateProject);
    let _ = app.update(Message::DraftFolderInputChanged(cfg.folder("pa-proj-two")));
    let _ = app.update(Message::AddDraftFolderFromInput);
    let _ = app.update(Message::ConfirmCreateProject);

    assert_eq!(app.projects.len(), 2);

    // Pin project 0
    let _ = app.update(Message::TogglePinProject(0));
    assert!(app.projects[0].pinned);

    let _ = app.update(Message::OpenPluginsInstalled);
    assert_eq!(app.view, MainView::PluginsInstalled);

    let _ = app.update(Message::SelectProject(0));
    assert_eq!(app.view, MainView::ProjectOverview);

    // Toggle pin via context menu
    let _ = app.update(Message::OpenProjectContextMenu(0));
    assert_eq!(app.overlay, OverlayModal::ProjectContextMenu(0));
    let _ = app.update(Message::TogglePinProject(0));
    assert!(!app.projects[0].pinned);
    assert_eq!(app.overlay, OverlayModal::None);

    // Delete confirm modal removes registration only
    let before = app.projects.len();
    let _ = app.update(Message::PromptDeleteProject(before - 1));
    assert_eq!(app.overlay, OverlayModal::DeleteProjectConfirm(before - 1));
    let _ = app.update(Message::ConfirmDeleteProject(before - 1));
    assert_eq!(app.projects.len(), before - 1);
}

#[test]
fn creates_project_via_modal_and_computes_stacked_context_cost() {
    let cfg = TempConfigGuard::new("create-and-cost");
    let mut app = Cockpit::boot_with_config_path(Some(cfg.path.clone()));
    let plugins_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .join("tests/fixtures/catalog/plugins");

    let _ = app.update(Message::SourcePathChanged(
        plugins_dir.to_string_lossy().into_owned(),
    ));
    app.reload_all_sources();
    assert!(
        app.source_indices
            .values()
            .any(|i| !i.components.is_empty())
    );

    let _ = app.update(Message::OpenCreateProject);
    assert_eq!(app.overlay, OverlayModal::CreateProject);

    let _ = app.update(Message::DraftFolderInputChanged(cfg.folder("pa-v21-demo")));
    let _ = app.update(Message::AddDraftFolderFromInput);
    let _ = app.update(Message::DraftFolderInputChanged(
        cfg.folder("pa-v21-member"),
    ));
    let _ = app.update(Message::AddDraftFolderFromInput);
    let _ = app.update(Message::ConfirmCreateProject);

    let created = app.active_project().expect("created project");
    assert_eq!(created.name, "pa-v21-demo");
    assert_eq!(created.member_folders, vec![cfg.folder("pa-v21-member")]);
    assert_eq!(app.view, MainView::ProjectOverview);

    // Toggle breakdown accordion & run dry-run
    let _ = app.update(Message::ToggleBreakdown(BreakdownCategory::Skills));
    assert_eq!(app.expanded_breakdown, Some(BreakdownCategory::Skills));

    let _ = app.update(Message::RequestToggleComponent(make_selection_key(
        "local",
        "record-note",
    )));
    let (_, budget, breakdown) = app.compute_preview();
    assert!(budget.total_active_tokens > 0);
    assert!(breakdown.skills_tokens > 0);

    let _ = app.update(Message::ComputeDryRun);
    assert!(
        app.active_project()
            .and_then(|p| p.last_report.as_ref())
            .is_some_and(|r| r.dry_run && !r.written_files.is_empty())
    );

    let _ = app.update(Message::OpenSettings(SettingsSection::General));
    assert_eq!(
        app.overlay,
        OverlayModal::Settings(SettingsSection::General)
    );
    let _ = app.update(Message::CloseOverlay);
    assert_eq!(app.overlay, OverlayModal::None);
}

#[test]
fn toggles_sidebar_and_handles_dismiss_and_shortcuts() {
    use iced::keyboard::key::{Code, Named, Physical};
    use iced::{event, keyboard};

    let cfg = TempConfigGuard::new("sidebar-and-shortcuts");
    let mut app = Cockpit::boot_with_config_path(Some(cfg.path.clone()));
    assert!(!app.sidebar_collapsed);
    let _ = app.update(Message::ToggleSidebar);
    assert!(app.sidebar_collapsed);
    let _ = app.update(Message::ToggleSidebar);
    assert!(!app.sidebar_collapsed);

    // Esc closes overlay first, then inspector drawer
    app.inspected_id = Some(InspectedTarget::Catalog("demo".into()));
    let _ = app.update(Message::ToggleSettings);
    assert_eq!(
        app.overlay,
        OverlayModal::Settings(SettingsSection::General)
    );

    let esc = super::map_shortcut(
        &keyboard::Key::Named(Named::Escape),
        Physical::Code(Code::Escape),
        keyboard::Modifiers::empty(),
        event::Status::Captured,
    );
    assert!(matches!(esc, Some(Message::DismissTop)));

    // Virtual keyboards sending keycode 1 with a real logical key must not map to Escape.
    let non_esc = super::map_shortcut(
        &keyboard::Key::Character("a".into()),
        Physical::Code(Code::Escape),
        keyboard::Modifiers::empty(),
        event::Status::Ignored,
    );
    assert!(non_esc.is_none());

    let fallback_esc = super::map_shortcut(
        &keyboard::Key::Unidentified,
        Physical::Code(Code::Escape),
        keyboard::Modifiers::empty(),
        event::Status::Ignored,
    );
    assert!(matches!(fallback_esc, Some(Message::DismissTop)));
    let _ = app.update(Message::DismissTop);
    assert_eq!(app.overlay, OverlayModal::None);
    assert_eq!(
        app.inspected_id,
        Some(InspectedTarget::Catalog("demo".into()))
    );

    let _ = app.update(Message::DismissTop);
    assert_eq!(app.inspected_id, None);

    // Standard desktop shortcuts (logical + physical + Wayland control-char fallback)
    let ctrl_b = super::map_shortcut(
        &keyboard::Key::Character("\u{02}".into()),
        Physical::Code(Code::KeyB),
        keyboard::Modifiers::COMMAND,
        event::Status::Ignored,
    );
    assert!(matches!(ctrl_b, Some(Message::ToggleSidebar)));

    let ctrl_comma = super::map_shortcut(
        &keyboard::Key::Character(",".into()),
        Physical::Code(Code::Comma),
        keyboard::Modifiers::COMMAND,
        event::Status::Ignored,
    );
    assert!(matches!(ctrl_comma, Some(Message::ToggleSettings)));

    let ctrl_k = super::map_shortcut(
        &keyboard::Key::Character("k".into()),
        Physical::Code(Code::KeyK),
        keyboard::Modifiers::COMMAND,
        event::Status::Ignored,
    );
    assert!(matches!(ctrl_k, Some(Message::FocusSearch)));

    // Alt+Left/Right navigation history
    let _ = app.update(Message::OpenPluginsInstalled);
    assert_eq!(app.view, MainView::PluginsInstalled);
    let _ = app.update(Message::NavigateBack);
    assert_eq!(app.view, MainView::PluginsCatalog);
    let _ = app.update(Message::NavigateForward);
    assert_eq!(app.view, MainView::PluginsInstalled);
}

fn make_component(id: &str, kind: ComponentKind) -> DiscoveredComponent {
    DiscoveredComponent {
        id: id.to_string(),
        source_id: String::from("test-src"),
        kind,
        risk_tier: RiskTier::Tier0Declarative,
        description: format!("Test {id}"),
        relative_path: PathBuf::from(format!("{id}/SKILL.md")),
        content_hash: String::from("deadbeef"),
        estimated_tokens: 100,
        references: Vec::new(),
        supported_platforms: Vec::new(),
        plugin_id: None,
        license: None,
        upstream: None,
    }
}

#[test]
fn toggles_catalog_filter_and_filters_by_kind() {
    let cfg = TempConfigGuard::new("catalog-filter");
    let mut app = Cockpit::boot_with_config_path(Some(cfg.path.clone()));
    app.sources.push(SourceConfig {
        id: String::from("test-src"),
        provider: ProviderKind::Local,
        location: String::from("/tmp/test-src"),
        git_ref: None,
        enabled: true,
        pinned_sha: None,
    });
    app.source_roots
        .insert(String::from("test-src"), PathBuf::from("/tmp/test-src"));
    app.source_indices.clear();
    app.source_indices.insert(
        String::from("test-src"),
        UpstreamIndex {
            schema_version: 1,
            source_id: String::from("test-src"),
            source_url: String::from("https://example.invalid/repo.git"),
            git_ref: String::from("main"),
            commit_sha: Some(String::from("1234567890abcdef")),
            detected_format: None,
            catalog_plugins: Vec::new(),
            components: vec![
                make_component("skill-a", ComponentKind::Skill),
                make_component("rule-a", ComponentKind::Rule),
                make_component("agent-a", ComponentKind::Agent),
                make_component("hook-a", ComponentKind::Hook),
                make_component("cmd-a", ComponentKind::Command),
                make_component("mcp-a", ComponentKind::McpServer),
            ],
        },
    );

    assert!(!app.catalog_filter_open);
    let _ = app.update(Message::ToggleCatalogFilter);
    assert!(app.catalog_filter_open);
    assert_eq!(app.filtered_components().len(), 6);

    let _ = app.update(Message::SetKindFilter(Some(ComponentKind::Skill)));
    assert_eq!(
        app.filtered_components()
            .iter()
            .map(|c| c.id.as_str())
            .collect::<Vec<_>>(),
        vec!["skill-a"]
    );

    let _ = app.update(Message::SetKindFilter(Some(ComponentKind::Rule)));
    assert_eq!(
        app.filtered_components()
            .iter()
            .map(|c| c.id.as_str())
            .collect::<Vec<_>>(),
        vec!["rule-a"]
    );

    let _ = app.update(Message::SetKindFilter(Some(ComponentKind::Agent)));
    assert_eq!(
        app.filtered_components()
            .iter()
            .map(|c| c.id.as_str())
            .collect::<Vec<_>>(),
        vec!["agent-a"]
    );

    let _ = app.update(Message::SetKindFilter(Some(ComponentKind::Hook)));
    assert_eq!(
        app.filtered_components()
            .iter()
            .map(|c| c.id.as_str())
            .collect::<Vec<_>>(),
        vec!["hook-a", "cmd-a"]
    );

    let _ = app.update(Message::SetKindFilter(Some(ComponentKind::McpServer)));
    assert_eq!(
        app.filtered_components()
            .iter()
            .map(|c| c.id.as_str())
            .collect::<Vec<_>>(),
        vec!["mcp-a"]
    );

    let _ = app.update(Message::SetKindFilter(None));
    assert_eq!(app.filtered_components().len(), 6);
}

#[test]
fn quick_add_copy_budget_and_project_injected_view() {
    let cfg = TempConfigGuard::new("controls-and-views");
    let mut app = Cockpit::boot_with_config_path(Some(cfg.path.clone()));

    // Toggling a component with 0 projects opens CreateProject instead of no-oping
    let _ = app.update(Message::RequestToggleComponent("skill-a".into()));
    assert_eq!(app.overlay, OverlayModal::CreateProject);
    assert!(
        app.status_message
            .contains("Create a project before injecting")
    );

    // Create two projects
    let _ = app.update(Message::DraftFolderInputChanged(cfg.folder("pa-ctrl-one")));
    let _ = app.update(Message::AddDraftFolderFromInput);
    let _ = app.update(Message::ConfirmCreateProject);

    let _ = app.update(Message::OpenCreateProject);
    let _ = app.update(Message::DraftFolderInputChanged(cfg.folder("pa-ctrl-two")));
    let _ = app.update(Message::AddDraftFolderFromInput);
    let _ = app.update(Message::ConfirmCreateProject);
    assert_eq!(app.active_project_idx, 1);

    // QuickAddToProject selects target project and opens PluginsCatalog
    let _ = app.update(Message::QuickAddToProject(0));
    assert_eq!(app.active_project_idx, 0);
    assert_eq!(app.view, MainView::PluginsCatalog);
    let saved = load_config(&cfg.path).expect("persisted config");
    assert_eq!(saved.active_project_idx, 0);

    // Open ProjectInjected view
    let _ = app.update(Message::OpenProjectSub(0, MainView::ProjectInjected));
    assert_eq!(app.view, MainView::ProjectInjected);

    // CopyComponentId updates status_message
    let _ = app.update(Message::CopyComponentId("skill-alpha".into()));
    assert_eq!(app.status_message, "Copied component ID 'skill-alpha'");

    // BudgetLimitChanged updates global default input and persisted default
    // without mutating the active project's custom budget_limit.
    let orig_project_limit = app.active_project().expect("active").budget_limit;
    let _ = app.update(Message::BudgetLimitChanged("32000".into()));
    assert_eq!(app.budget_limit_input, "32000");
    assert_eq!(
        app.active_project().expect("active").budget_limit,
        orig_project_limit
    );
    let saved = load_config(&cfg.path).expect("persisted budget");
    assert_eq!(saved.default_budget_limit, 32_000);
}

fn write_test_file(path: &std::path::Path, content: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("mkdir parent");
    }
    fs::write(path, content).expect("write test file");
}

fn temp_workspace_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "pa-cockpit-ws-{label}-{}-{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).expect("mkdir temp workspace");
    dir
}

fn run_git_ok(repo: &std::path::Path, args: &[&str]) {
    let status = std::process::Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .status()
        .expect("spawn git");
    assert!(
        status.success(),
        "git {args:?} failed in {}",
        repo.display()
    );
}

#[test]
fn multi_source_catalog_and_source_filter_and_local_git_fetch() {
    let ws = temp_workspace_dir("multi-source");
    let cfg_path = ws.join("cockpit.toml");
    let local_src = ws.join("local-src");
    let origin_repo = ws.join("origin-git");
    let cache_dir = ws.join("cache");

    write_test_file(
        &local_src.join("skills/local-skill/SKILL.md"),
        "---\nname: local-skill\ndescription: Local test skill\n---\n# Local Skill\n",
    );

    write_test_file(
        &origin_repo.join("skills/git-skill/SKILL.md"),
        "---\nname: git-skill\ndescription: Git test skill\n---\n# Git Skill\n",
    );
    run_git_ok(&origin_repo, &["init", "-b", "main"]);
    run_git_ok(
        &origin_repo,
        &["config", "user.email", "test@example.invalid"],
    );
    run_git_ok(&origin_repo, &["config", "user.name", "PA Test"]);
    run_git_ok(&origin_repo, &["add", "."]);
    run_git_ok(&origin_repo, &["commit", "-m", "initial skill"]);

    let mut app = Cockpit::boot_with_config_path(Some(cfg_path));
    app.sources.clear();
    app.source_indices.clear();
    app.source_roots.clear();

    // Add local source
    let _ = app.update(Message::ToggleNewSourceIsGit); // -> local
    let _ = app.update(Message::NewSourceIdChanged("local-src".into()));
    let _ = app.update(Message::NewSourceLocationChanged(
        local_src.to_string_lossy().into_owned(),
    ));
    let _ = app.update(Message::AddSource);

    // Add local git origin source (fetched offline into temp cache dir)
    let _ = app.update(Message::ToggleNewSourceIsGit); // -> git
    let _ = app.update(Message::NewSourceIdChanged("git-src".into()));
    let _ = app.update(Message::NewSourceLocationChanged(
        origin_repo.to_string_lossy().into_owned(),
    ));
    let _ = app.update(Message::NewSourceGitRefChanged("main".into()));
    let _ = app.update(Message::AddSource);
    assert!(app.status_message.contains("click Fetch"));

    app.fetch_git_source_with_cache_root("git-src", &cache_dir);
    assert!(app.status_message.contains("Fetched 'git-src'"));
    assert!(
        app.sources
            .iter()
            .find(|s| s.id == "git-src")
            .is_some_and(|s| s.pinned_sha.is_some())
    );

    let all_ids: Vec<&str> = app
        .filtered_components()
        .iter()
        .map(|c| c.id.as_str())
        .collect();
    assert!(all_ids.contains(&"local-skill"));
    assert!(all_ids.contains(&"git-skill"));

    let _ = app.update(Message::SetSourceFilter(Some("local-src".into())));
    let local_only: Vec<&str> = app
        .filtered_components()
        .iter()
        .map(|c| c.id.as_str())
        .collect();
    assert_eq!(local_only, vec!["local-skill"]);

    let _ = app.update(Message::SetSourceFilter(Some("git-src".into())));
    let git_only: Vec<&str> = app
        .filtered_components()
        .iter()
        .map(|c| c.id.as_str())
        .collect();
    assert_eq!(git_only, vec!["git-skill"]);

    let _ = app.update(Message::SetSourceFilter(None));
    assert_eq!(app.filtered_components().len(), 2);

    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn blocks_unsupported_component_on_antigravity() {
    let ws = temp_workspace_dir("unsupported-gate");
    let cfg_path = ws.join("cockpit.toml");
    let src_dir = ws.join("src");
    let project_dir = ws.join("project");
    fs::create_dir_all(&project_dir).expect("mkdir project");
    write_test_file(
        &src_dir.join("commands/audit.md"),
        "---\nname: audit\ndescription: Audit command\n---\nRun audit\n",
    );

    let mut app = Cockpit::boot_with_config_path(Some(cfg_path));
    app.sources = vec![SourceConfig {
        id: String::from("local"),
        provider: ProviderKind::Local,
        location: src_dir.to_string_lossy().into_owned(),
        git_ref: None,
        enabled: true,
        pinned_sha: None,
    }];
    app.reload_all_sources();

    let _ = app.update(Message::OpenCreateProject);
    let _ = app.update(Message::DraftFolderInputChanged(
        project_dir.to_string_lossy().into_owned(),
    ));
    let _ = app.update(Message::AddDraftFolderFromInput);
    let _ = app.update(Message::ConfirmCreateProject);

    // Antigravity default rejects commands
    let (cmd_source, cmd_id) = {
        let cmd_comp = app
            .filtered_components()
            .into_iter()
            .find(|c| c.kind == ComponentKind::Command)
            .expect("indexed command");
        (cmd_comp.source_id.clone(), cmd_comp.id.clone())
    };
    let key = make_selection_key(&cmd_source, &cmd_id);
    let _ = app.update(Message::RequestToggleComponent(key.clone()));
    assert!(app.status_message.contains("unsupported on antigravity"));
    assert!(
        app.active_project()
            .expect("active")
            .selected_ids
            .is_empty()
    );

    // Switching to Claude Code allows command selection (prompts Tier 1 approval when enabled)
    let _ = app.update(Message::SelectPlatform(PlatformTarget::ClaudeCode));
    let _ = app.update(Message::RequestToggleComponent(key.clone()));
    if app.overlay == OverlayModal::Tier1Approval(key.clone()) {
        let _ = app.update(Message::ApproveTier1(key.clone()));
    }
    assert!(is_component_selected(
        app.active_project().expect("active"),
        "local",
        &cmd_id
    ));

    // Switching back to Antigravity refuses to sync, but allows removing it!
    let _ = app.update(Message::SelectPlatform(PlatformTarget::Antigravity));
    let _ = app.update(Message::ApplySync);
    assert!(app.status_message.contains("Cannot sync"));
    let _ = app.update(Message::RequestToggleComponent(key));
    assert!(
        app.active_project()
            .expect("active")
            .selected_ids
            .is_empty()
    );

    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn hybrid_multifolder_sync_manifest_overlay_and_removal_to_zero() {
    let ws = temp_workspace_dir("hybrid-multifolder");
    let cfg_path = ws.join("cockpit.toml");
    let src_dir = ws.join("src");
    let primary = ws.join("mono");
    let subfolder = primary.join("apps/web");
    let sibling = ws.join("sibling-repo");

    fs::create_dir_all(primary.join(".git/info")).expect("mkdir primary .git");
    fs::create_dir_all(&subfolder).expect("mkdir subfolder");
    fs::create_dir_all(sibling.join(".git/info")).expect("mkdir sibling .git");

    write_test_file(
        &src_dir.join("skills/my-skill/SKILL.md"),
        "---\nname: my-skill\ndescription: Hybrid skill\n---\n# Hybrid\n",
    );
    write_test_file(
        &src_dir.join("skills/my-skill/references/guide.md"),
        "# Reference Guide\n",
    );

    let mut app = Cockpit::boot_with_config_path(Some(cfg_path));
    app.sources = vec![SourceConfig {
        id: String::from("local"),
        provider: ProviderKind::Local,
        location: src_dir.to_string_lossy().into_owned(),
        git_ref: None,
        enabled: true,
        pinned_sha: None,
    }];
    app.reload_all_sources();

    let _ = app.update(Message::OpenCreateProject);
    let _ = app.update(Message::DraftFolderInputChanged(
        primary.to_string_lossy().into_owned(),
    ));
    let _ = app.update(Message::AddDraftFolderFromInput);
    let _ = app.update(Message::DraftFolderInputChanged(
        subfolder.to_string_lossy().into_owned(),
    ));
    let _ = app.update(Message::AddDraftFolderFromInput);
    let _ = app.update(Message::DraftFolderInputChanged(
        sibling.to_string_lossy().into_owned(),
    ));
    let _ = app.update(Message::AddDraftFolderFromInput);
    let _ = app.update(Message::ConfirmCreateProject);

    let key = make_selection_key("local", "my-skill");
    let _ = app.update(Message::RequestToggleComponent(key.clone()));

    // TeamCommitted sync writes manifest.toml, lock.json, scoped primary, unscoped sibling, and references/
    let _ = app.update(Message::ApplySync);
    assert!(primary.join(".plugin-agent/manifest.toml").is_file());
    assert!(primary.join(".plugin-agent/lock.json").is_file());
    assert!(sibling.join(".plugin-agent/manifest.toml").is_file());
    assert!(sibling.join(".plugin-agent/lock.json").is_file());

    let primary_manifest = load_manifest(&primary).expect("primary manifest");
    assert_eq!(primary_manifest.components.len(), 1);
    assert_eq!(
        primary_manifest.components[0].paths,
        vec!["apps/web/**".to_string()]
    );

    let primary_skill =
        fs::read_to_string(primary.join(".agents/skills/my-skill/SKILL.md")).expect("primary");
    assert!(primary_skill.contains("apps/web/**"));
    assert!(
        primary
            .join(".agents/skills/my-skill/references/guide.md")
            .is_file()
    );

    let sibling_skill =
        fs::read_to_string(sibling.join(".agents/skills/my-skill/SKILL.md")).expect("sibling");
    assert!(!sibling_skill.contains("apps/web/**"));
    assert!(
        sibling
            .join(".agents/skills/my-skill/references/guide.md")
            .is_file()
    );

    // LocalOverlay populates excluded_overlay_paths and overlay_hashes
    let _ = app.update(Message::SelectMode(InjectionMode::LocalOverlay));
    let _ = app.update(Message::ApplySync);
    let multi = app
        .active_project()
        .and_then(|p| p.last_multi_report.as_ref())
        .expect("multi report");
    assert_eq!(multi.targets.len(), 2);
    assert!(
        multi
            .targets
            .iter()
            .all(|t| !t.report.excluded_overlay_paths.is_empty())
    );
    assert!(
        !app.active_project()
            .expect("active")
            .overlay_hashes
            .is_empty()
    );

    // Removal to zero deletes emitted files from both targets and clears lockfile/overlay hashes
    let _ = app.update(Message::RequestToggleComponent(key));
    assert!(
        app.active_project()
            .expect("active")
            .selected_ids
            .is_empty()
    );
    let _ = app.update(Message::ApplySync);
    assert!(!primary.join(".agents/skills/my-skill/SKILL.md").exists());
    assert!(
        !primary
            .join(".agents/skills/my-skill/references/guide.md")
            .exists()
    );
    assert!(!sibling.join(".agents/skills/my-skill/SKILL.md").exists());
    assert!(
        !sibling
            .join(".agents/skills/my-skill/references/guide.md")
            .exists()
    );
    assert!(
        load_lockfile(&primary)
            .expect("primary lock")
            .entries
            .is_empty()
    );
    assert!(
        load_lockfile(&sibling)
            .expect("sibling lock")
            .entries
            .is_empty()
    );
    assert!(
        load_manifest(&primary)
            .expect("primary manifest after cleanup")
            .components
            .is_empty()
    );
    assert!(
        load_manifest(&sibling)
            .expect("sibling manifest after cleanup")
            .components
            .is_empty()
    );
    let primary_exclude =
        fs::read_to_string(primary.join(".git/info/exclude")).expect("primary exclude");
    assert!(!primary_exclude.contains("# BEGIN plugin-agent local overlay"));
    assert!(!primary_exclude.contains("my-skill"));
    let sibling_exclude =
        fs::read_to_string(sibling.join(".git/info/exclude")).expect("sibling exclude");
    assert!(!sibling_exclude.contains("# BEGIN plugin-agent local overlay"));
    assert!(!sibling_exclude.contains("my-skill"));
    assert!(
        app.active_project()
            .expect("active")
            .overlay_hashes
            .is_empty()
    );

    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn overlay_conflict_omits_untracked_and_retains_tracked_hash_on_removal() {
    let ws = temp_workspace_dir("overlay-conflict");
    let cfg_path = ws.join("cockpit.toml");
    let src_dir = ws.join("src");
    let proj = ws.join("proj");
    fs::create_dir_all(proj.join(".git/info")).expect("mkdir .git/info");

    write_test_file(
        &src_dir.join("skills/ov-skill/SKILL.md"),
        "---\nname: ov-skill\ndescription: Overlay v1\n---\n# V1\n",
    );

    let mut app = Cockpit::boot_with_config_path(Some(cfg_path));
    app.sources = vec![SourceConfig {
        id: String::from("local"),
        provider: ProviderKind::Local,
        location: src_dir.to_string_lossy().into_owned(),
        git_ref: None,
        enabled: true,
        pinned_sha: None,
    }];
    app.reload_all_sources();

    let _ = app.update(Message::OpenCreateProject);
    let _ = app.update(Message::DraftFolderInputChanged(
        proj.to_string_lossy().into_owned(),
    ));
    let _ = app.update(Message::AddDraftFolderFromInput);
    let _ = app.update(Message::ConfirmCreateProject);
    let _ = app.update(Message::SelectMode(InjectionMode::LocalOverlay));

    let key = make_selection_key("local", "ov-skill");
    let _ = app.update(Message::RequestToggleComponent(key.clone()));

    let target_skill = proj.join(".agents/skills/ov-skill/SKILL.md");
    let target_key = proj.to_string_lossy().into_owned();
    let rel = ".agents/skills/ov-skill/SKILL.md";

    // 1. Pre-existing untracked file on disk conflicts and must NOT be recorded in overlay_hashes.
    write_test_file(&target_skill, "user pre-existing content\n");
    let _ = app.update(Message::ApplySync);
    assert_eq!(
        fs::read_to_string(&target_skill).expect("read"),
        "user pre-existing content\n"
    );
    assert!(
        app.active_project()
            .expect("active")
            .overlay_hashes
            .get(&target_key)
            .and_then(|m| m.get(rel))
            .is_none()
    );

    let exclude = proj.join(".git/info/exclude");
    assert!(!fs::read_to_string(&exclude).unwrap().contains(rel));

    // 2. Remove pre-existing file, sync cleanly, then edit on disk and remove-to-zero.
    fs::remove_file(&target_skill).expect("rm");
    let _ = app.update(Message::ApplySync);
    let tracked_hash = app
        .active_project()
        .expect("active")
        .overlay_hashes
        .get(&target_key)
        .and_then(|m| m.get(rel))
        .cloned()
        .expect("tracked overlay hash");

    write_test_file(&target_skill, "user local edit\n");
    let _ = app.update(Message::RequestToggleComponent(key));
    let _ = app.update(Message::ApplySync);
    assert_eq!(
        fs::read_to_string(&target_skill).expect("read edited"),
        "user local edit\n"
    );
    assert_eq!(
        app.active_project()
            .expect("active")
            .overlay_hashes
            .get(&target_key)
            .and_then(|m| m.get(rel))
            .map(String::as_str),
        Some(tracked_hash.as_str())
    );

    assert!(fs::read_to_string(&exclude).unwrap().contains(rel));

    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn boot_with_config_path_isolates_git_cache_from_real_xdg() {
    let ws = temp_workspace_dir("isolated-cache");
    let cfg_path = ws.join("cockpit.toml");
    let app = Cockpit::boot_with_config_path(Some(cfg_path));
    assert_eq!(app.cache_root, Some(ws.join("sources-cache")));
    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn compute_preview_counts_non_skill_tokens_and_overlapping_scopes() {
    let ws = temp_workspace_dir("preview-tokens-overlap");
    let cfg_path = ws.join("cockpit.toml");
    let src_dir = ws.join("src");
    let proj_dir = ws.join("proj");
    fs::create_dir_all(&proj_dir).expect("mkdir proj");

    write_test_file(
        &src_dir.join("skills/skill-one/SKILL.md"),
        "---\nname: skill-one\ndescription: First skill\npaths:\n  - \"crates/**\"\n---\nBody text one\n",
    );
    write_test_file(
        &src_dir.join("rules/rule-one.md"),
        "---\nname: rule-one\ndescription: Overlapping rule\npaths:\n  - \"crates/**\"\n---\nAlways apply this rule across crates to verify token counting.\n",
    );

    let mut app = Cockpit::boot_with_config_path(Some(cfg_path));
    app.sources = vec![SourceConfig {
        id: String::from("local"),
        provider: ProviderKind::Local,
        location: src_dir.to_string_lossy().into_owned(),
        git_ref: None,
        enabled: true,
        pinned_sha: None,
    }];
    app.reload_all_sources();

    let _ = app.update(Message::OpenCreateProject);
    let _ = app.update(Message::DraftFolderInputChanged(
        proj_dir.to_string_lossy().into_owned(),
    ));
    let _ = app.update(Message::AddDraftFolderFromInput);
    let _ = app.update(Message::ConfirmCreateProject);

    let skill_key = make_selection_key("local", "skill-one");
    let rule_comp = app
        .filtered_components()
        .into_iter()
        .find(|c| c.kind == ComponentKind::Rule)
        .expect("indexed rule");
    let rule_key = make_selection_key(&rule_comp.source_id, &rule_comp.id);

    let _ = app.update(Message::RequestToggleComponent(skill_key));
    let (_, _, bd_skill_only) = app.compute_preview();
    let skill_tokens = bd_skill_only.skills_tokens;
    assert!(skill_tokens > 0);

    let _ = app.update(Message::RequestToggleComponent(rule_key));
    let (_, summary, bd) = app.compute_preview();
    assert!(bd.rules_tokens > 0);
    assert!(summary.tier1_always_on_tokens >= bd.rules_tokens);
    assert_eq!(
        summary.total_active_tokens,
        summary.tier1_always_on_tokens + summary.tier2_on_demand_tokens
    );
    assert!(summary.warnings.iter().any(|w| matches!(
        w,
        BudgetWarning::OverlappingScopes { shared_scope, .. } if shared_scope == "crates/**"
    )));

    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn settings_search_filters_sections() {
    let cfg = TempConfigGuard::new("settings-search");
    let mut app = Cockpit::boot_with_config_path(Some(cfg.path.clone()));
    let _ = app.update(Message::OpenCreateProject);
    let _ = app.update(Message::DraftFolderInputChanged(
        cfg.folder("pa-alpha-proj"),
    ));
    let _ = app.update(Message::AddDraftFolderFromInput);
    let _ = app.update(Message::ConfirmCreateProject);

    let _ = app.update(Message::SettingsSearchChanged("git".into()));
    let m = crate::views::matching_settings_sections(&app);
    assert!(!m.general);
    assert!(m.safety.is_empty());
    assert!(m.git_cache);
    assert!(m.projects.is_empty());

    let _ = app.update(Message::SettingsSearchChanged("alpha".into()));
    let m = crate::views::matching_settings_sections(&app);
    assert!(!m.general);
    assert!(!m.git_cache);
    assert_eq!(m.projects, vec![0]);

    let _ = app.update(Message::SettingsSearchChanged("context".into()));
    let m = crate::views::matching_settings_sections(&app);
    assert_eq!(m.safety, vec![SettingsSection::TokenLimits]);

    let _ = app.update(Message::SettingsSearchChanged("".into()));
    let m = crate::views::matching_settings_sections(&app);
    assert!(m.general && m.git_cache && m.safety.len() == 3 && m.projects == vec![0]);
}

#[test]
fn set_active_project_switches_target_without_leaving_catalog() {
    let cfg = TempConfigGuard::new("switch-target-catalog");
    let mut app = Cockpit::boot_with_config_path(Some(cfg.path.clone()));

    for folder in [cfg.folder("pa-cat-proj-a"), cfg.folder("pa-cat-proj-b")] {
        let _ = app.update(Message::OpenCreateProject);
        let _ = app.update(Message::DraftFolderInputChanged(folder));
        let _ = app.update(Message::AddDraftFolderFromInput);
        let _ = app.update(Message::ConfirmCreateProject);
    }

    let _ = app.update(Message::OpenPluginsCatalog);
    assert_eq!(app.view, MainView::PluginsCatalog);
    assert_eq!(app.active_project_idx, 1);

    let _ = app.update(Message::SetActiveProject(0));
    assert_eq!(app.view, MainView::PluginsCatalog);
    assert_eq!(app.active_project_idx, 0);
}

#[test]
fn component_sync_state_transitions_staged_synced_conflict() {
    let cfg = TempConfigGuard::new("sync-state-badges");
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let ws = std::env::temp_dir().join(format!(
        "pa-cockpit-sync-state-{}-{nanos}",
        std::process::id()
    ));
    let src_root = ws.join("plugins");
    let skill_dir = src_root.join("skills/demo-skill");
    let proj_dir = ws.join("target-proj");
    fs::create_dir_all(&skill_dir).expect("skill dir");
    fs::create_dir_all(&proj_dir).expect("proj dir");
    fs::write(
        skill_dir.join("SKILL.md"),
        "---\nname: demo-skill\ndescription: Demo skill for sync badge test\n---\n\n# Demo\n",
    )
    .expect("write skill");

    let mut app = Cockpit::boot_with_config_path(Some(cfg.path.clone()));
    app.sources = vec![SourceConfig {
        id: "local".into(),
        provider: ProviderKind::Local,
        location: src_root.to_string_lossy().into_owned(),
        git_ref: None,
        pinned_sha: None,
        enabled: true,
    }];
    app.reload_all_sources();

    let _ = app.update(Message::OpenCreateProject);
    let _ = app.update(Message::DraftFolderInputChanged(
        proj_dir.to_string_lossy().into_owned(),
    ));
    let _ = app.update(Message::AddDraftFolderFromInput);
    let _ = app.update(Message::ConfirmCreateProject);

    // Before selection -> NotSelected
    let proj = app.active_project().expect("active");
    assert_eq!(
        app.component_sync_state(proj, "local", "demo-skill", Some(ComponentKind::Skill)),
        ComponentSyncState::NotSelected
    );

    // After staging in Catalog -> Staged (remains Staged even after Dry-Run)
    let key = make_selection_key("local", "demo-skill");
    let _ = app.update(Message::RequestToggleComponent(key));
    let _ = app.update(Message::ComputeDryRun);
    let proj = app.active_project().expect("active");
    assert_eq!(
        app.component_sync_state(proj, "local", "demo-skill", Some(ComponentKind::Skill)),
        ComponentSyncState::Staged
    );
    assert_eq!(app.cached_project_staged_and_conflict_counts(proj), (1, 0));

    // After ApplySync -> Synced
    let _ = app.update(Message::ApplySync);
    let proj = app.active_project().expect("active");
    assert_eq!(
        app.component_sync_state(proj, "local", "demo-skill", Some(ComponentKind::Skill)),
        ComponentSyncState::Synced
    );
    assert_eq!(app.cached_project_staged_and_conflict_counts(proj), (0, 0));

    // Modify emitted file on disk -> Conflict
    let emitted_skill = proj_dir.join(".agents/skills/demo-skill/SKILL.md");
    assert!(emitted_skill.exists());
    fs::write(&emitted_skill, "# Locally edited by user\n").expect("edit emitted");
    let _ = app.update(Message::ComputeDryRun);
    let proj = app.active_project().expect("active");
    assert_eq!(
        app.component_sync_state(proj, "local", "demo-skill", Some(ComponentKind::Skill)),
        ComponentSyncState::Conflict
    );
    assert_eq!(app.cached_project_staged_and_conflict_counts(proj), (0, 1));

    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn viewport_resize_toast_dismiss_and_async_folder_picked() {
    let cfg = TempConfigGuard::new("tiling-ergonomics");
    let mut app = Cockpit::boot_with_config_path(Some(cfg.path.clone()));

    assert_eq!(app.viewport_size, (1280.0, 800.0));
    let _ = app.update(Message::WindowResized(720.0, 540.0));
    assert_eq!(app.viewport_size, (720.0, 540.0));

    assert!(!app.status_dismissed);
    let _ = app.update(Message::DismissStatus);
    assert!(app.status_dismissed);

    let _ = app.update(Message::OpenCreateProject);
    let _ = app.update(Message::DraftFolderPicked(Some(
        cfg.folder("pa-async-proj"),
    )));
    assert_eq!(app.draft_folders, vec![cfg.folder("pa-async-proj")]);
    assert!(!app.status_dismissed);
    assert!(app.busy_task.is_none());

    let _ = app.update(Message::ConfirmCreateProject);
    let _ = app.update(Message::MemberFolderPicked(Some(
        cfg.folder("pa-async-sub"),
    )));
    assert_eq!(
        app.active_project().expect("active").member_folders,
        vec![cfg.folder("pa-async-sub")]
    );

    let before_cache = crate::icons::cache_len_for_test();
    let _: iced::Element<'_, Message> = crate::icons::icon(
        crate::icons::SETTINGS,
        14.0,
        crate::theme::palette().fg_muted,
    );
    let after_first = crate::icons::cache_len_for_test();
    let _: iced::Element<'_, Message> = crate::icons::icon(
        crate::icons::SETTINGS,
        14.0,
        crate::theme::palette().fg_muted,
    );
    let after_second = crate::icons::cache_len_for_test();
    assert!(after_first >= before_cache);
    assert_eq!(after_first, after_second);
}

#[test]
fn native_inventory_cost_collisions_filters_and_readonly_inspector() {
    let ws = temp_workspace_dir("native-inventory-ui");
    let cfg_path = ws.join("cockpit.toml");
    let src_dir = ws.join("catalog");
    let primary = ws.join("mono");
    let subfolder = primary.join("services/api");
    let sibling = ws.join("sibling");

    fs::create_dir_all(&subfolder).expect("mkdir sub");
    fs::create_dir_all(&sibling).expect("mkdir sibling");

    // Catalog skill that collides with a native skill of the same ID
    write_test_file(
        &src_dir.join("skills/shared-skill/SKILL.md"),
        "---\nname: shared-skill\ndescription: Managed catalog version\n---\nCatalog body.\n",
    );

    // Pre-existing native components on disk
    let agents_md_path = primary.join("AGENTS.md");
    write_test_file(
        &agents_md_path,
        "# Root project instructions\nKeep it concise.\n",
    );
    write_test_file(
        &primary.join(".agents/skills/shared-skill/SKILL.md"),
        "---\nname: shared-skill\ndescription: Native version\npaths:\n  - \"crates/**\"\n---\nNative body.\n",
    );
    write_test_file(
        &primary.join(".claude/hooks/guard.sh"),
        "#!/bin/sh\necho guard\n",
    );
    write_test_file(
        &primary.join(".mcp.json"),
        r#"{"mcpServers":{"demo":{"command":"demo-mcp"}}}"#,
    );
    // Monorepo subfolder shadowing AGENTS.md
    write_test_file(
        &subfolder.join("AGENTS.md"),
        "# API subfolder instructions\n",
    );
    // External sibling folder with a native skill
    write_test_file(
        &sibling.join(".codex/skills/ext-native/SKILL.md"),
        "---\nname: ext-native\ndescription: External Codex skill\n---\nExternal body.\n",
    );

    let before_agents_bytes = fs::read(&agents_md_path).expect("read AGENTS.md");

    // Boot with NO catalog sources first — native inventory cost must still count!
    let mut app = Cockpit::boot_with_config_path(Some(cfg_path));
    app.sources.clear();
    app.source_indices.clear();
    app.source_roots.clear();

    let _ = app.update(Message::OpenCreateProject);
    let _ = app.update(Message::DraftFolderInputChanged(
        primary.to_string_lossy().into_owned(),
    ));
    let _ = app.update(Message::AddDraftFolderFromInput);
    let _ = app.update(Message::DraftFolderInputChanged(
        subfolder.to_string_lossy().into_owned(),
    ));
    let _ = app.update(Message::AddDraftFolderFromInput);
    let _ = app.update(Message::DraftFolderInputChanged(
        sibling.to_string_lossy().into_owned(),
    ));
    let _ = app.update(Message::AddDraftFolderFromInput);
    let _ = app.update(Message::ConfirmCreateProject);

    let proj = app.active_project().expect("created project");
    assert!(proj.cached_inventory.native_unmanaged_count() >= 6);
    assert!(
        proj.cached_inventory
            .collisions
            .iter()
            .any(|w| w.kind == NativeCollisionKind::MonorepoFolderOverlap)
    );

    let (_, budget_no_src, bd_no_src) = app.compute_preview();
    assert!(budget_no_src.total_active_tokens > 0);
    assert!(bd_no_src.rules_tokens > 0);
    assert!(bd_no_src.skills_tokens > 0);
    assert!(bd_no_src.hooks_tokens > 0);
    assert!(bd_no_src.mcp_tokens > 0);
    assert!(
        bd_no_src
            .rules_items
            .iter()
            .any(|(label, _)| label.contains("native"))
    );

    // Verify native Hook (Tier 1) and McpServer (Tier 2) badges metadata
    let hook_entry = proj
        .cached_inventory
        .components
        .iter()
        .find(|c| c.relative_path == ".claude/hooks/guard.sh")
        .expect("native hook");
    assert_eq!(hook_entry.ownership, ComponentOwnership::NativeUnmanaged);
    assert_eq!(hook_entry.risk_tier, RiskTier::Tier1Executable);

    let mcp_entry = proj
        .cached_inventory
        .components
        .iter()
        .find(|c| c.relative_path == ".mcp.json")
        .expect("native mcp");
    assert_eq!(mcp_entry.ownership, ComponentOwnership::NativeUnmanaged);
    assert_eq!(mcp_entry.risk_tier, RiskTier::Tier2Runtime);

    let ext_entry = proj
        .cached_inventory
        .components
        .iter()
        .find(|c| c.relative_path == ".codex/skills/ext-native/SKILL.md")
        .expect("external native skill");
    assert_eq!(
        folder_attribution_label(&ext_entry.folder_role),
        "Member: sibling"
    );

    // Now add catalog source and stage colliding skill -> CatalogOverridesNative appears
    app.sources = vec![SourceConfig {
        id: String::from("local"),
        provider: ProviderKind::Local,
        location: src_dir.to_string_lossy().into_owned(),
        git_ref: None,
        enabled: true,
        pinned_sha: None,
    }];
    app.reload_all_sources();
    let key = make_selection_key("local", "shared-skill");
    let _ = app.update(Message::RequestToggleComponent(key));

    let proj = app.active_project().expect("active");
    assert!(
        proj.cached_inventory
            .collisions
            .iter()
            .any(|w| w.kind == NativeCollisionKind::CatalogOverridesNative)
    );

    // Test inventory filters (Origin, Folder, Platform, Kind, Conflicts only)
    let _ = app.update(Message::SetInventoryOriginFilter(
        InventoryOriginFilter::Native,
    ));
    assert!(
        app.filtered_project_inventory(app.active_project().expect("active"))
            .iter()
            .all(|c| c.ownership == ComponentOwnership::NativeUnmanaged)
    );

    let _ = app.update(Message::SetInventoryFolderFilter(Some(sibling.clone())));
    assert_eq!(
        app.filtered_project_inventory(app.active_project().expect("active"))
            .len(),
        1
    );

    let _ = app.update(Message::SetInventoryFolderFilter(None));
    let _ = app.update(Message::SetInventoryPlatformFilter(
        InventoryPlatformFilter::Platform(PlatformTarget::ClaudeCode),
    ));
    let cc_items = app.filtered_project_inventory(app.active_project().expect("active"));
    assert!(
        cc_items
            .iter()
            .all(|c| c.platform == Some(PlatformTarget::ClaudeCode))
    );
    assert!(cc_items.len() >= 2);

    let _ = app.update(Message::SetInventoryKindFilter(Some(
        ComponentKind::McpServer,
    )));
    let mcp_only = app.filtered_project_inventory(app.active_project().expect("active"));
    assert_eq!(mcp_only.len(), 1);
    assert_eq!(mcp_only[0].relative_path, ".mcp.json");

    let _ = app.update(Message::ResetInventoryFilters);
    let _ = app.update(Message::ToggleInventoryConflictsOnly);
    let conflicts = app.filtered_project_inventory(app.active_project().expect("active"));
    assert!(!conflicts.is_empty());
    let _ = app.update(Message::ResetInventoryFilters);

    // Inspect native component in read-only drawer & verify zero disk mutations
    let _ = app.update(Message::InspectInventory {
        folder_root: primary.clone(),
        relative_path: String::from(".mcp.json"),
    });
    assert!(matches!(
        &app.inspected_id,
        Some(InspectedTarget::Inventory { relative_path, .. }) if relative_path == ".mcp.json"
    ));
    assert!(app.resolve_inspected_inventory().is_some());

    // Exercise OpenContainingFolder safely in tests
    let _ = app.update(Message::OpenContainingFolder(primary.join(".mcp.json")));
    assert!(app.status_message.contains("Opening"));

    // Smoke-build views for ProjectInjected / ProjectOverview / DiffAndSync with drawer open
    let _ = app.update(Message::OpenProjectSub(0, MainView::ProjectInjected));
    let _: iced::Element<'_, Message> = crate::views::root_view(&app);
    let _ = app.update(Message::OpenProjectSub(0, MainView::ProjectOverview));
    let _: iced::Element<'_, Message> = crate::views::root_view(&app);
    let _ = app.update(Message::OpenProjectSub(0, MainView::DiffAndSync));
    let _: iced::Element<'_, Message> = crate::views::root_view(&app);

    // Verify read-only invariant: native AGENTS.md was untouched
    let after_agents_bytes = fs::read(&agents_md_path).expect("re-read AGENTS.md");
    assert_eq!(before_agents_bytes, after_agents_bytes);

    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn platform_filter_cherry_pick_and_standalone_skill_detach() {
    let ws = temp_workspace_dir("cherry-pick-standalone");
    let cfg_path = ws.join("cockpit.toml");
    let src_dir = ws.join("sources");
    let plugin_dir = src_dir.join("mega-plugin");

    write_test_file(
        &plugin_dir.join("plugin-source.json"),
        r#"{
  "name": "mega-plugin",
  "version": "1.0.0",
  "description": "Multi-component plugin",
  "license": "MIT",
  "supported_platforms": ["antigravity", "claude-code"],
  "components": [
{
  "id": "alpha-skill",
  "kind": "skill",
  "path": "skills/alpha-skill/SKILL.md",
  "platforms": ["antigravity", "claude-code"]
},
{
  "id": "cc-only-hook",
  "kind": "hook",
  "path": "hooks/check.sh",
  "platforms": ["claude-code"],
  "riskTier": 1
}
  ],
  "targets": {
"antigravity": {},
"claude-code": {}
  }
}"#,
    );
    write_test_file(
        &plugin_dir.join("skills/alpha-skill/SKILL.md"),
        "---\nname: alpha-skill\ndescription: Alpha skill\n---\n\n# Alpha\n",
    );
    write_test_file(&plugin_dir.join("hooks/check.sh"), "#!/bin/sh\nexit 0\n");

    let mut app = Cockpit::boot_with_config_path(Some(cfg_path.clone()));
    app.sources = vec![SourceConfig {
        id: String::from("local"),
        provider: ProviderKind::Local,
        location: src_dir.to_string_lossy().into_owned(),
        git_ref: None,
        enabled: true,
        pinned_sha: None,
    }];
    app.reload_all_sources();

    // Both components visible without platform filter
    assert_eq!(app.filtered_components().len(), 2);
    let groups = app.multi_component_plugins();
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].1.len(), 2);

    // Filter to Antigravity: only alpha-skill matches
    let _ = app.update(Message::SetCatalogPlatformFilter(Some(
        PlatformTarget::Antigravity,
    )));
    let agy_ids: Vec<&str> = app
        .filtered_components()
        .into_iter()
        .map(|c| c.id.as_str())
        .collect();
    assert_eq!(agy_ids, vec!["alpha-skill"]);

    // Filter to Claude Code: both match
    let _ = app.update(Message::SetCatalogPlatformFilter(Some(
        PlatformTarget::ClaudeCode,
    )));
    assert_eq!(app.filtered_components().len(), 2);

    // Clear filter & expand plugin for cherry-picking
    let _ = app.update(Message::SetCatalogPlatformFilter(None));
    let group_key = make_selection_key("local", "mega-plugin");
    let _ = app.update(Message::ToggleExpandPlugin(group_key.clone()));
    assert!(app.expanded_plugins.contains(&group_key));

    // Save standalone skill (default: PinnedUpstream)
    let skill_key = make_selection_key("local", "alpha-skill");
    let _ = app.update(Message::SaveStandaloneSkill {
        key: skill_key,
        detach: false,
    });
    assert_eq!(app.standalone_skills.len(), 1);
    assert!(app.standalone_skills[0].origin.is_pinned());
    assert!(app.standalone_skills[0].local_path.is_none());

    // Detach / Fork to local copy
    let _ = app.update(Message::DetachStandaloneSkill {
        id: String::from("alpha-skill"),
        source_id: String::from("local"),
    });
    assert_eq!(app.standalone_skills.len(), 1);
    assert!(app.standalone_skills[0].origin.is_detached());
    let local_copy = app.standalone_skills[0]
        .local_path
        .as_ref()
        .expect("detached copy path");
    assert!(std::path::Path::new(local_copy).is_file());

    // Persists across reload
    let reloaded = Cockpit::boot_with_config_path(Some(cfg_path));
    assert_eq!(reloaded.standalone_skills.len(), 1);
    assert!(reloaded.standalone_skills[0].origin.is_detached());

    // Smoke render catalog view with expanded cherry-pick and standalone sections
    let _: iced::Element<'_, Message> = crate::views::root_view(&app);

    // Remove standalone skill
    let _ = app.update(Message::RemoveStandaloneSkill {
        id: String::from("alpha-skill"),
        source_id: String::from("local"),
    });
    assert!(app.standalone_skills.is_empty());

    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn corrupt_config_pauses_persist_and_minimal_config_keeps_safe_defaults() {
    let ws = std::env::temp_dir().join(format!(
        "pa_cockpit_cfg_safety_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos()
    ));
    fs::create_dir_all(&ws).expect("mkdir");

    // 1. Corrupt TOML must surface error and refuse to overwrite on persist()
    let corrupt_path = ws.join("corrupt.toml");
    let original = "schema_version = [broken\n";
    fs::write(&corrupt_path, original).expect("write corrupt");

    let mut app = Cockpit::boot_with_config_path(Some(corrupt_path.clone()));
    assert!(app.config_load_error.is_some());
    assert!(app.status_is_error);
    assert!(app.status_message.contains("auto-save paused"));

    let _ = app.update(Message::ToggleSidebar);
    app.persist();
    let after = fs::read_to_string(&corrupt_path).expect("read corrupt after persist");
    assert_eq!(after, original);

    // 2. Minimal TOML omitting prompt_tier1, conflict_ask, and schema_version
    let minimal_path = ws.join("minimal.toml");
    fs::write(&minimal_path, "default_budget_limit = 9000\n").expect("write minimal");
    let parsed = crate::config::load_config_checked(&minimal_path)
        .expect("parse minimal")
        .expect("exists");
    assert_eq!(parsed.schema_version, crate::config::CONFIG_SCHEMA_VERSION);
    assert!(parsed.prompt_tier1);
    assert!(parsed.conflict_ask);

    let _ = fs::remove_dir_all(&ws);
}

#[test]
fn cockpit_mcp_gateway_resolves_relative_local_root_and_combines_hooks() {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let relative = PathBuf::from(format!(".pa_cockpit_143_{nanos}"));
    let ws = std::env::current_dir().unwrap().join(&relative);
    fs::create_dir(&ws).unwrap();
    let _guard = TempConfigGuard {
        path: ws.join("cockpit.toml"),
    };
    let relative_src = relative.join("relative-plugins");
    let proj_dir = ws.join("project");
    let src_dir = ws.join("relative-plugins");
    fs::create_dir_all(proj_dir.join(".git/info")).unwrap();
    fs::create_dir_all(src_dir.join("skills/alpha")).unwrap();
    fs::create_dir_all(src_dir.join("hooks")).unwrap();
    fs::write(
        src_dir.join("plugin-source.json"),
        r#"{
  "name": "cockpit-143",
  "version": "0.1.0",
  "description": "Fixture",
  "targets": { "claude-code": {} },
  "components": [
    { "id": "alpha", "kind": "skill", "path": "skills/alpha/SKILL.md", "platforms": ["claude-code"] },
    { "id": "hook-a", "kind": "hook", "path": "hooks/hook-a.json", "platforms": ["claude-code"] },
    { "id": "hook-b", "kind": "hook", "path": "hooks/hook-b.json", "platforms": ["claude-code"] }
  ]
}"#,
    )
    .unwrap();
    fs::write(
        src_dir.join("skills/alpha/SKILL.md"),
        "---\nname: alpha\ndescription: Alpha skill\n---\nBody.\n",
    )
    .unwrap();
    fs::write(
        src_dir.join("hooks/hook-a.json"),
        r#"{"hooks":{"PreToolUse":[{"matcher":"Bash","hooks":[{"type":"command","command":"echo a"}]}]}}"#,
    )
    .unwrap();
    fs::write(
        src_dir.join("hooks/hook-b.json"),
        r#"{"hooks":{"PreToolUse":[{"matcher":"Edit","hooks":[{"type":"command","command":"echo b"}]}]}}"#,
    )
    .unwrap();

    let cfg_path = ws.join("cockpit.toml");
    let mut app = Cockpit::boot_with_config_path(Some(cfg_path));
    app.sources = vec![
        crate::config::SourceConfig {
            id: String::from("local"),
            provider: ProviderKind::Local,
            location: relative_src.to_string_lossy().into_owned(),
            git_ref: None,
            enabled: true,
            pinned_sha: None,
        },
        crate::config::SourceConfig {
            id: String::from("hooks-src"),
            provider: ProviderKind::Local,
            location: src_dir.to_string_lossy().into_owned(),
            git_ref: None,
            enabled: true,
            pinned_sha: None,
        },
    ];
    let local_idx = pa_adapters::index_upstream_tree(
        "local",
        &relative_src.to_string_lossy(),
        "main",
        None,
        &src_dir,
    )
    .expect("local index");
    let hooks_idx = pa_adapters::index_upstream_tree("hooks-src", "local", "main", None, &src_dir)
        .expect("hooks index");
    let skill_key = make_selection_key("local", "alpha");
    let hook_a_key = make_selection_key("hooks-src", "hook-a");
    let hook_b_key = make_selection_key("hooks-src", "hook-b");
    app.source_indices.insert(String::from("local"), local_idx);
    app.source_indices
        .insert(String::from("hooks-src"), hooks_idx);
    // Intentionally insert a relative PathBuf for "local" to verify run_injection resolves it.
    app.source_roots.insert(String::from("local"), relative_src);
    app.source_roots
        .insert(String::from("hooks-src"), src_dir.clone());

    let mut project =
        crate::state::ProjectEntry::new("demo", proj_dir.to_string_lossy().into_owned(), false);
    project.target_platform = PlatformTarget::ClaudeCode;
    project.injection_strategy = pa_core::InjectionStrategy::McpGateway;
    project.selected_ids.insert(skill_key);
    project.selected_ids.insert(hook_a_key);
    project.selected_ids.insert(hook_b_key);
    app.projects.push(project);
    app.active_project_idx = 0;
    app.run_injection(false);

    assert!(
        !app.status_is_error,
        "unexpected injection error: {}",
        app.status_message
    );
    let mcp_raw = fs::read_to_string(proj_dir.join(".mcp.json")).expect(".mcp.json");
    assert!(mcp_raw.contains("plugin-agent-gateway"));
    assert!(mcp_raw.contains("mcp-gateway"));
    let expected_abs_root = std::fs::canonicalize(&src_dir).unwrap();
    assert!(
        mcp_raw.contains(&expected_abs_root.to_string_lossy().into_owned()),
        "gateway --root must be absolute ({}), got: {mcp_raw}",
        expected_abs_root.display()
    );
    let settings_raw = fs::read_to_string(proj_dir.join(".claude/settings.json")).unwrap();
    assert!(
        settings_raw.contains("echo a"),
        "missing hook-a: {settings_raw}"
    );
    assert!(
        settings_raw.contains("echo b"),
        "missing hook-b: {settings_raw}"
    );
}

#[test]
fn moved_selection_blocks_preview_and_apply_until_explicitly_replaced() {
    let cfg = TempConfigGuard::new("moved-source");
    let root = cfg.path.parent().unwrap();
    let project = root.join("project");
    fs::create_dir_all(&project).unwrap();
    for id in ["keep", "moved"] {
        write_test_file(
            &root.join(format!("core/skills/{id}/SKILL.md")),
            &format!("---\nname: {id}\ndescription: Test skill\n---\n# {id}\n"),
        );
    }
    let mut app = Cockpit::boot_with_config_path(Some(cfg.path.clone()));
    let source = |id: &str| SourceConfig {
        id: id.to_owned(),
        provider: ProviderKind::Local,
        location: root.join(id).to_string_lossy().into_owned(),
        git_ref: None,
        enabled: true,
        pinned_sha: None,
    };
    app.sources = vec![source("core")];
    app.reload_all_sources();
    let _ = app.update(Message::OpenCreateProject);
    let _ = app.update(Message::DraftFolderInputChanged(
        project.to_string_lossy().into_owned(),
    ));
    let _ = app.update(Message::AddDraftFolderFromInput);
    let _ = app.update(Message::ConfirmCreateProject);
    let toggle = |key: &str| Message::RequestToggleComponent(key.to_owned());
    let _ = app.update(toggle("core::keep"));
    let _ = app.update(toggle("core::moved"));
    let _ = app.update(Message::ApplySync);
    let snapshot = || {
        [
            ".plugin-agent/manifest.toml",
            ".plugin-agent/lock.json",
            ".agents/skills/keep/SKILL.md",
            ".agents/skills/moved/SKILL.md",
        ]
        .map(|file| fs::read(project.join(file)).unwrap())
    };
    let original = snapshot();

    fs::create_dir_all(root.join("catalog/skills")).unwrap();
    fs::rename(
        root.join("core/skills/moved"),
        root.join("catalog/skills/moved"),
    )
    .unwrap();
    app.sources.push(source("catalog"));
    app.reload_all_sources();
    for message in [Message::ComputeDryRun, Message::ApplySync] {
        let _ = app.update(message);
        assert!(app.status_message.contains("core::moved"));
        assert_eq!(app.view, MainView::DiffAndSync);
        let active = app.active_project().unwrap();
        assert!(active.last_report.is_none() && active.last_multi_report.is_none());
        assert_eq!(snapshot(), original);
    }

    let _ = app.update(toggle("catalog::moved"));
    let _ = app.update(Message::ApplySync);
    assert_eq!(snapshot(), original);
    let _ = app.update(toggle("core::moved"));
    let _ = app.update(Message::ComputeDryRun);
    assert_eq!(snapshot(), original);
    let _ = app.update(Message::ApplySync);
    let lock = load_lockfile(&project).unwrap();
    assert_eq!(lock.entries["moved"].source_id, "catalog");
    assert_eq!(lock.entries["keep"].source_id, "core");
    let migrated = snapshot();
    let _ = app.update(Message::ApplySync);
    assert_eq!(snapshot(), migrated);
    let _ = app.update(toggle("catalog::moved"));
    let _ = app.update(Message::ApplySync);
    assert!(!project.join(".agents/skills/moved/SKILL.md").exists());
    assert!(project.join(".agents/skills/keep/SKILL.md").exists());
}

#[test]
#[cfg(target_os = "linux")]
fn manage_follows_the_active_opencode_project_without_offering_writes() {
    let cfg = TempConfigGuard::new("opencode-manage");
    let mut app = Cockpit::boot_with_config_path(Some(cfg.path.clone()));
    let root = cfg.path.parent().unwrap().join("workspace");
    fs::create_dir_all(&root).unwrap();
    let mut project = crate::state::ProjectEntry::new("workspace", root.to_string_lossy(), false);
    project.target_platform = PlatformTarget::OpenCode;
    app.projects.push(project);
    let _ = app.update(Message::OpenInstallPreview);
    assert_eq!(app.view, MainView::InstallPreview);
    assert_eq!(app.install.target, PlatformTarget::OpenCode);
    assert!(app.install.can_list() && !app.install.can_manage());
    assert_eq!(fs::read_dir(root).unwrap().count(), 0);
}

#[test]
fn manage_scopes_preserve_project_settings_until_review_and_guard_missing_selections() {
    use crate::state::{ProjectEntry, install::Action};

    let cfg = TempConfigGuard::new("plugin-scopes");
    let mut app = Cockpit::boot_with_config_path(Some(cfg.path.clone()));
    let root = cfg.path.parent().unwrap().join("workspace");
    fs::create_dir_all(&root).unwrap();
    app.projects.push(ProjectEntry::new(
        "workspace",
        root.to_string_lossy(),
        false,
    ));
    let _ = app.update(Message::OpenInstallPreview);
    let _ = app.update(Message::ReviewProjectScope);
    assert_eq!(app.view, MainView::InstallPreview);
    let _ = app.update(Message::Install(Action::Scope(Some(
        InjectionMode::LocalOverlay,
    ))));
    let _ = app.update(Message::Install(Action::Host(PlatformTarget::ClaudeCode)));
    assert!(!app.install.ready());
    assert_eq!(app.projects[0].injection_mode, InjectionMode::TeamCommitted);
    let _ = app.update(Message::ReviewProjectScope);
    assert_eq!(app.view, MainView::DiffAndSync);
    assert_eq!(app.projects[0].injection_mode, InjectionMode::LocalOverlay);
    assert_eq!(app.projects[0].target_platform, PlatformTarget::ClaudeCode);
    app.projects[0].selected_ids.insert("missing::skill".into());
    let _ = app.update(Message::OpenInstallPreview);
    let _ = app.update(Message::Install(Action::Scope(Some(
        InjectionMode::TeamCommitted,
    ))));
    let _ = app.update(Message::Install(Action::Host(PlatformTarget::Codex)));
    let _ = app.update(Message::ReviewProjectScope);
    assert_eq!(app.view, MainView::DiffAndSync);
    assert_eq!(app.projects[0].injection_mode, InjectionMode::LocalOverlay);
    assert_eq!(app.projects[0].target_platform, PlatformTarget::ClaudeCode);
    assert!(app.projects[0].last_report.is_none());
    app.run_injection(false);
    assert!(app.projects[0].last_multi_report.is_none());
    assert_eq!(fs::read_dir(root).unwrap().count(), 0);
}

#[test]
fn issue_205_budget_parity_external_drift_gateway_roots_and_utf8_truncate() {
    use crate::state::{ComponentSyncState, ProjectEntry, install::Action};

    // 1. UTF-8 truncate compares character count, not byte index.
    let multibyte = "ééééé ééééé ééééé";
    let truncated = crate::views::truncate(multibyte, 12);
    assert!(truncated.ends_with("..."));
    assert!(truncated.chars().count() <= 15);
    assert_ne!(truncated, "ééééé...");

    // 2. Managed skill Tier-3 references count toward BudgetSummary & over_budget.
    let cfg = TempConfigGuard::new("issue-205");
    let base = cfg.path.parent().unwrap();
    let src_dir = base.join("src-a");
    let skill_dir = src_dir.join("skills/alpha");
    fs::create_dir_all(skill_dir.join("references")).unwrap();
    fs::write(
        skill_dir.join("SKILL.md"),
        "---\nname: alpha\ndescription: Alpha skill\n---\nShort body.\n",
    )
    .unwrap();
    fs::write(skill_dir.join("references/deep.md"), "word ".repeat(200)).unwrap();

    let project_dir = base.join("proj");
    let external_dir = base.join("ext");
    fs::create_dir_all(&project_dir).unwrap();
    fs::create_dir_all(&external_dir).unwrap();

    let mut app = Cockpit::boot_with_config_path(Some(cfg.path.clone()));
    app.sources.push(crate::config::SourceConfig {
        id: "src-a".into(),
        provider: pa_core::ProviderKind::Local,
        location: src_dir.to_string_lossy().into_owned(),
        git_ref: None,
        pinned_sha: None,
        enabled: true,
    });
    let mut proj = ProjectEntry::new("proj", project_dir.to_string_lossy(), false);
    proj.target_platform = PlatformTarget::ClaudeCode;
    proj.member_folders
        .push(external_dir.to_string_lossy().into_owned());
    proj.selected_ids.insert("src-a::alpha".into());
    app.projects.push(proj);
    app.active_project_idx = 0;
    app.reload_all_sources();

    app.include_tier3 = false;
    app.refresh_derived_caches();
    let without_t3 = app.preview_cache.budget.total_active_tokens;

    app.include_tier3 = true;
    app.refresh_derived_caches();
    let with_t3 = app.preview_cache.budget.total_active_tokens;
    assert!(
        with_t3 > without_t3,
        "expected Tier-3 tokens in total_active_tokens"
    );
    app.projects[0].budget_limit = without_t3 + 1;
    app.refresh_derived_caches();
    assert!(app.preview_cache.budget.over_budget);

    // 3. Manage scope handoff syncs active project target instead of defaulting to Codex.
    assert_eq!(app.install.target, app.default_platform);
    let _ = app.update(Message::OpenInstallPreview);
    assert_eq!(app.install.target, PlatformTarget::ClaudeCode);
    let _ = app.update(Message::Install(Action::Host(PlatformTarget::Antigravity)));
    assert_eq!(app.projects[0].target_platform, PlatformTarget::ClaudeCode);

    // 4. External member-folder drift is visible even when last_multi_report is None.
    app.run_injection(false);
    let ext_skill = external_dir.join(".claude/skills/alpha/SKILL.md");
    assert!(ext_skill.is_file());
    fs::write(&ext_skill, "externally modified").unwrap();
    app.projects[0].last_multi_report = None;
    app.projects[0].refresh_disk_sync_cache();
    app.refresh_derived_caches();
    assert_eq!(
        app.component_sync_state(
            &app.projects[0],
            "src-a",
            "alpha",
            Some(ComponentKind::Skill)
        ),
        ComponentSyncState::Conflict
    );

    // 5. McpGateway skill from an unsynced source stays Staged.
    app.projects[0].injection_strategy = pa_core::InjectionStrategy::McpGateway;
    app.run_injection(false);
    let src_b = base.join("src-b");
    let skill_b = src_b.join("skills/beta");
    fs::create_dir_all(&skill_b).unwrap();
    fs::write(
        skill_b.join("SKILL.md"),
        "---\nname: beta\ndescription: Beta skill\n---\nBeta.\n",
    )
    .unwrap();
    app.sources.push(crate::config::SourceConfig {
        id: "src-b".into(),
        provider: pa_core::ProviderKind::Local,
        location: src_b.to_string_lossy().into_owned(),
        git_ref: None,
        pinned_sha: None,
        enabled: true,
    });
    app.reload_all_sources();
    app.projects[0].selected_ids.insert("src-b::beta".into());
    app.projects[0].last_multi_report = None;
    app.projects[0].refresh_disk_sync_cache();
    app.refresh_derived_caches();
    assert_eq!(
        app.component_sync_state(
            &app.projects[0],
            "src-b",
            "beta",
            Some(ComponentKind::Skill)
        ),
        ComponentSyncState::Staged
    );
}

#[test]
fn overlay_ownership_is_independent_for_matching_and_new_targets() {
    let cfg = TempConfigGuard::new("overlay-ownership");
    let base = cfg.path.parent().unwrap();
    let src = base.join("source");
    let primary = base.join("primary");
    let member = base.join("member");
    let rel = ".claude/skills/demo/SKILL.md";
    let body = "---\nname: demo\ndescription: Demo\n---\nOriginal\n";
    let upstream = src.join("skills/demo/SKILL.md");
    write_test_file(&upstream, body);
    write_test_file(&primary.join(rel), body);
    let mcp = r#"{"mcpServers":{"custom":{"command":"echo","args":[]}}}"#;
    write_test_file(&primary.join(".mcp.json"), mcp);
    write_test_file(&src.join("mcp/custom.json"), mcp);
    write_test_file(
        &src.join("plugin-source.json"),
        r#"{
        "name":"fixture","version":"1.0.0","description":"Fixture",
        "targets":{"claude-code":{}},
        "components":[
            {"id":"demo","kind":"skill","path":"skills/demo/SKILL.md"},
            {"id":"custom","kind":"mcp-server","path":"mcp/custom.json","platforms":["claude-code"]}
        ]
    }"#,
    );
    for folder in [&primary, &member] {
        fs::create_dir_all(folder.join(".git/info")).unwrap();
    }
    let mut app = Cockpit::boot_with_config_path(Some(cfg.path.clone()));
    app.sources.push(SourceConfig {
        id: "local".into(),
        provider: ProviderKind::Local,
        location: src.to_string_lossy().into_owned(),
        git_ref: None,
        enabled: true,
        pinned_sha: None,
    });
    let mut project = crate::state::ProjectEntry::new("demo", primary.to_string_lossy(), false);
    project.injection_mode = InjectionMode::LocalOverlay;
    project.target_platform = PlatformTarget::ClaudeCode;
    project
        .member_folders
        .push(member.to_string_lossy().into_owned());
    project
        .selected_ids
        .insert(make_selection_key("local", "demo"));
    project
        .selected_ids
        .insert(make_selection_key("local", "custom"));
    app.projects.push(project);
    app.reload_all_sources();
    app.run_injection(false);
    assert_eq!(fs::read_to_string(member.join(rel)).unwrap(), body);
    assert_eq!(app.projects[0].overlay_hashes.len(), 1);
    assert!(app.projects[0].overlay_hashes[member.to_str().unwrap()].contains_key(rel));
    let config_key = pa_core::encode_overlay_config_key(".mcp.json", "/mcpServers/custom");
    assert!(app.projects[0].overlay_hashes[member.to_str().unwrap()].contains_key(&config_key));
    let changed = body.replace("Original", "Updated");
    fs::write(upstream, &changed).unwrap();
    app.reload_all_sources();
    app.run_injection(false);
    assert_eq!(fs::read_to_string(primary.join(rel)).unwrap(), body);
    assert_eq!(fs::read_to_string(member.join(rel)).unwrap(), changed);
    app.projects[0].selected_ids.clear();
    app.run_injection(false);
    assert!(app.projects[0].overlay_hashes.is_empty());
    assert!(!member.join(rel).exists());
    assert_eq!(fs::read_to_string(primary.join(".mcp.json")).unwrap(), mcp);
    assert!(
        !fs::read_to_string(member.join(".mcp.json"))
            .unwrap()
            .contains("custom")
    );
    assert_eq!(fs::read_to_string(primary.join(rel)).unwrap(), body);
}

#[test]
fn multifolder_failure_leaves_no_partial_sync_or_overlay_record() {
    let cfg = TempConfigGuard::new("failed-sync");
    let base = cfg.path.parent().unwrap();
    let src = base.join("source");
    let primary = base.join("primary");
    let member = base.join("member");
    let lock = member.join(pa_core::LOCKFILE_REL_PATH);
    write_test_file(&lock, "invalid JSON");
    write_test_file(
        &src.join("skills/demo/SKILL.md"),
        "---\nname: demo\ndescription: Demo\n---\nOriginal\n",
    );
    write_test_file(&src.join("skills/demo/references/deep.md"), "Reference");
    for root in [&primary, &member] {
        fs::create_dir_all(root.join(".git/info")).unwrap();
    }
    let mut app = Cockpit::boot_with_config_path(Some(cfg.path.clone()));
    app.sources = vec![SourceConfig {
        id: "local".into(),
        provider: ProviderKind::Local,
        location: src.to_string_lossy().into_owned(),
        git_ref: None,
        enabled: true,
        pinned_sha: None,
    }];
    let mut project = crate::state::ProjectEntry::new("demo", primary.to_string_lossy(), false);
    project.injection_mode = InjectionMode::TeamCommitted;
    project.target_platform = PlatformTarget::ClaudeCode;
    project
        .member_folders
        .push(member.to_string_lossy().into_owned());
    project
        .selected_ids
        .insert(make_selection_key("local", "demo"));
    app.projects.push(project);
    app.reload_all_sources();

    let check_clean = || {
        for root in [&primary, &member] {
            assert!(!root.join(".claude/skills/demo/SKILL.md").exists());
            assert!(!root.join(".claude/skills/demo/references/deep.md").exists());
            assert!(!root.join(".git/info/exclude").exists());
            assert!(!root.join(pa_core::MANIFEST_REL_PATH).exists());
        }
        assert!(!primary.join(pa_core::LOCKFILE_REL_PATH).exists());
    };
    app.run_injection(false);
    assert!(app.status_is_error && app.status_message.contains("lockfile"));
    assert_eq!(fs::read_to_string(&lock).unwrap(), "invalid JSON");
    check_clean();
    assert!(
        !primary.join(".claude").exists(),
        "preflight must precede writes"
    );

    // Make the final Cockpit settings save fail after both folders have synced.
    fs::remove_file(&lock).unwrap();
    app.projects[0].injection_mode = InjectionMode::LocalOverlay;
    app.config_path = Some(base.to_path_buf());
    app.run_injection(false);
    assert!(app.status_is_error && app.status_message.contains("Sync failed"));
    assert!(app.projects[0].overlay_hashes.is_empty());
    assert!(!lock.exists());
    check_clean();

    app.config_path = Some(cfg.path.clone());
    app.run_injection(false);
    assert!(!app.status_is_error, "{}", app.status_message);
    assert_eq!(app.projects[0].overlay_hashes.len(), 2);
    for root in [&primary, &member] {
        assert!(root.join(".claude/skills/demo/SKILL.md").is_file());
        assert!(
            root.join(".claude/skills/demo/references/deep.md")
                .is_file()
        );
    }
}

#[test]
#[cfg(target_os = "linux")]
fn manage_respects_default_platform_without_a_project_and_falls_back_for_cursor() {
    use crate::state::install::{Action, Pending};
    let cfg = TempConfigGuard::new("manage-default");
    let boot = || Cockpit::boot_with_config_path(Some(cfg.path.clone()));
    let mut app = boot();
    let _ = app.update(Message::SetDefaultPlatform(PlatformTarget::OpenCode));
    let mut app = boot();
    let _ = app.update(Message::OpenInstallPreview);
    assert_eq!(app.install.target, PlatformTarget::OpenCode);
    assert!(app.install.can_list() && !app.install.can_manage());
    let _ = app.update(Message::Install(Action::Scope(Some(
        InjectionMode::LocalOverlay,
    ))));
    let _ = app.update(Message::Install(Action::Host(PlatformTarget::Cursor)));
    let _ = app.update(Message::Install(Action::Scope(None)));
    assert_eq!(app.install.target, PlatformTarget::OpenCode);
    app.install.pending = Some(Pending::List);
    let _ = app.update(Message::SetDefaultPlatform(PlatformTarget::Antigravity));
    let _ = app.update(Message::OpenInstallPreview);
    assert_eq!(app.install.target, PlatformTarget::OpenCode);
    app.install.pending = None;
    let _ = app.update(Message::OpenInstallPreview);
    assert_eq!(app.install.target, PlatformTarget::Antigravity);
    assert!(app.install.package);
    let _ = app.update(Message::SetDefaultPlatform(PlatformTarget::Cursor));
    let _ = app.update(Message::OpenInstallPreview);
    assert_eq!(app.install.target, PlatformTarget::Codex);
    assert!(app.install.can_list() && !app.install.package);
}

#[test]
fn source_feedback_stays_in_the_form_until_corrected_or_dismissed() {
    let cfg = TempConfigGuard::new("source-feedback");
    let mut app = Cockpit::boot_with_config_path(Some(cfg.path.clone()));
    let count = app.sources.len();
    let _ = app.update(Message::OpenSettings(SettingsSection::GitCache));
    for (id, hint) in [
        ("BAD ID", "lowercase"),
        ("ecc", "already exists"),
        ("new", "path"),
    ] {
        let _ = app.update(Message::NewSourceIdChanged(id.into()));
        assert!(app.form_feedback.is_none());
        let _ = app.update(Message::AddSource);
        let _ = app.update(Message::WindowResized(960., 640.));
        assert_eq!(
            app.overlay,
            OverlayModal::Settings(SettingsSection::GitCache)
        );
        assert!(app.form_feedback.as_deref().unwrap().contains(hint));
        assert_eq!(app.sources.len(), count);
    }
    let _ = app.update(Message::DraftFolderPicked(None));
    assert!(app.form_feedback.as_deref().unwrap().contains("path"));
    let _ = app.update(Message::OpenSettings(SettingsSection::General));
    assert!(app.form_feedback.is_none());
    let _ = app.update(Message::OpenSettings(SettingsSection::GitCache));
    let _ = app.update(Message::AddSource);
    let _ = app.update(Message::DismissTop);
    assert!(app.form_feedback.is_none());
}

#[test]
fn create_project_feedback_handles_blank_duplicate_and_cancelled_folder_selection() {
    let cfg = TempConfigGuard::new("folder-feedback");
    let mut app = Cockpit::boot_with_config_path(Some(cfg.path.clone()));
    let _ = app.update(Message::OpenCreateProject);
    let _ = app.update(Message::DraftFolderPicked(None));
    assert!(app.form_feedback.as_deref().unwrap().contains("No folder"));
    let _ = app.update(Message::DraftFolderInputChanged("   ".into()));
    assert!(app.form_feedback.is_none());
    let _ = app.update(Message::AddDraftFolderFromInput);
    assert!(app.form_feedback.as_deref().unwrap().contains("path"));
    for _ in 0..2 {
        let _ = app.update(Message::DraftFolderInputChanged(cfg.folder("workspace")));
        let _ = app.update(Message::AddDraftFolderFromInput);
    }
    assert_eq!(app.draft_folders, [cfg.folder("workspace")]);
    assert_eq!(app.overlay, OverlayModal::CreateProject);
    assert!(app.form_feedback.as_deref().unwrap().contains("already"));
    let _ = app.update(Message::CloseOverlay);
    let _ = app.update(Message::DraftFolderPicked(Some("late".into())));
    assert!(app.form_feedback.is_none());
    assert_eq!(app.draft_folders, [cfg.folder("workspace")]);
}

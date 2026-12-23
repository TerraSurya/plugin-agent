mod config;
mod controls;
mod icons;
mod state;
mod theme;
mod views;

use iced::keyboard::key::{Code, Named, Physical};
use iced::{Element, Event, Subscription, Theme, event, keyboard};

use state::{Cockpit, Message};

pub fn main() -> iced::Result {
    iced::application(Cockpit::boot, Cockpit::update, view)
        .title(title)
        .theme(app_theme)
        .subscription(subscription)
        .window_size((1280.0, 800.0))
        .run()
}

fn title(_app: &Cockpit) -> String {
    String::from("Plugin Agent Cockpit")
}

fn app_theme(_app: &Cockpit) -> Theme {
    Theme::Dark
}

fn subscription(_app: &Cockpit) -> Subscription<Message> {
    event::listen_with(|evt, status, _id| {
        if let Event::Keyboard(keyboard::Event::KeyPressed {
            key,
            modified_key,
            physical_key,
            modifiers,
            ..
        }) = evt
        {
            map_shortcut(&modified_key, physical_key, modifiers, status)
                .or_else(|| map_shortcut(&key, physical_key, modifiers, status))
        } else {
            None
        }
    })
}

fn map_shortcut(
    key: &keyboard::Key,
    physical_key: Physical,
    modifiers: keyboard::Modifiers,
    status: event::Status,
) -> Option<Message> {
    if matches!(key, keyboard::Key::Named(Named::Escape))
        || matches!(physical_key, Physical::Code(Code::Escape))
    {
        return Some(Message::DismissTop);
    }

    if modifiers.command() && !modifiers.alt() {
        if let keyboard::Key::Character(ch) = key {
            match ch.as_str().to_ascii_lowercase().as_str() {
                "b" | "\u{02}" => return Some(Message::ToggleSidebar),
                "," => return Some(Message::ToggleSettings),
                "f" | "k" | "\u{06}" | "\u{0b}" => return Some(Message::FocusSearch),
                "n" | "\u{0e}" => return Some(Message::OpenCreateProject),
                _ => {}
            }
        }
        if let Physical::Code(code) = physical_key {
            return match code {
                Code::KeyB => Some(Message::ToggleSidebar),
                Code::Comma => Some(Message::ToggleSettings),
                Code::KeyF | Code::KeyK => Some(Message::FocusSearch),
                Code::KeyN => Some(Message::OpenCreateProject),
                _ => None,
            };
        }
    }

    if status == event::Status::Ignored && modifiers.alt() && !modifiers.command() {
        return match key {
            keyboard::Key::Named(Named::ArrowLeft) => Some(Message::NavigateBack),
            keyboard::Key::Named(Named::ArrowRight) => Some(Message::NavigateForward),
            _ => None,
        };
    }

    None
}

fn view(app: &Cockpit) -> Element<'_, Message> {
    views::root_view(app)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    use pa_adapters::{DiscoveredComponent, UpstreamIndex};
    use pa_core::{ComponentKind, ProviderKind, RiskTier};

    use crate::config::{expand_tilde, load_config};
    use crate::state::{
        BreakdownCategory, Cockpit, CreateProjectTab, MainView, Message, OverlayModal,
        SettingsSection,
    };

    struct TempConfigGuard {
        path: PathBuf,
    }

    impl TempConfigGuard {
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
        let _ = app.update(Message::DraftFolderInputChanged("/tmp/pa-persist-a".into()));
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
    fn switches_views_and_manages_pinned_projects() {
        let cfg = TempConfigGuard::new("views-and-pins");
        let mut app = Cockpit::boot_with_config_path(Some(cfg.path.clone()));
        assert_eq!(app.view, MainView::PluginsCatalog);
        assert!(app.projects.is_empty());

        // Create two test projects
        let _ = app.update(Message::OpenCreateProject);
        let _ = app.update(Message::DraftFolderInputChanged("/tmp/pa-proj-one".into()));
        let _ = app.update(Message::AddDraftFolderFromInput);
        let _ = app.update(Message::ConfirmCreateProject);

        let _ = app.update(Message::OpenCreateProject);
        let _ = app.update(Message::DraftFolderInputChanged("/tmp/pa-proj-two".into()));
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
            .join("plugins");

        let _ = app.update(Message::SourcePathChanged(
            plugins_dir.to_string_lossy().into_owned(),
        ));
        let _ = app.update(Message::ReloadSource);
        assert!(app.index.as_ref().is_some_and(|i| !i.components.is_empty()));

        let _ = app.update(Message::OpenCreateProject);
        assert_eq!(app.overlay, OverlayModal::CreateProject);
        assert_eq!(app.create_tab, CreateProjectTab::LocalMachine);

        let _ = app.update(Message::DraftFolderInputChanged("/tmp/pa-v21-demo".into()));
        let _ = app.update(Message::AddDraftFolderFromInput);
        let _ = app.update(Message::DraftFolderInputChanged(
            "/tmp/pa-v21-member".into(),
        ));
        let _ = app.update(Message::AddDraftFolderFromInput);
        let _ = app.update(Message::ConfirmCreateProject);

        let created = app.active_project().expect("created project");
        assert_eq!(created.name, "pa-v21-demo");
        assert_eq!(created.member_folders, vec!["/tmp/pa-v21-member"]);
        assert_eq!(app.view, MainView::ProjectOverview);

        // Toggle breakdown accordion & run dry-run
        let _ = app.update(Message::ToggleBreakdown(BreakdownCategory::Skills));
        assert_eq!(app.expanded_breakdown, Some(BreakdownCategory::Skills));

        let _ = app.update(Message::RequestToggleComponent("artcraft-gridcraft".into()));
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
        app.inspected_id = Some("demo".into());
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
        let _ = app.update(Message::DismissTop);
        assert_eq!(app.overlay, OverlayModal::None);
        assert_eq!(app.inspected_id.as_deref(), Some("demo"));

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
        }
    }

    #[test]
    fn toggles_catalog_filter_and_filters_by_kind() {
        let cfg = TempConfigGuard::new("catalog-filter");
        let mut app = Cockpit::boot_with_config_path(Some(cfg.path.clone()));
        app.index = Some(UpstreamIndex {
            schema_version: 1,
            source_id: String::from("test-src"),
            source_url: String::from("https://example.invalid/repo.git"),
            git_ref: String::from("main"),
            commit_sha: Some(String::from("1234567890abcdef")),
            components: vec![
                make_component("skill-a", ComponentKind::Skill),
                make_component("rule-a", ComponentKind::Rule),
                make_component("agent-a", ComponentKind::Agent),
                make_component("hook-a", ComponentKind::Hook),
                make_component("cmd-a", ComponentKind::Command),
                make_component("mcp-a", ComponentKind::McpServer),
            ],
        });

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
        let _ = app.update(Message::DraftFolderInputChanged("/tmp/pa-ctrl-one".into()));
        let _ = app.update(Message::AddDraftFolderFromInput);
        let _ = app.update(Message::ConfirmCreateProject);

        let _ = app.update(Message::OpenCreateProject);
        let _ = app.update(Message::DraftFolderInputChanged("/tmp/pa-ctrl-two".into()));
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

        // BudgetLimitChanged updates input, active project, and persisted default
        let _ = app.update(Message::BudgetLimitChanged("32000".into()));
        assert_eq!(app.budget_limit_input, "32000");
        assert_eq!(app.active_project().expect("active").budget_limit, 32_000);
        let saved = load_config(&cfg.path).expect("persisted budget");
        assert_eq!(saved.default_budget_limit, 32_000);
    }
}

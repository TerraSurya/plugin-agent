mod controls;
mod icons;
mod state;
mod theme;
mod views;

use iced::{Element, Theme};

use state::{Cockpit, Message};

pub fn main() -> iced::Result {
    iced::application(Cockpit::boot, Cockpit::update, view)
        .title(title)
        .theme(app_theme)
        .window_size((1280.0, 800.0))
        .run()
}

fn title(_app: &Cockpit) -> String {
    String::from("Plugin Agent Cockpit")
}

fn app_theme(_app: &Cockpit) -> Theme {
    Theme::Dark
}

fn view(app: &Cockpit) -> Element<'_, Message> {
    views::root_view(app)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use crate::state::{
        BreakdownCategory, Cockpit, CreateProjectTab, MainView, Message, OverlayModal,
        SettingsSection,
    };

    #[test]
    fn switches_views_and_manages_pinned_projects() {
        let mut app = Cockpit::boot();
        assert_eq!(app.view, MainView::PluginsCatalog);
        assert!(app.projects[0].pinned);

        app.update(Message::OpenPluginsInstalled);
        assert_eq!(app.view, MainView::PluginsInstalled);

        app.update(Message::SelectProject(0));
        assert_eq!(app.view, MainView::ProjectOverview);

        // Toggle pin via context menu
        app.update(Message::OpenProjectContextMenu(0));
        assert_eq!(app.overlay, OverlayModal::ProjectContextMenu(0));
        app.update(Message::TogglePinProject(0));
        assert!(!app.projects[0].pinned);
        assert_eq!(app.overlay, OverlayModal::None);

        // Delete confirm modal removes registration only
        let before = app.projects.len();
        app.update(Message::PromptDeleteProject(before - 1));
        assert_eq!(app.overlay, OverlayModal::DeleteProjectConfirm(before - 1));
        app.update(Message::ConfirmDeleteProject(before - 1));
        assert_eq!(app.projects.len(), before - 1);
    }

    #[test]
    fn creates_project_via_modal_and_computes_stacked_context_cost() {
        let mut app = Cockpit::boot();
        let plugins_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|p| p.parent())
            .expect("workspace root")
            .join("plugins");

        app.update(Message::SourcePathChanged(
            plugins_dir.to_string_lossy().into_owned(),
        ));
        app.update(Message::ReloadSource);
        assert!(app.index.as_ref().is_some_and(|i| !i.components.is_empty()));

        app.update(Message::OpenCreateProject);
        assert_eq!(app.overlay, OverlayModal::CreateProject);
        assert_eq!(app.create_tab, CreateProjectTab::LocalMachine);

        app.update(Message::DraftFolderInputChanged("/tmp/pa-v21-demo".into()));
        app.update(Message::AddDraftFolderFromInput);
        app.update(Message::DraftFolderInputChanged(
            "/tmp/pa-v21-member".into(),
        ));
        app.update(Message::AddDraftFolderFromInput);
        app.update(Message::ConfirmCreateProject);

        let created = app.active_project().expect("created project");
        assert_eq!(created.name, "pa-v21-demo");
        assert_eq!(created.member_folders, vec!["/tmp/pa-v21-member"]);
        assert_eq!(app.view, MainView::ProjectOverview);

        // Toggle breakdown accordion & run dry-run
        app.update(Message::ToggleBreakdown(BreakdownCategory::Skills));
        assert_eq!(app.expanded_breakdown, Some(BreakdownCategory::Skills));

        app.update(Message::RequestToggleComponent("artcraft-gridcraft".into()));
        let (_, budget, breakdown) = app.compute_preview();
        assert!(budget.total_active_tokens > 0);
        assert!(breakdown.skills_tokens > 0);

        app.update(Message::ComputeDryRun);
        assert!(
            app.active_project()
                .and_then(|p| p.last_report.as_ref())
                .is_some_and(|r| r.dry_run && !r.written_files.is_empty())
        );

        app.update(Message::OpenSettings(SettingsSection::General));
        assert_eq!(
            app.overlay,
            OverlayModal::Settings(SettingsSection::General)
        );
        app.update(Message::CloseOverlay);
        assert_eq!(app.overlay, OverlayModal::None);
    }
}

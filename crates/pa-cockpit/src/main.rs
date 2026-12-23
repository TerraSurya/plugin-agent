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
        let mut app = Cockpit::boot();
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

        let mut app = Cockpit::boot();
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
}

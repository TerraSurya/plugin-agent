//! Antigravity-aligned v2.1 views, right inspector drawer, popovers, and modals.

mod badges;
mod banners;
mod catalog;
mod diff;
mod inspector;
mod install;
mod installed;
mod inventory;
mod modals;
mod project;
mod settings;
mod settings_sections;
mod shell;
#[cfg(test)]
pub(crate) use shell::truncate;

use iced::widget::{Space, button, column, container, row, scrollable, text};
use iced::{Alignment, Element, Length};

use crate::icons;
use crate::state::{Cockpit, MainView, Message, OverlayModal};
use crate::theme;

use catalog::plugins_catalog_view;
use diff::diff_sync_view;
use inspector::right_sidebar_pane;
use installed::plugins_installed_view;
use inventory::project_injected_view;
use modals::overlay_view;
use project::project_workspace_view;
use shell::{icon_btn, sidebar_rail, status_toast_bar};

#[cfg(test)]
pub(crate) use modals::matching_settings_sections;

const CONTENT_MAX_W: f32 = 820.0;

pub fn root_view(app: &Cockpit) -> Element<'_, Message> {
    let budget = app.preview_cache.budget.clone();
    let breakdown = app.preview_cache.breakdown.clone();

    let mut shell = row![]
        .spacing(8)
        .padding(iced::Padding {
            top: 8.0,
            right: 8.0,
            bottom: 8.0,
            left: if app.sidebar_collapsed { 8.0 } else { 0.0 },
        })
        .height(Length::Fill);

    if !app.sidebar_collapsed {
        shell = shell.push(sidebar_rail(app));
    }

    let inner_main: Element<'_, Message> = match app.view {
        MainView::PluginsCatalog => plugins_catalog_view(app),
        MainView::PluginsInstalled => plugins_installed_view(app),
        MainView::InstallPreview => install::view(app),
        MainView::ProjectOverview => project_workspace_view(app, budget, breakdown),
        MainView::ProjectInjected => project_injected_view(app, budget),
        MainView::DiffAndSync => diff_sync_view(app, budget),
    };

    let main_scroll = scrollable(
        container(
            container(inner_main)
                .max_width(CONTENT_MAX_W)
                .width(Length::Fill),
        )
        .center_x(Length::Fill)
        .padding([16, 32]),
    )
    .height(Length::Fill);

    let toast_bar: Option<Element<'_, Message>> = status_toast_bar(app);

    let mut top_bar_row = row![].spacing(6).align_y(Alignment::Center);
    if app.sidebar_collapsed {
        top_bar_row = top_bar_row
            .push(
                button(
                    row![
                        icons::icon(icons::SIDEBAR_TOGGLE, 14.0, theme::palette().fg_muted),
                        text("Sidebar").size(12).color(theme::palette().fg_muted),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                )
                .padding([5, 10])
                .style(theme::ghost_button)
                .on_press(Message::ToggleSidebar),
            )
            .push(icon_btn(
                icons::ARROW_LEFT,
                14.0,
                if app.nav_back.is_empty() {
                    theme::palette().fg_subtle
                } else {
                    theme::palette().fg_muted
                },
                Message::NavigateBack,
                "Navigate back (Alt+Left)",
            ))
            .push(icon_btn(
                icons::ARROW_RIGHT,
                14.0,
                if app.nav_forward.is_empty() {
                    theme::palette().fg_subtle
                } else {
                    theme::palette().fg_muted
                },
                Message::NavigateForward,
                "Navigate forward (Alt+Right)",
            ));
    }
    top_bar_row = top_bar_row.push(Space::new().width(Length::Fill));
    if !app.right_sidebar_open {
        top_bar_row = top_bar_row.push(icon_btn(
            icons::SIDEBAR_TOGGLE,
            14.0,
            theme::palette().fg_muted,
            Message::ToggleRightSidebar,
            "Open right sidebar (Ctrl+Shift+B)",
        ));
    }
    top_bar_row = top_bar_row.push(icon_btn(
        icons::MORE_VERTICAL,
        14.0,
        theme::palette().fg_muted,
        Message::OpenWorkspaceMenu,
        "Workspace actions",
    ));

    let center_top_bar = container(top_bar_row).padding(iced::Padding {
        top: 10.0,
        right: 16.0,
        bottom: 0.0,
        left: 16.0,
    });

    let mut main_col = column![center_top_bar].spacing(0);
    main_col = main_col.push(main_scroll);
    if let Some(toast) = toast_bar {
        main_col = main_col.push(toast);
    }
    let main_body: Element<'_, Message> = main_col.into();

    let main_canvas = container(main_body)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(theme::inset_canvas_style);

    shell = shell.push(main_canvas);

    if app.right_sidebar_open {
        shell = shell.push(right_sidebar_pane(app));
    }

    let base = container(shell)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(theme::chrome_bg);

    if app.overlay == OverlayModal::None {
        return base.into();
    }

    let overlay_layer = overlay_view(app);
    iced::widget::stack![base, overlay_layer].into()
}

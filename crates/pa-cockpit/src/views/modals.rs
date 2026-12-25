//! Overlay dispatcher, workspace overflow, project context, create-project, group-stage, and confirmation modals.

use iced::widget::{
    Space, button, column, container, mouse_area, row, scrollable, text, text_input,
};
use iced::{Alignment, Color, Element, Length};

use crate::controls::pill;
use crate::icons;
use crate::state::{Cockpit, CreateProjectTab, Message, OverlayModal, SettingsSection};
use crate::theme;

use super::settings::settings_modal;
use super::shell::{icon_btn, thin_divider};

pub(super) fn overlay_view(app: &Cockpit) -> Element<'_, Message> {
    let content: Element<'_, Message> = match &app.overlay {
        OverlayModal::None => Space::new().into(),
        OverlayModal::Settings(sec) => settings_modal(app, *sec),
        OverlayModal::CreateProject => create_project_modal(app),
        OverlayModal::ProjectContextMenu(idx) => project_context_menu(app, *idx),
        OverlayModal::WorkspaceMenu => workspace_overflow_menu(app),
        OverlayModal::DeleteProjectConfirm(idx) => delete_confirm_modal(app, *idx),
        OverlayModal::Tier1Approval(id) => risk_modal(
            app.viewport_size.0,
            "TIER 1 · EXECUTABLE",
            theme::TIER1_AMBER,
            "Approve executable script or hook?",
            "This item contains executable code. Inspect its source before enabling it in this project.",
            id,
            "Approve & Enable",
            Message::ApproveTier1(id.clone()),
        ),
        OverlayModal::Tier2Bootstrap(id) => risk_modal(
            app.viewport_size.0,
            "TIER 2 · EXTERNAL RUNTIME",
            theme::TIER2_RED,
            "Enable isolated external runtime?",
            "External runtimes are never vendored silently and run only with explicit env allowlists.",
            id,
            "Enable Once",
            Message::ApproveTier2(id.clone()),
        ),
        OverlayModal::GroupStageConfirm(preview) => group_stage_modal(app.viewport_size.0, preview),
    };

    let backdrop_dismissible = matches!(
        app.overlay,
        OverlayModal::Settings(_)
            | OverlayModal::CreateProject
            | OverlayModal::ProjectContextMenu(_)
            | OverlayModal::WorkspaceMenu
    );

    let absorbed_content: Element<'_, Message> = if backdrop_dismissible {
        mouse_area(content).on_press(Message::Noop).into()
    } else {
        content
    };

    let is_context_menu = matches!(app.overlay, OverlayModal::ProjectContextMenu(_));
    let is_workspace_menu = matches!(app.overlay, OverlayModal::WorkspaceMenu);
    let backdrop: Element<'_, Message> = if is_context_menu {
        // Anchor project popover near the sidebar rail without a harsh full-screen dim.
        let top_offset = (app.viewport_size.1 * 0.24).clamp(120.0, 220.0);
        let left_offset = if app.sidebar_collapsed {
            16.0
        } else {
            ((app.viewport_size.0 * 0.22).clamp(210.0, 252.0) - 24.0).max(16.0)
        };
        container(absorbed_content)
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(iced::Padding {
                top: top_offset,
                right: 16.0,
                bottom: 16.0,
                left: left_offset,
            })
            .style(|_| container::Style {
                background: Some(iced::Background::Color(Color {
                    a: 0.28,
                    ..theme::BACKDROP
                })),
                ..Default::default()
            })
            .into()
    } else if is_workspace_menu {
        let right_offset = if app.right_sidebar_open {
            let pane_w = if app.right_sidebar_expanded {
                (app.viewport_size.0 * 0.40).clamp(360.0, 540.0)
            } else {
                (app.viewport_size.0 * 0.28).clamp(260.0, 360.0)
            };
            pane_w + 24.0
        } else {
            24.0
        };
        container(row![Space::new().width(Length::Fill), absorbed_content])
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(iced::Padding {
                top: 46.0,
                right: right_offset,
                bottom: 16.0,
                left: 16.0,
            })
            .style(|_| container::Style {
                background: Some(iced::Background::Color(Color {
                    a: 0.22,
                    ..theme::BACKDROP
                })),
                ..Default::default()
            })
            .into()
    } else {
        container(absorbed_content)
            .width(Length::Fill)
            .height(Length::Fill)
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .style(theme::backdrop_style)
            .into()
    };

    if backdrop_dismissible {
        mouse_area(backdrop).on_press(Message::CloseOverlay).into()
    } else {
        backdrop
    }
}

pub(super) fn workspace_overflow_menu<'a>(app: &'a Cockpit) -> Element<'a, Message> {
    let menu_item = |ic, label: &'a str, msg: Message| -> Element<'a, Message> {
        button(
            row![
                icons::icon(ic, 14.0, theme::FG_MUTED),
                text(label).size(12).color(theme::FG),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        )
        .padding([8, 12])
        .width(Length::Fill)
        .style(theme::ghost_button)
        .on_press(msg)
        .into()
    };

    let right_lbl = if app.right_sidebar_open {
        "Hide Right Sidebar"
    } else {
        "Show Right Sidebar"
    };

    container(
        column![
            menu_item(icons::DIFF_SPLIT, "Preview Dry-Run", Message::ComputeDryRun),
            menu_item(icons::UPLOAD_SYNC, "Apply Atomic Sync", Message::ApplySync,),
            menu_item(
                icons::REFRESH_SHA,
                "Refresh Inventory",
                Message::ReloadSource,
            ),
            menu_item(icons::DIFF_SPLIT, "Open Diff & Sync", Message::OpenDiffView),
            thin_divider(),
            menu_item(
                icons::SIDEBAR_TOGGLE,
                right_lbl,
                Message::ToggleRightSidebar,
            ),
            menu_item(
                icons::SETTINGS,
                "Workspace Settings",
                Message::OpenSettings(SettingsSection::General),
            ),
        ]
        .spacing(2),
    )
    .padding([6, 4])
    .width(Length::Fixed(224.0))
    .style(theme::popover_style)
    .into()
}

pub(super) fn project_context_menu<'a>(app: &'a Cockpit, idx: usize) -> Element<'a, Message> {
    let pinned = app.projects.get(idx).is_some_and(|p| p.pinned);
    let menu_item = |ic, label: &'a str, danger: bool, msg: Message| -> Element<'a, Message> {
        button(
            row![
                icons::icon(
                    ic,
                    14.0,
                    if danger {
                        theme::DANGER_FG
                    } else {
                        theme::FG_MUTED
                    }
                ),
                text(label)
                    .size(12)
                    .color(if danger { theme::DANGER_FG } else { theme::FG }),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        )
        .padding([8, 12])
        .width(Length::Fill)
        .style(if danger {
            theme::ghost_danger_button
        } else {
            theme::ghost_button
        })
        .on_press(msg)
        .into()
    };

    container(
        column![
            menu_item(
                if pinned { icons::PIN_OFF } else { icons::PIN },
                if pinned {
                    "Unpin Project"
                } else {
                    "Pin Project"
                },
                false,
                Message::TogglePinProject(idx),
            ),
            menu_item(
                icons::COPY,
                "Copy Project Name",
                false,
                Message::CopyProjectName(idx)
            ),
            menu_item(
                icons::SETTINGS,
                "Project Settings",
                false,
                Message::OpenSettings(SettingsSection::Project(idx)),
            ),
            menu_item(
                icons::FOLDER,
                "Show in File Manager",
                false,
                Message::OpenFileManager(idx)
            ),
            thin_divider(),
            menu_item(
                icons::TRASH,
                "Delete Project",
                true,
                Message::PromptDeleteProject(idx)
            ),
            thin_divider(),
            menu_item(icons::CLOSE, "Close Menu", false, Message::CloseOverlay),
        ]
        .spacing(2),
    )
    .padding([6, 4])
    .width(Length::Fixed(240.0))
    .style(theme::popover_style)
    .into()
}

pub(super) fn create_project_modal(app: &Cockpit) -> Element<'_, Message> {
    let local_active = app.create_tab == CreateProjectTab::LocalMachine;

    let tabs = container(
        row![
            button(
                row![
                    icons::icon(
                        icons::MONITOR,
                        14.0,
                        if local_active {
                            theme::FG
                        } else {
                            theme::FG_MUTED
                        }
                    ),
                    text("Local Machine").size(12).color(if local_active {
                        theme::FG
                    } else {
                        theme::FG_MUTED
                    }),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .padding([7, 12])
            .width(Length::FillPortion(1))
            .style(theme::segmented_item_button(local_active))
            .on_press(Message::SelectCreateTab(CreateProjectTab::LocalMachine)),
            button(
                row![
                    icons::icon(icons::CLOUD, 14.0, theme::FG_SUBTLE),
                    text("Remote").size(12).color(theme::FG_SUBTLE),
                    pill("Planned", theme::TRACK_BG, theme::FG_SUBTLE, None),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .padding([7, 12])
            .width(Length::FillPortion(1))
            .style(theme::segmented_item_button(!local_active))
            .on_press(Message::SelectCreateTab(CreateProjectTab::Remote)),
        ]
        .spacing(2),
    )
    .padding(2)
    .width(Length::Fill)
    .style(theme::segmented_track_style);

    let body: Element<'_, Message> = if local_active {
        let mut folders_col = column![].spacing(8);
        if !app.draft_folders.is_empty() {
            let mut card = column![].spacing(0);
            for (i, f) in app.draft_folders.iter().enumerate() {
                if i > 0 {
                    card = card.push(thin_divider());
                }
                let (b_lbl, (bg, fg)) = if i == 0 {
                    ("Primary", theme::PILL_GLOBAL)
                } else {
                    ("Member", theme::PILL_LOCAL)
                };
                card = card.push(
                    container(
                        row![
                            icons::icon(
                                if i == 0 {
                                    icons::FOLDER_PRIMARY
                                } else {
                                    icons::FOLDER
                                },
                                14.0,
                                theme::FG
                            ),
                            text(f).size(12).color(theme::FG).width(Length::Fill),
                            pill(b_lbl, bg, fg, None),
                            icon_btn(
                                icons::CLOSE,
                                12.0,
                                theme::FG_SUBTLE,
                                Message::RemoveDraftFolder(i),
                                "Remove folder",
                            ),
                        ]
                        .spacing(8)
                        .align_y(Alignment::Center),
                    )
                    .padding([10, 12]),
                );
            }
            folders_col = folders_col.push(
                container(card)
                    .width(Length::Fill)
                    .style(theme::grouped_card_style),
            );
        }

        folders_col = folders_col.push(
            button(
                row![
                    icons::icon(icons::PLUS, 14.0, theme::FG),
                    text("Add Folder").size(12).color(theme::FG),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .padding([11, 14])
            .width(Length::Fill)
            .style(theme::modal_add_folder_button)
            .on_press(Message::PickDraftFolderNative),
        );

        folders_col = folders_col.push(
            row![
                text_input("Or paste folder path...", &app.draft_folder_input)
                    .on_input(Message::DraftFolderInputChanged)
                    .on_submit(Message::AddDraftFolderFromInput)
                    .padding([7, 10])
                    .size(12)
                    .width(Length::Fill)
                    .style(theme::plain_input),
                button(text("Add").size(11))
                    .padding([7, 12])
                    .style(theme::secondary_button)
                    .on_press(Message::AddDraftFolderFromInput),
            ]
            .spacing(8),
        );
        column![
            text("Select Folder(s)").size(12).color(theme::FG),
            folders_col,
        ]
        .spacing(8)
        .into()
    } else {
        container(
            column![
                icons::icon(icons::CLOUD, 22.0, theme::FG_SUBTLE),
                text("Remote workspaces are planned").size(13).color(theme::FG),
                text("Follow the architectural RFC in GitHub Discussion #58 (SSH / Git-backed / Devcontainer).")
                    .size(11)
                    .color(theme::FG_MUTED),
            ]
            .spacing(6)
            .align_x(Alignment::Center),
        )
        .padding(20)
        .width(Length::Fill)
        .center_x(Length::Fill)
        .style(theme::grouped_card_style)
        .into()
    };

    let footer = if app.draft_folders.is_empty() {
        row![
            text("Remote workspace RFC: Discussion #58")
                .size(10)
                .color(theme::FG_SUBTLE),
            Space::new().width(Length::Fill),
            button(text("Skip").size(12))
                .padding([7, 14])
                .style(theme::secondary_button)
                .on_press(Message::CloseOverlay),
        ]
        .align_y(Alignment::Center)
    } else {
        row![
            text("Folder 1 becomes Primary target")
                .size(10)
                .color(theme::FG_SUBTLE),
            Space::new().width(Length::Fill),
            button(text("Cancel").size(12))
                .padding([7, 10])
                .style(theme::ghost_button)
                .on_press(Message::CloseOverlay),
            button(text("Create Project").size(12))
                .padding([7, 14])
                .style(theme::primary_button)
                .on_press(Message::ConfirmCreateProject),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
    };

    let modal_w = (app.viewport_size.0 - 32.0).clamp(320.0, 460.0);
    let modal_max_h = (app.viewport_size.1 - 32.0).max(280.0);
    container(scrollable(
        column![
            row![
                text("Create Project").size(15).color(theme::FG),
                Space::new().width(Length::Fill),
                icon_btn(
                    icons::CLOSE,
                    15.0,
                    theme::FG_SUBTLE,
                    Message::CloseOverlay,
                    "Close (Esc)",
                ),
            ]
            .align_y(Alignment::Center),
            tabs,
            body,
            footer,
        ]
        .spacing(14),
    ))
    .padding(20)
    .width(Length::Fixed(modal_w))
    .max_height(modal_max_h)
    .style(theme::modal_style(theme::POPOVER_BORDER))
    .into()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SettingsNavMatches {
    pub general: bool,
    pub safety: Vec<SettingsSection>,
    pub git_cache: bool,
    pub projects: Vec<usize>,
}

pub(crate) fn matching_settings_sections(app: &Cockpit) -> SettingsNavMatches {
    let q = app.settings_search.trim().to_ascii_lowercase();
    let matches_query = |label: &str| q.is_empty() || label.to_ascii_lowercase().contains(&q);

    let general = matches_query("General");
    let safety = [
        ("Defaults", SettingsSection::Defaults),
        ("Permissions & Tiers", SettingsSection::Permissions),
        ("Context Limits", SettingsSection::TokenLimits),
    ]
    .into_iter()
    .filter(|(label, _)| matches_query(label))
    .map(|(_, sec)| sec)
    .collect();
    let git_cache = matches_query("Git & Cache") || matches_query("Sources");
    let projects = app
        .projects
        .iter()
        .enumerate()
        .filter(|(_, p)| matches_query(&p.name))
        .map(|(idx, _)| idx)
        .collect();

    SettingsNavMatches {
        general,
        safety,
        git_cache,
        projects,
    }
}

pub(super) fn group_stage_modal<'a>(
    viewport_w: f32,
    preview: &'a crate::state::GroupStagePreview,
) -> Element<'a, Message> {
    let mut details = column![
        text(format!(
            "Stage {} compatible component(s) from '{}'",
            preview.candidate_keys.len(),
            preview.label
        ))
        .size(15)
        .color(theme::FG),
        text(format!(
            "Token delta: +~{} tok · Projected: {} / {} tok",
            preview.incremental_tokens, preview.projected_total_tokens, preview.budget_limit
        ))
        .size(12)
        .color(if preview.over_budget {
            theme::TIER2_RED
        } else {
            theme::FG_MUTED
        }),
    ]
    .spacing(8);

    if preview.over_budget {
        details = details.push(pill(
            "OVER TOKEN BUDGET — Review before staging",
            theme::PILL_DANGER.0,
            theme::PILL_DANGER.1,
            None,
        ));
    }
    if !preview.skipped_unsupported.is_empty() {
        details = details.push(
            text(format!(
                "Skipping unsupported: {}",
                preview.skipped_unsupported.join(", ")
            ))
            .size(11)
            .color(theme::FG_MUTED),
        );
    }
    if !preview.tier1_or_higher_ids.is_empty() {
        details = details.push(
            text(format!(
                "Includes Tier 1/2 executable/runtime item(s): {}",
                preview.tier1_or_higher_ids.join(", ")
            ))
            .size(11)
            .color(theme::TIER1_AMBER),
        );
    }
    if !preview.collision_ids.is_empty() {
        details = details.push(
            text(format!(
                "Cross-source slug collision(s): {}",
                preview.collision_ids.join(", ")
            ))
            .size(11)
            .color(theme::TIER2_RED),
        );
    }

    details = details.push(
        row![
            Space::new().width(Length::Fill),
            button(text("Cancel").size(12))
                .padding([7, 14])
                .style(theme::secondary_button)
                .on_press(Message::CloseOverlay),
            button(text("Stage Group").size(12))
                .padding([7, 14])
                .style(theme::primary_button)
                .on_press(Message::ConfirmStageGroup(preview.group_key.clone())),
        ]
        .spacing(8),
    );

    let width = (viewport_w - 48.0).clamp(320.0, 520.0);
    container(details)
        .padding(20)
        .width(Length::Fixed(width))
        .style(theme::modal_style(theme::BORDER))
        .into()
}

pub(super) fn delete_confirm_modal<'a>(app: &'a Cockpit, idx: usize) -> Element<'a, Message> {
    let name = app
        .projects
        .get(idx)
        .map(|p| p.name.as_str())
        .unwrap_or("project");
    let modal_w = (app.viewport_size.0 - 32.0).clamp(300.0, 440.0);
    container(
        column![
            row![
                pill("DESTRUCTIVE · REGISTRATION ONLY", theme::PILL_DANGER.0, theme::PILL_DANGER.1, Some(theme::TIER2_RED)),
                Space::new().width(Length::Fill),
                icon_btn(
                    icons::CLOSE,
                    14.0,
                    theme::FG_SUBTLE,
                    Message::CloseOverlay,
                    "Close (Esc)",
                ),
            ]
            .align_y(Alignment::Center),
            text(format!("Remove '{name}' from Cockpit?")).size(15).color(theme::FG),
            text("This only removes the project entry from pa-cockpit. Your actual folders and files on disk are NEVER deleted.")
                .size(12)
                .color(theme::FG_MUTED),
            row![
                Space::new().width(Length::Fill),
                button(text("Cancel").size(12))
                    .padding([8, 14])
                    .style(theme::secondary_button)
                    .on_press(Message::CloseOverlay),
                button(text("Delete Project").size(12))
                    .padding([8, 14])
                    .style(theme::danger_button)
                    .on_press(Message::ConfirmDeleteProject(idx)),
            ]
            .spacing(10),
        ]
        .spacing(12),
    )
    .padding(20)
    .width(Length::Fixed(modal_w))
    .style(theme::modal_style(theme::TIER2_RED))
    .into()
}

#[allow(clippy::too_many_arguments)]
pub(super) fn risk_modal<'a>(
    viewport_w: f32,
    badge: &'a str,
    accent: Color,
    title: &'a str,
    body: &'a str,
    item_id: &'a str,
    confirm_label: &'a str,
    on_confirm: Message,
) -> Element<'a, Message> {
    let (bg, fg) = if accent == theme::TIER1_AMBER {
        theme::PILL_WARN
    } else {
        theme::PILL_DANGER
    };
    let modal_w = (viewport_w - 32.0).clamp(300.0, 460.0);
    container(
        column![
            row![
                pill(badge, bg, fg, Some(accent)),
                Space::new().width(Length::Fill),
                icon_btn(
                    icons::CLOSE,
                    14.0,
                    theme::FG_SUBTLE,
                    Message::CloseOverlay,
                    "Close (Esc)",
                ),
            ]
            .align_y(Alignment::Center),
            text(title).size(15).color(theme::FG),
            text(body).size(12).color(theme::FG_MUTED),
            container(
                row![
                    icons::icon(icons::WARNING_TRIANGLE, 14.0, accent),
                    text(format!("component: {item_id}"))
                        .size(11)
                        .color(theme::FG_SOFT),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .padding(12)
            .width(Length::Fill)
            .style(theme::code_box_style),
            row![
                Space::new().width(Length::Fill),
                button(text("Cancel").size(12))
                    .padding([8, 14])
                    .style(theme::secondary_button)
                    .on_press(Message::CloseOverlay),
                button(text(confirm_label).size(12))
                    .padding([8, 14])
                    .style(if accent == theme::TIER1_AMBER {
                        theme::primary_button
                    } else {
                        theme::danger_button
                    })
                    .on_press(on_confirm),
            ]
            .spacing(10),
        ]
        .spacing(12),
    )
    .padding(20)
    .width(Length::Fixed(modal_w))
    .style(theme::modal_style(accent))
    .into()
}

//! Overlay dispatcher, workspace overflow, project context, create-project, group-stage, and confirmation modals.

use crate::focus::button;
use iced::widget::{Space, column, container, mouse_area, row, scrollable, text, text_input};
use iced::{Alignment, Color, Element, Length};

use crate::controls::pill;
use crate::icons;
use crate::state::{Cockpit, Message, OverlayModal, SettingsSection};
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
            theme::palette().tier1_amber,
            "Approve executable script or hook?",
            "This item contains executable code. Inspect its source before enabling it in this project.",
            id,
            "Approve & Enable",
            Message::ApproveTier1(id.clone()),
        ),
        OverlayModal::Tier2Bootstrap(id) => risk_modal(
            app.viewport_size.0,
            "TIER 2 · EXTERNAL RUNTIME",
            theme::palette().tier2_red,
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
        let left_offset = if !app.rail_visible() && !app.panes.projects {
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
                    ..theme::palette().backdrop
                })),
                ..Default::default()
            })
            .into()
    } else if is_workspace_menu {
        let right_offset = if app.editor_visible() && !app.panes.menu_left {
            app.editor_width() + 32.
        } else {
            24.
        };
        let mut menu = row![];
        if !app.panes.menu_left {
            menu = menu.push(Space::new().width(Length::Fill));
        }
        container(menu.push(absorbed_content))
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
                    ..theme::palette().backdrop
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
                icons::icon(ic, 14.0, theme::palette().fg_muted),
                text(label).size(12).color(theme::palette().fg),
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

    let right_lbl = if app.editor_visible() {
        "Hide Right Sidebar"
    } else {
        "Show Right Sidebar"
    };

    container(
        column![
            menu_item(icons::DIFF_SPLIT, "Preview Dry-Run", Message::ComputeDryRun),
            menu_item(icons::UPLOAD_SYNC, "Apply Atomic Sync", Message::ApplySync,),
            menu_item(icons::REFRESH_SHA, "Reload Sources", Message::ReloadSource,),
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
                        theme::palette().danger_fg
                    } else {
                        theme::palette().fg_muted
                    }
                ),
                text(label).size(12).color(if danger {
                    theme::palette().danger_fg
                } else {
                    theme::palette().fg
                }),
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
    let mut folders_col = column![].spacing(8);
    if !app.draft_folders.is_empty() {
        let mut card = column![].spacing(0);
        for (i, f) in app.draft_folders.iter().enumerate() {
            if i > 0 {
                card = card.push(thin_divider());
            }
            let (b_lbl, (bg, fg)) = if i == 0 {
                ("Primary", theme::palette().pill_global)
            } else {
                ("Member", theme::palette().pill_local)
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
                            theme::palette().fg
                        ),
                        text(f)
                            .size(12)
                            .color(theme::palette().fg)
                            .width(Length::Fill),
                        pill(b_lbl, bg, fg, None),
                        icon_btn(
                            icons::CLOSE,
                            12.0,
                            theme::palette().fg_subtle,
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
                icons::icon(icons::PLUS, 14.0, theme::palette().fg),
                text("Add Folder").size(12).color(theme::palette().fg),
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

    if let Some(message) = app.form_feedback.as_deref() {
        folders_col = folders_col.push(super::banners::form_feedback(message));
    }
    let body: Element<'_, Message> = column![
        text_input("Project name (defaults to folder name)", &app.draft_name)
            .size(12)
            .padding(8)
            .style(theme::plain_input)
            .on_input(Message::DraftNameChanged),
        text("Select Local Folder(s)")
            .size(12)
            .color(theme::palette().fg),
        folders_col,
    ]
    .spacing(8)
    .into();

    let footer = if app.draft_folders.is_empty() && app.draft_folder_input.trim().is_empty() {
        row![
            text("Local multi-folder workspaces")
                .size(10)
                .color(theme::palette().fg_subtle),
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
                .color(theme::palette().fg_subtle),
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
                text("Create Project").size(15).color(theme::palette().fg),
                Space::new().width(Length::Fill),
                icon_btn(
                    icons::CLOSE,
                    15.0,
                    theme::palette().fg_subtle,
                    Message::CloseOverlay,
                    "Close (Esc)",
                ),
            ]
            .align_y(Alignment::Center),
            body,
            footer,
        ]
        .spacing(14),
    ))
    .padding(20)
    .width(Length::Fixed(modal_w))
    .max_height(modal_max_h)
    .style(theme::modal_style(theme::palette().popover_border))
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
        .color(theme::palette().fg),
        text(format!(
            "Token delta: +~{} tok · Projected: {} / {} tok",
            preview.incremental_tokens, preview.projected_total_tokens, preview.budget_limit
        ))
        .size(12)
        .color(if preview.over_budget {
            theme::palette().tier2_red
        } else {
            theme::palette().fg_muted
        }),
    ]
    .spacing(8);

    if preview.over_budget {
        details = details.push(pill(
            "OVER TOKEN BUDGET — Review before staging",
            theme::palette().pill_danger.0,
            theme::palette().pill_danger.1,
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
            .color(theme::palette().fg_muted),
        );
    }
    if !preview.tier1_or_higher_ids.is_empty() {
        details = details.push(
            text(format!(
                "Includes Tier 1/2 executable/runtime item(s): {}",
                preview.tier1_or_higher_ids.join(", ")
            ))
            .size(11)
            .color(theme::palette().tier1_amber),
        );
    }
    if !preview.collision_ids.is_empty() {
        details = details.push(
            text(format!(
                "Cross-source slug collision(s): {}",
                preview.collision_ids.join(", ")
            ))
            .size(11)
            .color(theme::palette().tier2_red),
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
        .style(theme::modal_style(theme::palette().border))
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
                pill("DESTRUCTIVE · REGISTRATION ONLY", theme::palette().pill_danger.0, theme::palette().pill_danger.1, Some(theme::palette().tier2_red)),
                Space::new().width(Length::Fill),
                icon_btn(
                    icons::CLOSE,
                    14.0,
                    theme::palette().fg_subtle,
                    Message::CloseOverlay,
                    "Close (Esc)",
                ),
            ]
            .align_y(Alignment::Center),
            text(format!("Remove '{name}' from Cockpit?")).size(15).color(theme::palette().fg),
            text("This only removes the project entry from pa-cockpit. Your actual folders and files on disk are NEVER deleted.")
                .size(12)
                .color(theme::palette().fg_muted),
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
    .style(theme::modal_style(theme::palette().tier2_red))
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
    let (bg, fg) = if accent == theme::palette().tier1_amber {
        theme::palette().pill_warn
    } else {
        theme::palette().pill_danger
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
                    theme::palette().fg_subtle,
                    Message::CloseOverlay,
                    "Close (Esc)",
                ),
            ]
            .align_y(Alignment::Center),
            text(title).size(15).color(theme::palette().fg),
            text(body).size(12).color(theme::palette().fg_muted),
            container(
                row![
                    icons::icon(icons::WARNING_TRIANGLE, 14.0, accent),
                    text(format!("component: {item_id}"))
                        .size(11)
                        .color(theme::palette().fg_soft),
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
                    .style(if accent == theme::palette().tier1_amber {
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

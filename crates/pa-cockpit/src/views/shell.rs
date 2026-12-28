//! Left sidebar rail, project tree items, status toast bar, and shared icon/divider primitives.

use std::collections::BTreeSet;

use crate::focus::button;
use iced::widget::{
    Space, column, container, mouse_area, row, rule, scrollable, text, text_input, tooltip,
};
use iced::{Alignment, Color, Element, Length};
use pa_core::ProviderKind;

use crate::controls::{dot_label, with_tooltip};
use crate::icons;
use crate::state::{
    Cockpit, InspectedTarget, MainView, Message, OverlayModal, SIDEBAR_FILTER_ID, SettingsSection,
};
use crate::theme;

use super::badges::component_kind_label;
use super::project::project_diff_label;

pub(super) fn sidebar_rail(app: &Cockpit) -> Element<'_, Message> {
    let micro_toolbar = row![
        icons::app_mark(20.0),
        icon_btn(
            icons::CHEVRON_DOWN,
            11.0,
            theme::palette().fg_muted,
            Message::RailMenu,
            "Workspace actions",
        ),
        Space::new().width(Length::Fill),
        icon_btn(
            icons::SIDEBAR_TOGGLE,
            14.0,
            theme::palette().fg_muted,
            Message::ToggleSidebar,
            "Toggle sidebar (Ctrl+B)",
        ),
        icon_btn(
            icons::ARROW_LEFT,
            14.0,
            if app.nav_back.is_empty() {
                theme::palette().fg_subtle
            } else {
                theme::palette().fg_muted
            },
            Message::NavigateBack,
            "Navigate back (Alt+Left)",
        ),
        icon_btn(
            icons::ARROW_RIGHT,
            14.0,
            if app.nav_forward.is_empty() {
                theme::palette().fg_subtle
            } else {
                theme::palette().fg_muted
            },
            Message::NavigateForward,
            "Navigate forward (Alt+Right)",
        ),
        icon_btn(
            icons::SEARCH,
            14.0,
            theme::palette().fg_muted,
            Message::FocusSearch,
            "Focus search (Ctrl+K)",
        ),
    ]
    .spacing(3)
    .align_y(Alignment::Center);

    let new_project_cta = button(
        row![
            icons::icon(icons::PLUS, 14.0, theme::palette().fg_soft),
            text("New Project").size(13).color(theme::palette().fg_soft),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .padding([8, 12])
    .width(Length::Fill)
    .style(theme::outlined_cta_button)
    .on_press(Message::OpenCreateProject);

    let in_plugins = matches!(
        app.view,
        MainView::PluginsCatalog | MainView::PluginsInstalled | MainView::InstallPreview
    );
    let in_diff = app.view == MainView::DiffAndSync;

    let mut col = column![
        micro_toolbar,
        new_project_cta,
        column![
            nav_row(
                icons::DIFF_SPLIT,
                "Sync & Diff",
                in_diff,
                Message::OpenDiffView
            ),
            nav_row(
                icons::PLUGINS_GRID,
                "Plugins",
                in_plugins,
                Message::OpenPluginsCatalog
            ),
        ]
        .spacing(2),
    ]
    .spacing(10);

    let mut scroll_col = column![].spacing(10);
    let filter_q = app.sidebar_filter_query.trim().to_ascii_lowercase();

    // Pinned section
    scroll_col = scroll_col.push(section_header(
        if app.pinned_expanded {
            "Pinned  ⌄"
        } else {
            "Pinned  ›"
        },
        Message::TogglePinnedSection,
        Some((
            icons::FILTER,
            Message::ToggleSidebarFilter,
            "Filter sidebar projects & skills",
        )),
    ));
    if app.sidebar_filter_open {
        scroll_col = scroll_col.push(
            text_input("Filter projects or skills...", &app.sidebar_filter_query)
                .id(iced::widget::Id::new(SIDEBAR_FILTER_ID))
                .on_input(Message::SidebarFilterChanged)
                .padding([5, 8])
                .size(11)
                .width(Length::Fill)
                .style(theme::plain_input),
        );
    }
    if app.pinned_expanded {
        let mut pinned_list = column![].spacing(2);
        for (idx, p) in app.projects.iter().enumerate().filter(|(_, p)| p.pinned) {
            if let Some(el) = project_sidebar_item(app, idx, p, &filter_q) {
                pinned_list = pinned_list.push(el);
            }
        }
        scroll_col = scroll_col.push(pinned_list);
    }

    // Projects section (unpinned)
    scroll_col = scroll_col.push(section_header(
        if app.projects_expanded {
            "Projects  ⌄"
        } else {
            "Projects  ›"
        },
        Message::ToggleProjectsSection,
        Some((
            icons::PLUS,
            Message::OpenCreateProject,
            "Create new project (Ctrl+N)",
        )),
    ));
    if app.projects_expanded {
        let mut proj_list = column![].spacing(2);
        let unpinned: Vec<_> = app
            .projects
            .iter()
            .enumerate()
            .filter(|(_, p)| !p.pinned)
            .collect();
        if unpinned.is_empty() {
            let empty_lbl = if app.projects.is_empty() {
                "  No projects yet"
            } else {
                "  All projects pinned"
            };
            proj_list = proj_list.push(text(empty_lbl).size(11).color(theme::palette().fg_subtle));
        } else {
            let mut shown = 0usize;
            for (idx, p) in unpinned {
                if let Some(el) = project_sidebar_item(app, idx, p, &filter_q) {
                    proj_list = proj_list.push(el);
                    shown += 1;
                }
            }
            if shown == 0 && !filter_q.is_empty() {
                proj_list = proj_list.push(
                    text("  No matching projects")
                        .size(11)
                        .color(theme::palette().fg_subtle),
                );
            }
        }
        scroll_col = scroll_col.push(proj_list);
    }

    // Sources section
    scroll_col = scroll_col.push(section_header(
        if app.sources_expanded {
            "Sources  ⌄"
        } else {
            "Sources  ›"
        },
        Message::ToggleSourcesSection,
        Some((
            icons::REFRESH_SHA,
            Message::ReloadSource,
            "Reload all sources",
        )),
    ));
    if app.sources_expanded {
        let mut src_col = column![].spacing(2);
        for src in &app.sources {
            let indexed = src.enabled && app.source_indices.contains_key(&src.id);
            let dot_color = if indexed {
                theme::palette().cat_skills
            } else {
                theme::palette().fg_subtle
            };
            let fetching = app.in_flight_git_fetches.contains(&src.id);
            let sha_text = if fetching {
                String::from("Fetching...")
            } else if !src.enabled {
                String::from("disabled")
            } else if let Some(idx) = app.source_indices.get(&src.id) {
                if let Some(sha) = idx.commit_sha.as_deref() {
                    format!("@ {}", pa_core::truncate_prefix(sha, 7))
                } else {
                    String::from("local")
                }
            } else if src.provider == ProviderKind::Git {
                String::from("not fetched")
            } else {
                String::from("offline")
            };
            let action_msg = if src.provider == ProviderKind::Git {
                Message::FetchGitSource(src.id.clone())
            } else {
                Message::ReloadSource
            };
            src_col = src_col.push(
                container(
                    row![
                        container(dot_label(dot_color, format!("{} · {sha_text}", src.id)))
                            .width(Length::Fill),
                        icon_btn_opt(
                            icons::REFRESH_SHA,
                            12.0,
                            theme::palette().fg_subtle,
                            (!fetching).then_some(action_msg),
                            "Fetch / reload source",
                        ),
                    ]
                    .spacing(4)
                    .align_y(Alignment::Center),
                )
                .padding([2, 8]),
            );
        }
        scroll_col = scroll_col.push(src_col);
    }

    col = col.push(
        scrollable(container(scroll_col).padding(iced::Padding::default().right(10)))
            .id("rail-scroll")
            .height(Length::Fill),
    );

    // Pinned Settings footer (status/toast lives in the main canvas strip so it stays visible when collapsed)
    col = col.push(nav_row(
        icons::SETTINGS,
        "Settings",
        matches!(app.overlay, OverlayModal::Settings(_)),
        Message::OpenSettings(SettingsSection::General),
    ));

    let sidebar_w = (app.viewport_size.0 * 0.22).clamp(210.0, 252.0);
    container(col)
        .padding([12, 12])
        .width(Length::Fixed(sidebar_w))
        .height(Length::Fill)
        .style(theme::chrome_bg)
        .into()
}

pub(super) fn status_toast_bar(app: &Cockpit) -> Option<Element<'_, Message>> {
    if (app.status_dismissed || app.status_message.trim().is_empty()) && app.busy_task.is_none() {
        return None;
    }

    let is_busy = app.busy_task.is_some();
    let display_text = app
        .busy_task
        .as_deref()
        .unwrap_or(app.status_message.as_str());
    let (dot_color, text_color, bg_color, border_color) = if app.status_is_error && !is_busy {
        (
            theme::palette().tier2_red,
            theme::palette().danger_fg,
            theme::palette().danger_bg,
            theme::palette().tier2_red,
        )
    } else if is_busy {
        (
            theme::palette().link_blue,
            theme::palette().fg_soft,
            theme::palette().elevated,
            theme::palette().border_strong,
        )
    } else {
        (
            theme::palette().cat_skills,
            theme::palette().fg_muted,
            theme::palette().chrome,
            theme::palette().border_subtle,
        )
    };

    Some(
        container(
            row![
                container(Space::new())
                    .width(Length::Fixed(7.0))
                    .height(Length::Fixed(7.0))
                    .style(theme::bar_seg_style(dot_color, true)),
                text(display_text)
                    .size(11)
                    .color(text_color)
                    .width(Length::Fill),
                (!is_busy).then(|| icon_btn(
                    icons::CLOSE,
                    12.0,
                    theme::palette().fg_subtle,
                    Message::DismissStatus,
                    "Dismiss status message",
                )),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .padding([7, 14])
        .width(Length::Fill)
        .style(move |_| iced::widget::container::Style {
            background: Some(iced::Background::Color(bg_color)),
            border: iced::Border {
                color: border_color,
                width: 1.0,
                radius: iced::border::bottom(14),
            },
            ..Default::default()
        })
        .into(),
    )
}

pub(super) fn project_sidebar_item<'a>(
    app: &'a Cockpit,
    idx: usize,
    p: &'a crate::state::ProjectEntry,
    filter_q: &str,
) -> Option<Element<'a, Message>> {
    let is_active = matches!(
        app.view,
        MainView::ProjectOverview | MainView::ProjectInjected | MainView::DiffAndSync
    ) && app.active_project_idx == idx;
    let is_hovered = app.hovered_project == Some(idx);
    let is_expanded = app.expanded_sidebar_projects.contains(&idx);

    let mut child_items: Vec<(String, String, InspectedTarget)> = Vec::new();
    let mut seen_ids = BTreeSet::new();
    for entry in &p.cached_inventory.components {
        if seen_ids.insert(entry.id.clone()) {
            child_items.push((
                entry.id.clone(),
                component_kind_label(entry.kind).to_string(),
                InspectedTarget::Inventory {
                    folder_root: entry.folder_root.clone(),
                    relative_path: entry.relative_path.clone(),
                },
            ));
        }
    }
    for sel_key in &p.selected_ids {
        let comp = app.resolve_component(sel_key).map(|(_, _, _, c)| c);
        let display_id = comp
            .map(|c| c.id.clone())
            .unwrap_or_else(|| sel_key.clone());
        if seen_ids.insert(display_id.clone()) {
            let tag = comp
                .map(|c| component_kind_label(c.kind).to_string())
                .unwrap_or_else(|| String::from("Staged"));
            child_items.push((display_id, tag, InspectedTarget::Catalog(sel_key.clone())));
        }
    }

    let name_matches = filter_q.is_empty() || p.name.to_ascii_lowercase().contains(filter_q);
    if !filter_q.is_empty() && !name_matches {
        child_items.retain(|(label, _, _)| label.to_ascii_lowercase().contains(filter_q));
        if child_items.is_empty() {
            return None;
        }
    }

    let folder_icon = if is_active {
        icons::FOLDER_PRIMARY
    } else {
        icons::FOLDER
    };
    let expand = button(
        text(if is_expanded { "⌄" } else { "›" })
            .size(11)
            .color(theme::palette().fg_subtle),
    )
    .padding([1, 4])
    .style(theme::ghost_button)
    .on_press(Message::ToggleProjectExpand(idx));
    let select = button(
        row![
            icons::icon(
                folder_icon,
                14.0,
                if is_active {
                    theme::palette().fg
                } else {
                    theme::palette().fg_muted
                }
            ),
            text(&p.name)
                .size(12)
                .color(if is_active {
                    theme::palette().fg
                } else {
                    theme::palette().fg_muted
                })
                .width(Length::Fill),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    )
    .padding([5, 6])
    .width(Length::Fill)
    .style(theme::nav_item_button(is_active))
    .id(if is_active {
        "active-project"
    } else {
        "project-row"
    })
    .on_press(Message::SelectProject(idx));
    let mut item_row = row![expand, select].align_y(Alignment::Center);

    if is_hovered || is_active {
        item_row = item_row.push(icon_btn(
            icons::MORE_VERTICAL,
            13.0,
            theme::palette().fg_muted,
            Message::OpenProjectContextMenu(idx),
            "Project actions",
        ));
        item_row = item_row.push(icon_btn(
            icons::PLUS,
            13.0,
            theme::palette().fg_muted,
            Message::QuickAddToProject(idx),
            "Stage components from Catalog",
        ));
    }

    let main_btn = mouse_area(item_row)
        .on_enter(Message::HoverProject(Some(idx)))
        .on_exit(Message::HoverProject(None));

    if !is_expanded && filter_q.is_empty() {
        return Some(main_btn.into());
    }

    let total_components = p.selected_ids.len() + p.cached_inventory.native_unmanaged_count();
    let mut sub = column![
        sub_link(
            "Overview & Folders",
            theme::palette().fg_muted,
            Message::OpenProjectSub(idx, MainView::ProjectOverview),
        ),
        sub_link(
            format!("Components ({total_components})"),
            theme::palette().fg_subtle,
            Message::OpenProjectSub(idx, MainView::ProjectInjected),
        ),
        sub_link(
            format!("Pending {}", project_diff_label(app, p)),
            theme::palette().link_blue,
            Message::OpenProjectSub(idx, MainView::DiffAndSync),
        ),
    ]
    .spacing(2);

    let show_all = app.expanded_sidebar_more.contains(&idx);
    let total_children = child_items.len();
    let visible_limit = if show_all {
        total_children
    } else {
        total_children.min(5)
    };
    for (label, meta_tag, target) in child_items.into_iter().take(visible_limit) {
        let is_item_inspected = app.active_project_idx == idx
            && app.inspected_id.as_ref().is_some_and(|t| t == &target);
        sub = sub.push(
            button(
                row![
                    text(truncate(&label, 20))
                        .size(11)
                        .color(if is_item_inspected {
                            theme::palette().fg
                        } else {
                            theme::palette().fg_soft
                        })
                        .width(Length::Fill),
                    text(meta_tag).size(10).color(theme::palette().fg_subtle),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .padding([3, 6])
            .width(Length::Fill)
            .style(theme::borderless_row_button(is_item_inspected))
            .on_press(Message::OpenProjectSidebarItem {
                project_idx: idx,
                target,
            }),
        );
    }
    if total_children > 5 {
        let remaining = total_children - 5;
        let more_lbl = if show_all {
            String::from("Show less")
        } else {
            format!("Show {remaining} More")
        };
        sub = sub.push(
            button(text(more_lbl).size(11).color(theme::palette().fg_subtle))
                .padding([2, 6])
                .style(theme::ghost_button)
                .on_press(Message::ToggleProjectShowMore(idx)),
        );
    }

    let sub_container = sub.padding(iced::Padding {
        top: 2.0,
        right: 0.0,
        bottom: 2.0,
        left: 22.0,
    });

    Some(column![main_btn, sub_container].spacing(2).into())
}

pub(super) fn sub_link<'a>(
    label: impl Into<String>,
    color: Color,
    msg: Message,
) -> Element<'a, Message> {
    button(text(label.into()).size(11).color(color))
        .padding([3, 6])
        .style(theme::ghost_button)
        .on_press(msg)
        .into()
}

pub(super) fn section_header<'a>(
    label: &'a str,
    on_toggle: Message,
    action: Option<(&'static [u8], Message, &'static str)>,
) -> Element<'a, Message> {
    let mut r = row![
        button(text(label).size(11).color(theme::palette().fg_subtle))
            .padding([3, 4])
            .style(theme::ghost_button)
            .on_press(on_toggle),
        Space::new().width(Length::Fill),
    ]
    .align_y(Alignment::Center);
    if let Some((action_icon, on_action, tip)) = action {
        r = r.push(icon_btn(
            action_icon,
            13.0,
            theme::palette().fg_subtle,
            on_action,
            tip,
        ));
    }
    r.into()
}

pub(super) fn nav_row<'a>(
    icon_bytes: &'static [u8],
    label: &'a str,
    active: bool,
    msg: Message,
) -> Element<'a, Message> {
    button(
        row![
            icons::icon(
                icon_bytes,
                15.0,
                if active {
                    theme::palette().fg
                } else {
                    theme::palette().fg_muted
                }
            ),
            text(label).size(13).color(if active {
                theme::palette().fg
            } else {
                theme::palette().fg_muted
            }),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .padding([8, 10])
    .width(Length::Fill)
    .style(theme::nav_item_button(active))
    .on_press(msg)
    .into()
}

pub(super) fn icon_btn<'a>(
    bytes: &'static [u8],
    size: f32,
    color: Color,
    msg: Message,
    tip: impl Into<String>,
) -> Element<'a, Message> {
    icon_btn_opt(bytes, size, color, Some(msg), tip)
}

pub(super) fn icon_btn_opt<'a>(
    bytes: &'static [u8],
    size: f32,
    color: Color,
    msg: Option<Message>,
    tip: impl Into<String>,
) -> Element<'a, Message> {
    let mut btn = button(icons::icon(bytes, size, color))
        .padding(4)
        .style(theme::ghost_button);
    if let Some(m) = msg {
        btn = btn.on_press(m);
    }
    with_tooltip(btn, tip, tooltip::Position::Bottom)
}

pub(super) fn thin_divider<'a>() -> Element<'a, Message> {
    rule::horizontal(1)
        .style(|_| rule::Style {
            color: theme::palette().border_subtle,
            radius: 0.0.into(),
            fill_mode: rule::FillMode::Full,
            snap: true,
        })
        .into()
}

pub(crate) fn truncate(s: &str, max_chars: usize) -> String {
    let char_count = s.chars().count();
    if char_count <= max_chars {
        return s.to_string();
    }
    let slice: String = s.chars().take(max_chars).collect();
    let trimmed = slice
        .rfind(' ')
        .filter(|&idx| slice[..idx].chars().count() > max_chars / 2)
        .map(|idx| &slice[..idx])
        .unwrap_or(slice.as_str())
        .trim_end_matches([',', '.', ';', ':', '-', ' ']);
    format!("{trimmed}...")
}

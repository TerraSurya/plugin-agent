//! Antigravity-aligned v2.1 views, right inspector drawer, popovers, and modals.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use iced::widget::{
    Space, button, column, container, mouse_area, row, rule, scrollable, text, text_editor,
    text_input, tooltip,
};
use iced::{Alignment, Color, Element, Length};
use pa_adapters::{DiscoveredComponent, adapter_for};
use pa_core::{
    BudgetWarning, ComponentKind, ComponentOwnership, FolderRole, InjectionMode, InjectionStrategy,
    MemberFolderKind, NativeCollisionKind, NativeCollisionWarning, NativeComponentEntry,
    PlatformTarget, ProviderKind, RiskTier, SKILL_BODY_LINE_WARN_THRESHOLD, SyncActionKind,
};

use crate::config::expand_tilde;
use crate::controls::{
    compact_segmented_switcher, dot_label, pill, progress_bar, segmented_switcher,
    selectable_mode_card, source_tile, stacked_progress_bar, toggle_switch, with_tooltip,
};
use crate::icons;
use crate::state::{
    BreakdownCategory, CATALOG_SEARCH_ID, CategoryBreakdown, Cockpit, ComponentSyncState,
    CreateProjectTab, InspectedFileState, InspectedTarget, InventoryOriginFilter,
    InventoryPlatformFilter, MainView, Message, OverlayModal, RIGHT_SEARCH_ID, SETTINGS_SEARCH_ID,
    SIDEBAR_FILTER_ID, SettingsSection, entry_collisions, entry_has_conflict,
    folder_attribution_label, inventory_folder_options, make_selection_key,
};
use crate::theme;

const CONTENT_MAX_W: f32 = 820.0;

pub fn root_view(app: &Cockpit) -> Element<'_, Message> {
    let preview = app.preview_cache.graph_preview.clone();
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
                        icons::icon(icons::SIDEBAR_TOGGLE, 14.0, theme::FG_MUTED),
                        text("Sidebar").size(12).color(theme::FG_MUTED),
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
                    theme::FG_SUBTLE
                } else {
                    theme::FG_MUTED
                },
                Message::NavigateBack,
                "Navigate back (Alt+Left)",
            ))
            .push(icon_btn(
                icons::ARROW_RIGHT,
                14.0,
                if app.nav_forward.is_empty() {
                    theme::FG_SUBTLE
                } else {
                    theme::FG_MUTED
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
            theme::FG_MUTED,
            Message::ToggleRightSidebar,
            "Open right sidebar (Ctrl+Shift+B)",
        ));
    }
    top_bar_row = top_bar_row.push(icon_btn(
        icons::MORE_VERTICAL,
        14.0,
        theme::FG_MUTED,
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
        shell = shell.push(right_sidebar_pane(app, preview));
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

fn sidebar_rail(app: &Cockpit) -> Element<'_, Message> {
    let micro_toolbar = row![
        icons::app_mark(20.0),
        icon_btn(
            icons::CHEVRON_DOWN,
            11.0,
            theme::FG_MUTED,
            Message::OpenWorkspaceMenu,
            "Workspace switcher & quick actions",
        ),
        Space::new().width(Length::Fill),
        icon_btn(
            icons::SIDEBAR_TOGGLE,
            14.0,
            theme::FG_MUTED,
            Message::ToggleSidebar,
            "Toggle sidebar (Ctrl+B)",
        ),
        icon_btn(
            icons::ARROW_LEFT,
            14.0,
            if app.nav_back.is_empty() {
                theme::FG_SUBTLE
            } else {
                theme::FG_MUTED
            },
            Message::NavigateBack,
            "Navigate back (Alt+Left)",
        ),
        icon_btn(
            icons::ARROW_RIGHT,
            14.0,
            if app.nav_forward.is_empty() {
                theme::FG_SUBTLE
            } else {
                theme::FG_MUTED
            },
            Message::NavigateForward,
            "Navigate forward (Alt+Right)",
        ),
        icon_btn(
            icons::SEARCH,
            14.0,
            theme::FG_MUTED,
            Message::FocusSearch,
            "Focus search (Ctrl+K)",
        ),
    ]
    .spacing(3)
    .align_y(Alignment::Center);

    let new_project_cta = button(
        row![
            icons::icon(icons::PLUS, 14.0, theme::FG_SOFT),
            text("New Project").size(13).color(theme::FG_SOFT),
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
        MainView::PluginsCatalog | MainView::PluginsInstalled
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
            proj_list = proj_list.push(text(empty_lbl).size(11).color(theme::FG_SUBTLE));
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
                        .color(theme::FG_SUBTLE),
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
                theme::CAT_SKILLS
            } else {
                theme::FG_SUBTLE
            };
            let sha_text = if !src.enabled {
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
                        icon_btn(
                            icons::REFRESH_SHA,
                            12.0,
                            theme::FG_SUBTLE,
                            action_msg,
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

    col = col.push(scrollable(scroll_col).height(Length::Fill));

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

fn status_toast_bar(app: &Cockpit) -> Option<Element<'_, Message>> {
    if app.status_dismissed || (app.status_message.trim().is_empty() && app.busy_task.is_none()) {
        return None;
    }

    let is_busy = app.busy_task.is_some();
    let display_text = app
        .busy_task
        .as_deref()
        .unwrap_or(app.status_message.as_str());
    let (dot_color, text_color, bg_color, border_color) = if app.status_is_error {
        (
            theme::TIER2_RED,
            theme::DANGER_FG,
            theme::DANGER_BG,
            theme::TIER2_RED,
        )
    } else if is_busy {
        (
            theme::LINK_BLUE,
            theme::FG_SOFT,
            theme::ELEVATED,
            theme::BORDER_STRONG,
        )
    } else {
        (
            theme::CAT_SKILLS,
            theme::FG_MUTED,
            theme::CHROME,
            theme::BORDER_SUBTLE,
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
                icon_btn(
                    icons::CLOSE,
                    12.0,
                    theme::FG_SUBTLE,
                    Message::DismissStatus,
                    "Dismiss status message",
                ),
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
                radius: 0.0.into(),
            },
            ..Default::default()
        })
        .into(),
    )
}

fn project_sidebar_item<'a>(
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
    let mut item_row = row![
        button(
            text(if is_expanded { "⌄" } else { "›" })
                .size(11)
                .color(theme::FG_SUBTLE)
        )
        .padding([1, 4])
        .style(theme::ghost_button)
        .on_press(Message::ToggleProjectExpand(idx)),
        icons::icon(
            folder_icon,
            14.0,
            if is_active {
                theme::FG
            } else {
                theme::FG_MUTED
            }
        ),
        text(&p.name)
            .size(12)
            .color(if is_active {
                theme::FG
            } else {
                theme::FG_MUTED
            })
            .width(Length::Fill),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    if is_hovered || is_active {
        item_row = item_row.push(icon_btn(
            icons::MORE_VERTICAL,
            13.0,
            theme::FG_MUTED,
            Message::OpenProjectContextMenu(idx),
            "Project actions",
        ));
        item_row = item_row.push(icon_btn(
            icons::PLUS,
            13.0,
            theme::FG_MUTED,
            Message::QuickAddToProject(idx),
            "Stage components from Catalog",
        ));
    }

    let main_btn = mouse_area(
        button(item_row)
            .padding([5, 6])
            .width(Length::Fill)
            .style(theme::nav_item_button(is_active))
            .on_press(Message::SelectProject(idx)),
    )
    .on_enter(Message::HoverProject(Some(idx)))
    .on_exit(Message::HoverProject(None));

    if !is_expanded && filter_q.is_empty() {
        return Some(main_btn.into());
    }

    let pending_writes = project_pending_changes(p);
    let total_components = p.selected_ids.len() + p.cached_inventory.native_unmanaged_count();
    let mut sub = column![
        sub_link(
            "Overview & Folders",
            theme::FG_MUTED,
            Message::OpenProjectSub(idx, MainView::ProjectOverview),
        ),
        sub_link(
            format!("Components ({total_components})"),
            theme::FG_SUBTLE,
            Message::OpenProjectSub(idx, MainView::ProjectInjected),
        ),
        sub_link(
            format!("Pending Diff ({pending_writes})"),
            theme::LINK_BLUE,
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
                            theme::FG
                        } else {
                            theme::FG_SOFT
                        })
                        .width(Length::Fill),
                    text(meta_tag).size(10).color(theme::FG_SUBTLE),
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
            button(text(more_lbl).size(11).color(theme::FG_SUBTLE))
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

fn sub_link<'a>(label: impl Into<String>, color: Color, msg: Message) -> Element<'a, Message> {
    button(text(label.into()).size(11).color(color))
        .padding([3, 6])
        .style(theme::ghost_button)
        .on_press(msg)
        .into()
}

fn section_header<'a>(
    label: &'a str,
    on_toggle: Message,
    action: Option<(&'static [u8], Message, &'static str)>,
) -> Element<'a, Message> {
    let mut r = row![
        button(text(label).size(11).color(theme::FG_SUBTLE))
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
            theme::FG_SUBTLE,
            on_action,
            tip,
        ));
    }
    r.into()
}

fn nav_row<'a>(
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
                if active { theme::FG } else { theme::FG_MUTED }
            ),
            text(label)
                .size(13)
                .color(if active { theme::FG } else { theme::FG_MUTED }),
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

fn icon_btn<'a>(
    bytes: &'static [u8],
    size: f32,
    color: Color,
    msg: Message,
    tip: impl Into<String>,
) -> Element<'a, Message> {
    icon_btn_opt(bytes, size, color, Some(msg), tip)
}

fn icon_btn_opt<'a>(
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

fn sync_state_pill<'a>(state: ComponentSyncState) -> Option<Element<'a, Message>> {
    match state {
        ComponentSyncState::NotSelected => None,
        ComponentSyncState::Staged => Some(pill(
            "Staged",
            theme::PILL_GLOBAL.0,
            theme::PILL_GLOBAL.1,
            None,
        )),
        ComponentSyncState::Synced => {
            Some(pill("Synced", theme::PILL_TEAM.0, theme::PILL_TEAM.1, None))
        }
        ComponentSyncState::Conflict => Some(pill(
            "Conflict",
            theme::PILL_DANGER.0,
            theme::PILL_DANGER.1,
            None,
        )),
    }
}

fn target_project_bar(app: &Cockpit) -> Element<'_, Message> {
    let Some(active) = app.active_project() else {
        return container(
            row![
                icons::icon(icons::FOLDER, 16.0, theme::FG_MUTED),
                text("No projects registered yet — create one to stage and sync components from this catalog.")
                    .size(12)
                    .color(theme::FG_MUTED)
                    .width(Length::Fill),
                button(text("+ New Project").size(12))
                    .padding([6, 12])
                    .style(theme::primary_button)
                    .on_press(Message::OpenCreateProject),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        )
        .padding([12, 16])
        .width(Length::Fill)
        .style(theme::grouped_card_style)
        .into();
    };

    let (staged_count, conflict_count) = app.cached_project_staged_and_conflict_counts(active);
    let (mode_lbl, (mode_bg, mode_fg)) = match active.injection_mode {
        InjectionMode::TeamCommitted => ("Team", theme::PILL_TEAM),
        InjectionMode::LocalOverlay => ("Local", theme::PILL_LOCAL),
    };

    let mut top_row = row![
        icons::icon(icons::FOLDER_PRIMARY, 14.0, theme::FG),
        text("Target:").size(12).color(theme::FG_MUTED),
        text(&active.name).size(13).color(theme::FG),
        pill(
            active.target_platform.as_str(),
            theme::PILL_GLOBAL.0,
            theme::PILL_GLOBAL.1,
            None,
        ),
        pill(mode_lbl, mode_bg, mode_fg, None),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    if conflict_count > 0 {
        top_row = top_row.push(pill(
            format!("{conflict_count} conflict"),
            theme::PILL_DANGER.0,
            theme::PILL_DANGER.1,
            None,
        ));
    }
    if staged_count > 0 {
        top_row = top_row.push(pill(
            format!("{staged_count} staged"),
            theme::PILL_GLOBAL.0,
            theme::PILL_GLOBAL.1,
            None,
        ));
    } else if !active.selected_ids.is_empty() && conflict_count == 0 {
        top_row = top_row.push(pill(
            "All synced",
            theme::PILL_TEAM.0,
            theme::PILL_TEAM.1,
            None,
        ));
    }

    top_row = top_row.push(Space::new().width(Length::Fill));
    top_row = top_row.push(
        button(text("Diff & Sync").size(11))
            .padding([5, 10])
            .style(if staged_count > 0 || conflict_count > 0 {
                theme::primary_button
            } else {
                theme::secondary_button
            })
            .on_press(Message::OpenProjectSub(
                app.active_project_idx,
                MainView::DiffAndSync,
            )),
    );

    let mut col = column![top_row].spacing(8);
    if app.projects.len() > 1 {
        let mut switcher = row![text("Switch project:").size(11).color(theme::FG_SUBTLE)]
            .spacing(6)
            .align_y(Alignment::Center);
        for (idx, p) in app.projects.iter().enumerate() {
            let is_active = idx == app.active_project_idx;
            switcher = switcher.push(
                button(text(&p.name).size(11).color(if is_active {
                    theme::FG
                } else {
                    theme::FG_MUTED
                }))
                .padding([3, 9])
                .style(theme::segmented_item_button(is_active))
                .on_press(Message::SetActiveProject(idx)),
            );
        }
        col = col.push(switcher);
    }

    container(col)
        .padding([10, 14])
        .width(Length::Fill)
        .style(theme::grouped_card_style)
        .into()
}

fn plugins_header<'a>(catalog_active: bool) -> Element<'a, Message> {
    row![
        text("Plugins").size(22).color(theme::FG),
        Space::new().width(Length::Fill),
        segmented_switcher(vec![
            (
                "Catalog".into(),
                catalog_active,
                Message::OpenPluginsCatalog
            ),
            (
                "Installed".into(),
                !catalog_active,
                Message::OpenPluginsInstalled,
            ),
        ]),
    ]
    .align_y(Alignment::Center)
    .into()
}

fn search_row<'a>(
    query: &'a str,
    placeholder: &'a str,
    filter_active: bool,
) -> Element<'a, Message> {
    let icon_color = if filter_active {
        theme::LINK_BLUE
    } else {
        theme::FG_MUTED
    };
    row![
        text_input(placeholder, query)
            .id(iced::widget::Id::new(CATALOG_SEARCH_ID))
            .on_input(Message::SearchChanged)
            .padding([9, 14])
            .size(13)
            .width(Length::Fill)
            .style(theme::search_input),
        with_tooltip(
            button(icons::icon(icons::FILTER, 15.0, icon_color))
                .padding(10)
                .style(theme::mode_card_button(filter_active))
                .on_press(Message::ToggleCatalogFilter),
            "Toggle component & source filters",
            tooltip::Position::Bottom,
        ),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .into()
}

fn catalog_search_block<'a>(app: &'a Cockpit, placeholder: &'a str) -> Element<'a, Message> {
    let filter_active = app.catalog_filter_open
        || app.kind_filter.is_some()
        || app.source_filter.is_some()
        || app.platform_filter.is_some();
    let mut block = column![search_row(&app.search_query, placeholder, filter_active)].spacing(10);

    if app.catalog_filter_open {
        let chips: [(&str, Option<ComponentKind>); 6] = [
            ("All", None),
            ("Skills", Some(ComponentKind::Skill)),
            ("Rules", Some(ComponentKind::Rule)),
            ("Agents", Some(ComponentKind::Agent)),
            ("Hooks", Some(ComponentKind::Hook)),
            ("MCP", Some(ComponentKind::McpServer)),
        ];
        let mut chip_row = row![].spacing(4).align_y(Alignment::Center);
        for (label, target) in chips {
            let active = match (app.kind_filter, target) {
                (None, None) => true,
                (Some(ComponentKind::Hook | ComponentKind::Command), Some(ComponentKind::Hook)) => {
                    true
                }
                (Some(a), Some(b)) => a == b,
                _ => false,
            };
            chip_row = chip_row.push(
                button(text(label).size(12).color(if active {
                    theme::FG
                } else {
                    theme::FG_MUTED
                }))
                .padding([5, 12])
                .style(theme::segmented_item_button(active))
                .on_press(Message::SetKindFilter(target)),
            );
        }

        let mut source_chip_row = row![].spacing(4).align_y(Alignment::Center);
        let all_src_active = app.source_filter.is_none();
        source_chip_row = source_chip_row.push(
            button(text("All Sources").size(12).color(if all_src_active {
                theme::FG
            } else {
                theme::FG_MUTED
            }))
            .padding([5, 12])
            .style(theme::segmented_item_button(all_src_active))
            .on_press(Message::SetSourceFilter(None)),
        );
        for src in &app.sources {
            let active = app.source_filter.as_deref() == Some(src.id.as_str());
            source_chip_row = source_chip_row.push(
                button(text(&src.id).size(12).color(if active {
                    theme::FG
                } else {
                    theme::FG_MUTED
                }))
                .padding([5, 12])
                .style(theme::segmented_item_button(active))
                .on_press(Message::SetSourceFilter(Some(src.id.clone()))),
            );
        }

        let mut platform_chip_row = row![].spacing(4).align_y(Alignment::Center);
        let all_plat_active = app.platform_filter.is_none();
        platform_chip_row = platform_chip_row.push(
            button(text("All Platforms").size(12).color(if all_plat_active {
                theme::FG
            } else {
                theme::FG_MUTED
            }))
            .padding([5, 12])
            .style(theme::segmented_item_button(all_plat_active))
            .on_press(Message::SetCatalogPlatformFilter(None)),
        );
        for target in PlatformTarget::ALL {
            let active = app.platform_filter == Some(target);
            platform_chip_row = platform_chip_row.push(
                button(text(target.as_str()).size(12).color(if active {
                    theme::FG
                } else {
                    theme::FG_MUTED
                }))
                .padding([5, 12])
                .style(theme::segmented_item_button(active))
                .on_press(Message::SetCatalogPlatformFilter(Some(target))),
            );
        }

        block = block.push(
            row![
                container(chip_row)
                    .padding(3)
                    .style(theme::segmented_track_style),
                container(source_chip_row)
                    .padding(3)
                    .style(theme::segmented_track_style),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        );
        block = block.push(
            row![
                container(platform_chip_row)
                    .padding(3)
                    .style(theme::segmented_track_style),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        );
    }

    block.into()
}

fn plugins_catalog_view(app: &Cockpit) -> Element<'_, Message> {
    let items = app.filtered_components();
    let total_indexed: usize = app
        .source_indices
        .values()
        .map(|i| i.components.len())
        .sum();
    let source_count = app.source_indices.len();

    let limit = if app.catalog_expanded {
        items.len()
    } else {
        items.len().min(6)
    };
    let mut grid = column![].spacing(6);
    for pair in items[..limit].chunks(2) {
        let mut r = row![].spacing(24);
        for comp in pair {
            r = r.push(catalog_item_cell(app, comp));
        }
        if pair.len() == 1 {
            r = r.push(Space::new().width(Length::FillPortion(1)));
        }
        grid = grid.push(r);
    }

    let mut content = column![
        plugins_header(true),
        target_project_bar(app),
        catalog_search_block(
            app,
            "Search skills, rules, agents, hooks, or MCP sources..."
        ),
        column![
            text("Workspace & Upstream Catalog")
                .size(15)
                .color(theme::FG),
            text(format!(
                "{total_indexed} item(s) indexed across {source_count} source(s) · showing {}",
                items.len()
            ))
            .size(12)
            .color(theme::FG_MUTED),
        ]
        .spacing(2),
    ]
    .spacing(20);

    if items.is_empty() {
        content = content.push(
            container(
                column![
                    icons::icon(icons::FOLDER, 22.0, theme::FG_SUBTLE),
                    text("No components match this source or filter")
                        .size(14)
                        .color(theme::FG),
                    text("Try reloading or changing the source path in Settings → Git & Cache.")
                        .size(12)
                        .color(theme::FG_MUTED),
                ]
                .spacing(8)
                .align_x(Alignment::Center),
            )
            .padding(28)
            .width(Length::Fill)
            .center_x(Length::Fill)
            .style(theme::grouped_card_style),
        );
    } else {
        content = content.push(grid);
        if items.len() > 6 {
            let remaining = items.len() - 6;
            let lbl = if app.catalog_expanded {
                String::from("Show less")
            } else {
                format!("+  See {remaining} more")
            };
            content = content.push(
                button(text(lbl).size(12).color(theme::FG_MUTED))
                    .padding([4, 6])
                    .style(theme::ghost_button)
                    .on_press(Message::ToggleExpandCatalog),
            );
        }
    }

    if let Some(rec) = &app.pending_dep_recommendations {
        content = content.push(dependency_recommendation_banner(rec));
    }

    let plugin_groups = app.multi_component_plugins();
    if !plugin_groups.is_empty() {
        content = content.push(multi_component_plugins_section(app, plugin_groups));
    }
    if !app.standalone_skills.is_empty() {
        content = content.push(standalone_skills_section(app));
    }

    content.into()
}

fn multi_component_plugins_section<'a>(
    app: &'a Cockpit,
    groups: Vec<(String, Vec<&'a DiscoveredComponent>)>,
) -> Element<'a, Message> {
    let mut card = column![].spacing(0);
    for (idx, (group_key, items)) in groups.into_iter().enumerate() {
        if idx > 0 {
            card = card.push(thin_divider());
        }
        let expanded = app.expanded_plugins.contains(&group_key);
        let (src_id, plugin_id) = group_key
            .split_once("::")
            .unwrap_or(("", group_key.as_str()));
        let group_tokens: usize = items.iter().map(|c| c.estimated_tokens).sum();
        let mut hdr_row = row![
            icons::icon(
                icons::CHEVRON_DOWN,
                13.0,
                if expanded {
                    theme::FG
                } else {
                    theme::FG_SUBTLE
                }
            ),
            text(plugin_id.to_string()).size(13).color(theme::FG),
            pill(
                src_id.to_string(),
                theme::PILL_PLUGIN.0,
                theme::PILL_PLUGIN.1,
                None
            ),
            pill(
                format!("{} components · ~{group_tokens} tok", items.len()),
                theme::TRACK_BG,
                theme::FG_MUTED,
                None,
            ),
            Space::new().width(Length::Fill),
            button(text("Stage Group").size(10).color(theme::FG_SOFT))
                .padding([3, 8])
                .style(theme::secondary_button)
                .on_press(Message::RequestStageGroup(group_key.clone())),
            text(if expanded { "Collapse" } else { "Cherry-Pick" })
                .size(11)
                .color(theme::LINK_BLUE),
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        if let Some(license) = items.iter().find_map(|c| c.license.as_deref()) {
            hdr_row = hdr_row.push(pill(license, theme::TRACK_BG, theme::FG_SUBTLE, None));
        }

        card = card.push(
            button(hdr_row)
                .padding([10, 14])
                .width(Length::Fill)
                .style(theme::borderless_row_button(expanded))
                .on_press(Message::ToggleExpandPlugin(group_key.clone())),
        );

        if expanded {
            let mut inner = column![].spacing(4);
            for comp in items {
                let comp_key = make_selection_key(&comp.source_id, &comp.id);
                let active_project = app.active_project();
                let sync_state = active_project
                    .map(|p| app.cached_component_sync_state(p, &comp.source_id, &comp.id))
                    .unwrap_or(ComponentSyncState::NotSelected);
                let selected = sync_state != ComponentSyncState::NotSelected;
                let mut item_row = row![
                    pill(
                        component_kind_label(comp.kind),
                        theme::TRACK_BG,
                        theme::FG_SOFT,
                        None,
                    ),
                    text(&comp.id).size(12).color(theme::FG),
                    Space::new().width(Length::Fill),
                ]
                .spacing(6)
                .align_y(Alignment::Center);
                for plat in &comp.supported_platforms {
                    item_row = item_row.push(pill(
                        plat.as_str(),
                        theme::PILL_GLOBAL.0,
                        theme::PILL_GLOBAL.1,
                        None,
                    ));
                }
                item_row = item_row.push(
                    button(text("Pin").size(10).color(theme::FG_SOFT))
                        .padding([3, 7])
                        .style(theme::secondary_button)
                        .on_press(Message::SaveStandaloneSkill {
                            key: comp_key.clone(),
                            detach: false,
                        }),
                );
                item_row = item_row.push(
                    button(text("Detach").size(10).color(theme::FG_SOFT))
                        .padding([3, 7])
                        .style(theme::secondary_button)
                        .on_press(Message::SaveStandaloneSkill {
                            key: comp_key.clone(),
                            detach: true,
                        }),
                );
                item_row = item_row.push(
                    button(text(if selected { "Remove" } else { "Add" }).size(10))
                        .padding([3, 8])
                        .style(if selected {
                            theme::ghost_danger_button
                        } else {
                            theme::primary_button
                        })
                        .on_press(Message::RequestToggleComponent(comp_key.clone())),
                );
                inner = inner.push(
                    container(item_row)
                        .padding([6, 12])
                        .width(Length::Fill)
                        .style(theme::code_box_style),
                );
            }
            card = card.push(
                container(inner)
                    .padding(iced::Padding {
                        top: 0.0,
                        right: 14.0,
                        bottom: 12.0,
                        left: 28.0,
                    })
                    .width(Length::Fill),
            );
        }
    }

    column![
        text("Grouped Packs & Sub-Plugins (Cherry-Pick)")
            .size(14)
            .color(theme::FG),
        container(card)
            .width(Length::Fill)
            .style(theme::grouped_card_style),
    ]
    .spacing(8)
    .into()
}

fn dependency_recommendation_banner(
    rec: &crate::state::DependencyRecommendation,
) -> Element<'_, Message> {
    let dep_list = rec
        .missing_deps
        .iter()
        .map(|(_, id, tok)| format!("{id} (~{tok} tok)"))
        .collect::<Vec<_>>()
        .join(", ");
    let budget_note = if rec.over_budget {
        format!(
            "OVER BUDGET: {} / {} tok",
            rec.projected_total_tokens, rec.budget_limit
        )
    } else {
        format!(
            "Projected: {} / {} tok",
            rec.projected_total_tokens, rec.budget_limit
        )
    };
    let mut actions = row![
        button(text("Stage Dependencies").size(11))
            .padding([5, 10])
            .style(theme::primary_button)
            .on_press(Message::StageRecommendedDependencies),
        button(text("Dismiss").size(11).color(theme::FG_MUTED))
            .padding([5, 10])
            .style(theme::ghost_button)
            .on_press(Message::DismissDependencyRecommendations),
    ]
    .spacing(8);
    if rec.over_budget {
        actions = actions.push(pill(
            "Over Budget",
            theme::PILL_DANGER.0,
            theme::PILL_DANGER.1,
            None,
        ));
    }
    container(
        column![
            row![
                text(format!("Recommended dependencies for '{}'", rec.root_id))
                    .size(13)
                    .color(theme::FG),
                Space::new().width(Length::Fill),
                text(format!("+~{} tok · {budget_note}", rec.incremental_tokens))
                    .size(11)
                    .color(if rec.over_budget {
                        theme::TIER2_RED
                    } else {
                        theme::FG_MUTED
                    }),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            text(dep_list).size(11).color(theme::FG_SOFT),
            actions,
        ]
        .spacing(8),
    )
    .padding([10, 14])
    .width(Length::Fill)
    .style(theme::grouped_card_style)
    .into()
}

fn cross_source_collision_banner(
    collisions: &[pa_core::CrossSourceSlugCollision],
    namespacing_enabled: bool,
) -> Element<'static, Message> {
    let mut lines = column![].spacing(4);
    for col in collisions {
        let map_hint = col
            .namespaced_slugs
            .iter()
            .map(|(src, ns)| format!("{src} → {ns}"))
            .collect::<Vec<_>>()
            .join(", ");
        lines = lines.push(
            text(format!("• {} ({map_hint})", col.message))
                .size(11)
                .color(theme::FG_SOFT),
        );
    }
    let btn_label = if namespacing_enabled {
        "Using Source-ID Prefix (Click to Block)"
    } else {
        "Prefix Collisions with Source ID"
    };
    container(
        column![
            row![
                pill(
                    if namespacing_enabled {
                        "NAMESPACED"
                    } else {
                        "COLLISION"
                    },
                    if namespacing_enabled {
                        theme::PILL_GLOBAL.0
                    } else {
                        theme::PILL_DANGER.0
                    },
                    if namespacing_enabled {
                        theme::PILL_GLOBAL.1
                    } else {
                        theme::PILL_DANGER.1
                    },
                    None,
                ),
                text(format!(
                    "{} cross-source slug collision(s)",
                    collisions.len()
                ))
                .size(13)
                .color(theme::FG),
                Space::new().width(Length::Fill),
                button(text(btn_label).size(11))
                    .padding([5, 10])
                    .style(if namespacing_enabled {
                        theme::secondary_button
                    } else {
                        theme::primary_button
                    })
                    .on_press(Message::ToggleNamespaceCollidingSlugs),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            lines,
        ]
        .spacing(8),
    )
    .padding([10, 14])
    .width(Length::Fill)
    .style(theme::grouped_card_style)
    .into()
}

fn group_stage_modal<'a>(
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

fn standalone_skills_section<'a>(app: &'a Cockpit) -> Element<'a, Message> {
    let mut rows = column![].spacing(0);
    for (idx, rec) in app.standalone_skills.iter().enumerate() {
        if idx > 0 {
            rows = rows.push(thin_divider());
        }
        let (badge_lbl, (bg, fg)) = if rec.origin.is_detached() {
            ("Detached Local", theme::PILL_WARN)
        } else {
            ("Pinned Upstream", theme::PILL_TEAM)
        };
        let mut r = row![
            text(&rec.id).size(12).color(theme::FG),
            pill(
                &rec.source_id,
                theme::PILL_PLUGIN.0,
                theme::PILL_PLUGIN.1,
                None
            ),
            pill(badge_lbl, bg, fg, None),
            Space::new().width(Length::Fill),
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        if let Some(local) = &rec.local_path {
            r = r.push(
                button(text("Open").size(11))
                    .padding([4, 9])
                    .style(theme::secondary_button)
                    .on_press(Message::InspectFilePath(PathBuf::from(local))),
            );
        } else {
            let key = make_selection_key(&rec.source_id, &rec.id);
            r = r.push(
                button(text("Inspect").size(11))
                    .padding([4, 9])
                    .style(theme::secondary_button)
                    .on_press(Message::InspectComponent(key)),
            );
        }
        if rec.origin.is_pinned() {
            r = r.push(
                button(text("Detach / Fork").size(11))
                    .padding([4, 9])
                    .style(theme::secondary_button)
                    .on_press(Message::DetachStandaloneSkill {
                        id: rec.id.clone(),
                        source_id: rec.source_id.clone(),
                    }),
            );
        }
        r = r.push(
            button(text("Remove").size(11))
                .padding([4, 9])
                .style(theme::ghost_danger_button)
                .on_press(Message::RemoveStandaloneSkill {
                    id: rec.id.clone(),
                    source_id: rec.source_id.clone(),
                }),
        );
        rows = rows.push(container(r).padding([10, 14]).width(Length::Fill));
    }

    column![
        row![
            text("Saved Standalone Skills").size(14).color(theme::FG),
            pill(
                app.standalone_skills.len().to_string(),
                theme::TRACK_BG,
                theme::FG_MUTED,
                None,
            ),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
        container(rows)
            .width(Length::Fill)
            .style(theme::grouped_card_style),
    ]
    .spacing(8)
    .into()
}

fn catalog_item_cell<'a>(app: &'a Cockpit, comp: &'a DiscoveredComponent) -> Element<'a, Message> {
    let comp_key = make_selection_key(&comp.source_id, &comp.id);
    let active_project = app.active_project();
    let sync_state = active_project
        .map(|p| app.cached_component_sync_state(p, &comp.source_id, &comp.id))
        .unwrap_or(ComponentSyncState::NotSelected);
    let selected = sync_state != ComponentSyncState::NotSelected;
    let inspected = matches!(
        &app.inspected_id,
        Some(InspectedTarget::Catalog(id)) if id == &comp_key
    );
    let unsupported =
        active_project.and_then(|p| adapter_for(p.target_platform).unsupported_reason(comp.kind));
    let no_project = active_project.is_none();
    let blocked = (unsupported.is_some() || no_project) && !selected;
    let (code, t_bg, t_fg) = if unsupported.is_some() && !selected {
        let (c, _, _) = component_tile_spec(comp.kind);
        (c, theme::TRACK_BG, theme::FG_SUBTLE)
    } else {
        component_tile_spec(comp.kind)
    };
    let title_color = if unsupported.is_some() && !selected {
        theme::FG_SUBTLE
    } else {
        theme::FG
    };
    let desc_color = if unsupported.is_some() && !selected {
        Color {
            a: 0.6,
            ..theme::FG_SUBTLE
        }
    } else {
        theme::FG_MUTED
    };
    let (src_bg, src_fg) = if unsupported.is_some() && !selected {
        (theme::TRACK_BG, theme::FG_SUBTLE)
    } else {
        theme::PILL_PLUGIN
    };

    let mut title_row = row![
        text(&comp.id).size(13).color(title_color),
        pill(&comp.source_id, src_bg, src_fg, None),
    ]
    .spacing(6)
    .align_y(Alignment::Center);
    if let Some(status_badge) = sync_state_pill(sync_state) {
        title_row = title_row.push(status_badge);
    }
    if unsupported.is_some() {
        title_row = title_row.push(pill(
            "Unsupported",
            theme::PILL_WARN.0,
            theme::PILL_WARN.1,
            None,
        ));
    }
    if !comp.supported_platforms.is_empty() {
        let plat_lbl = if comp.supported_platforms.len() == PlatformTarget::ALL.len() {
            String::from("All platforms")
        } else {
            comp.supported_platforms
                .iter()
                .map(|p| p.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        };
        title_row = title_row.push(pill(
            plat_lbl,
            theme::PILL_GLOBAL.0,
            theme::PILL_GLOBAL.1,
            None,
        ));
    }
    match comp.risk_tier {
        RiskTier::Tier1Executable => {
            title_row =
                title_row.push(pill("Tier 1", theme::PILL_WARN.0, theme::PILL_WARN.1, None));
        }
        RiskTier::Tier2Runtime => {
            title_row = title_row.push(pill(
                "Tier 2",
                theme::PILL_DANGER.0,
                theme::PILL_DANGER.1,
                None,
            ));
        }
        RiskTier::Tier0Declarative => {}
    }

    let action_icon = if selected { icons::CLOSE } else { icons::PLUS };
    let action_tip = if no_project {
        String::from("Create a project first to stage components")
    } else if unsupported.is_some() && !selected {
        format!(
            "Unsupported on {}",
            active_project
                .map(|p| p.target_platform.as_str())
                .unwrap_or("platform")
        )
    } else if selected {
        format!(
            "Remove from {}",
            active_project.map(|p| p.name.as_str()).unwrap_or("project")
        )
    } else {
        format!(
            "Stage for {}",
            active_project.map(|p| p.name.as_str()).unwrap_or("project")
        )
    };

    let body = button(
        row![
            source_tile(code, t_bg, t_fg, 36.0),
            column![
                title_row,
                text(truncate(&comp.description, 44))
                    .size(12)
                    .color(desc_color),
            ]
            .spacing(2)
            .width(Length::Fill),
            icon_btn_opt(
                action_icon,
                16.0,
                if blocked {
                    theme::BORDER_STRONG
                } else {
                    theme::FG_MUTED
                },
                if blocked {
                    None
                } else {
                    Some(Message::RequestToggleComponent(comp_key.clone()))
                },
                action_tip,
            ),
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    )
    .padding([8, 6])
    .width(Length::FillPortion(1))
    .style(theme::borderless_row_button(inspected))
    .on_press(Message::InspectComponent(comp_key));

    body.into()
}

fn plugins_installed_view(app: &Cockpit) -> Element<'_, Message> {
    let all = app.filtered_components();
    let skills: Vec<_> = all
        .iter()
        .copied()
        .filter(|c| matches!(c.kind, ComponentKind::Skill | ComponentKind::Rule))
        .collect();
    let agents: Vec<_> = all
        .iter()
        .copied()
        .filter(|c| c.kind == ComponentKind::Agent)
        .collect();
    let mcps: Vec<_> = all
        .iter()
        .copied()
        .filter(|c| c.kind == ComponentKind::McpServer)
        .collect();
    let hooks: Vec<_> = all
        .iter()
        .copied()
        .filter(|c| matches!(c.kind, ComponentKind::Hook | ComponentKind::Command))
        .collect();

    let mut bundles_col = column![].spacing(16);
    if app.sources.is_empty() {
        let bundle_row = row![bundle_tile(
            "SRC",
            theme::PILL_LOCAL.0,
            theme::PILL_LOCAL.1,
            "No sources configured",
            "Add a local directory or Git repo in Settings → Git & Cache",
            "Setup",
            Message::OpenSettings(SettingsSection::GitCache),
            icons::SETTINGS,
            Message::OpenSettings(SettingsSection::GitCache),
        )]
        .spacing(24);
        bundles_col = bundles_col.push(bundle_row);
    } else {
        for pair in app.sources.chunks(2) {
            let mut bundle_row = row![].spacing(24);
            for src in pair {
                let (code, bg, fg, badge, action_msg) = match src.provider {
                    ProviderKind::Git => {
                        let badge = if app.source_indices.contains_key(&src.id) {
                            "Cached"
                        } else {
                            "Fetch"
                        };
                        (
                            "GIT",
                            theme::PILL_GLOBAL.0,
                            theme::PILL_GLOBAL.1,
                            badge,
                            Message::FetchGitSource(src.id.clone()),
                        )
                    }
                    _ => (
                        "LCL",
                        theme::PILL_LOCAL.0,
                        theme::PILL_LOCAL.1,
                        "Local",
                        Message::ReloadSource,
                    ),
                };
                let count = app
                    .source_indices
                    .get(&src.id)
                    .map(|i| i.components.len())
                    .unwrap_or(0);
                let desc = if !src.enabled {
                    String::from("Disabled")
                } else if app.source_indices.contains_key(&src.id) {
                    format!("{} · {count} item(s)", truncate(&src.location, 32))
                } else {
                    format!("{} · not fetched", truncate(&src.location, 32))
                };
                bundle_row = bundle_row.push(bundle_tile(
                    code,
                    bg,
                    fg,
                    &src.id,
                    &desc,
                    badge,
                    Message::OpenSettings(SettingsSection::GitCache),
                    icons::REFRESH_SHA,
                    action_msg,
                ));
            }
            if pair.len() == 1 {
                bundle_row = bundle_row.push(Space::new().width(Length::FillPortion(1)));
            }
            bundles_col = bundles_col.push(bundle_row);
        }
    }

    let mut content = column![
        plugins_header(false),
        target_project_bar(app),
        catalog_search_block(
            app,
            "Filter installed bundles, skills, agents, MCP servers..."
        ),
        bundles_col,
        accordion_section(
            app,
            "Skills & Rules",
            skills.len(),
            app.acc_skills_open,
            Message::ToggleAccordionSkills,
            &skills,
        ),
        rule::horizontal(1).style(|_| rule::Style {
            color: theme::BORDER_SUBTLE,
            radius: 0.0.into(),
            fill_mode: rule::FillMode::Full,
            snap: true,
        }),
        accordion_section(
            app,
            "Custom Agents",
            agents.len(),
            app.acc_agents_open,
            Message::ToggleAccordionAgents,
            &agents,
        ),
        accordion_section(
            app,
            "MCP Servers",
            mcps.len(),
            app.acc_mcp_open,
            Message::ToggleAccordionMcp,
            &mcps,
        ),
        accordion_section(
            app,
            "Hooks & Commands",
            hooks.len(),
            app.acc_hooks_open,
            Message::ToggleAccordionHooks,
            &hooks,
        ),
    ]
    .spacing(16);

    content = content.push(Space::new().height(Length::Fixed(16.0)));
    content.into()
}

#[allow(clippy::too_many_arguments)]
fn bundle_tile<'a>(
    code: &'static str,
    bg: Color,
    fg: Color,
    title: &'a str,
    desc: &str,
    badge: &'a str,
    on_press: Message,
    action_icon: &'static [u8],
    on_action: Message,
) -> Element<'a, Message> {
    button(
        row![
            source_tile(code, bg, fg, 36.0),
            column![
                row![
                    text(title).size(13).color(theme::FG),
                    pill(badge, theme::PILL_LOCAL.0, theme::PILL_LOCAL.1, None),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
                text(desc.to_string()).size(12).color(theme::FG_MUTED),
            ]
            .spacing(2)
            .width(Length::Fill),
            icon_btn(
                action_icon,
                14.0,
                theme::FG_MUTED,
                on_action,
                "Refresh or configure source",
            ),
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    )
    .padding([8, 6])
    .width(Length::FillPortion(1))
    .style(theme::borderless_row_button(false))
    .on_press(on_press)
    .into()
}

fn accordion_section<'a>(
    app: &'a Cockpit,
    title: &'a str,
    count: usize,
    open: bool,
    on_toggle: Message,
    items: &[&'a DiscoveredComponent],
) -> Element<'a, Message> {
    let hdr = button(
        row![
            text(title).size(14).color(theme::FG),
            pill(count.to_string(), theme::TRACK_BG, theme::FG_MUTED, None),
            icons::icon(
                icons::CHEVRON_DOWN,
                13.0,
                if open {
                    theme::FG_MUTED
                } else {
                    theme::FG_SUBTLE
                }
            ),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .padding([4, 2])
    .style(theme::ghost_button)
    .on_press(on_toggle);

    if !open {
        return hdr.into();
    }

    let mut list = column![hdr].spacing(4);
    for comp in items {
        let comp_key = make_selection_key(&comp.source_id, &comp.id);
        let active_project = app.active_project();
        let sync_state = active_project
            .map(|p| app.cached_component_sync_state(p, &comp.source_id, &comp.id))
            .unwrap_or(ComponentSyncState::NotSelected);
        let selected = sync_state != ComponentSyncState::NotSelected;
        let unsupported = active_project
            .and_then(|p| adapter_for(p.target_platform).unsupported_reason(comp.kind));
        let no_project = active_project.is_none();
        let blocked = (unsupported.is_some() || no_project) && !selected;
        let (src_bg, src_fg) = if unsupported.is_some() && !selected {
            (theme::TRACK_BG, theme::FG_SUBTLE)
        } else {
            theme::PILL_PLUGIN
        };
        let desc_color = if unsupported.is_some() && !selected {
            Color {
                a: 0.6,
                ..theme::FG_SUBTLE
            }
        } else {
            theme::FG_MUTED
        };
        let mut row_content = row![
            text(format!("/{}", comp.id))
                .size(12)
                .color(if unsupported.is_some() && !selected {
                    theme::FG_SUBTLE
                } else {
                    theme::FG
                })
                .width(Length::Fixed(180.0)),
            pill(&comp.source_id, src_bg, src_fg, None),
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        if let Some(status_badge) = sync_state_pill(sync_state) {
            row_content = row_content.push(status_badge);
        } else if unsupported.is_some() {
            row_content =
                row_content.push(pill("Blocked", theme::TRACK_BG, theme::FG_SUBTLE, None));
        } else {
            row_content = row_content.push(pill(
                "Available",
                theme::PILL_LOCAL.0,
                theme::PILL_LOCAL.1,
                None,
            ));
        }
        if unsupported.is_some() {
            row_content = row_content.push(pill(
                "Unsupported",
                theme::PILL_WARN.0,
                theme::PILL_WARN.1,
                None,
            ));
        }
        let action_tip = if no_project {
            String::from("Create a project first to stage components")
        } else if unsupported.is_some() && !selected {
            String::from("Unsupported on active platform")
        } else if selected {
            format!(
                "Remove from {}",
                active_project.map(|p| p.name.as_str()).unwrap_or("project")
            )
        } else {
            format!(
                "Stage for {}",
                active_project.map(|p| p.name.as_str()).unwrap_or("project")
            )
        };
        row_content = row_content
            .push(
                text(truncate(&comp.description, 48))
                    .size(12)
                    .color(desc_color)
                    .width(Length::Fill),
            )
            .push(icon_btn_opt(
                if selected { icons::CLOSE } else { icons::PLUS },
                14.0,
                if blocked {
                    theme::BORDER_STRONG
                } else {
                    theme::FG_MUTED
                },
                if blocked {
                    None
                } else {
                    Some(Message::RequestToggleComponent(comp_key.clone()))
                },
                action_tip,
            ));

        list = list.push(
            button(row_content)
                .padding([6, 4])
                .width(Length::Fill)
                .style(theme::borderless_row_button(false))
                .on_press(Message::InspectComponent(comp_key)),
        );
    }
    list.into()
}

fn no_project_selected_view<'a>() -> Element<'a, Message> {
    container(
        column![
            icons::icon(icons::FOLDER, 24.0, theme::FG_SUBTLE),
            text("No project selected").size(15).color(theme::FG),
            button(text("+ New Project").size(12))
                .padding([8, 14])
                .style(theme::primary_button)
                .on_press(Message::OpenCreateProject),
        ]
        .spacing(10)
        .align_x(Alignment::Center),
    )
    .padding(40)
    .width(Length::Fill)
    .center_x(Length::Fill)
    .into()
}

fn project_pending_changes(project: &crate::state::ProjectEntry) -> usize {
    project
        .last_multi_report
        .as_ref()
        .map(|mr| {
            mr.targets
                .iter()
                .filter(|t| t.report.dry_run)
                .map(|t| t.report.written_files.len() + t.report.removed_files.len())
                .sum()
        })
        .or_else(|| {
            project.last_report.as_ref().map(|r| {
                if r.dry_run {
                    r.written_files.len() + r.removed_files.len()
                } else {
                    0
                }
            })
        })
        .unwrap_or(0)
}

fn project_header<'a>(
    app: &'a Cockpit,
    project: &'a crate::state::ProjectEntry,
    subtitle: &'a str,
) -> Element<'a, Message> {
    let pending_writes = project_pending_changes(project);
    let diff_lbl = format!("Diff ({pending_writes})");

    row![
        column![
            row![
                text(&project.name).size(22).color(theme::FG),
                icon_btn(
                    icons::EDIT_PENCIL,
                    14.0,
                    theme::FG_SUBTLE,
                    Message::OpenSettings(SettingsSection::Project(app.active_project_idx)),
                    "Project settings",
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            text(subtitle).size(12).color(theme::FG_MUTED),
        ]
        .spacing(2)
        .width(Length::Fill),
        segmented_switcher(vec![
            (
                "Overview".into(),
                app.view == MainView::ProjectOverview,
                Message::OpenProjectSub(app.active_project_idx, MainView::ProjectOverview),
            ),
            (
                "Components".into(),
                app.view == MainView::ProjectInjected,
                Message::OpenProjectSub(app.active_project_idx, MainView::ProjectInjected),
            ),
            (
                diff_lbl,
                app.view == MainView::DiffAndSync,
                Message::OpenProjectSub(app.active_project_idx, MainView::DiffAndSync),
            ),
        ]),
        button(text("Apply Sync").size(12))
            .padding([7, 14])
            .style(theme::primary_button)
            .on_press(Message::ApplySync),
    ]
    .spacing(10)
    .align_y(Alignment::Center)
    .into()
}

fn project_workspace_view<'a>(
    app: &'a Cockpit,
    budget: pa_core::BudgetSummary,
    breakdown: CategoryBreakdown,
) -> Element<'a, Message> {
    let Some(project) = app.active_project() else {
        return no_project_selected_view();
    };

    let header = project_header(
        app,
        project,
        "Manage multi-folder injection targets, estimated context cost, and synced customizations.",
    );

    // Grouped Folders Card (Primary + Member + integrated + Add Folder footer)
    let mut folder_rows = column![].spacing(0);
    let mode_pill = match project.injection_mode {
        InjectionMode::TeamCommitted => pill("Team", theme::PILL_TEAM.0, theme::PILL_TEAM.1, None),
        InjectionMode::LocalOverlay => pill(
            "Local Overlay",
            theme::PILL_LOCAL.0,
            theme::PILL_LOCAL.1,
            None,
        ),
    };
    folder_rows = folder_rows.push(
        container(
            row![
                icons::icon(icons::FOLDER_PRIMARY, 15.0, theme::FG),
                text(format!("{}/", project.primary_folder.trim_end_matches('/')))
                    .size(13)
                    .color(theme::FG)
                    .width(Length::Fill),
                pill("Primary", theme::PILL_GLOBAL.0, theme::PILL_GLOBAL.1, None),
                mode_pill,
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        )
        .padding([11, 16]),
    );
    let classified = &app.preview_cache.member_folders;

    for (i, m) in project.member_folders.iter().enumerate() {
        let member_expanded = expand_tilde(m.trim());
        let badge_text = classified
            .iter()
            .find(|(p, _)| p == &member_expanded)
            .map(|(_, kind)| match kind {
                MemberFolderKind::MonorepoSubfolder { rel_glob } => {
                    format!("Subfolder · paths: {rel_glob}")
                }
                MemberFolderKind::ExternalTarget {
                    is_git_repo: true, ..
                } => String::from("External Repo · Independent"),
                MemberFolderKind::ExternalTarget {
                    is_git_repo: false, ..
                } => String::from("External Folder · Independent"),
            })
            .unwrap_or_else(|| String::from("Member"));
        folder_rows = folder_rows.push(thin_divider());
        folder_rows = folder_rows.push(
            container(
                row![
                    icons::icon(icons::FOLDER, 15.0, theme::FG_MUTED),
                    text(format!("{}/", m.trim_end_matches('/')))
                        .size(13)
                        .color(theme::FG)
                        .width(Length::Fill),
                    pill(badge_text, theme::PILL_LOCAL.0, theme::PILL_LOCAL.1, None),
                    icon_btn(
                        icons::CLOSE,
                        13.0,
                        theme::FG_SUBTLE,
                        Message::RemoveMemberFolder(i),
                        "Remove member folder",
                    ),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            )
            .padding([11, 16]),
        );
    }
    folder_rows = folder_rows.push(thin_divider());
    folder_rows = folder_rows.push(
        button(
            row![
                icons::icon(icons::PLUS, 14.0, theme::FG),
                text("Add Folder").size(12).color(theme::FG),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .padding([10, 16])
        .width(Length::Fill)
        .style(theme::full_add_folder_button)
        .on_press(Message::PickAddMemberFolderNative),
    );
    let folders_section = column![
        text("Folders").size(14).color(theme::FG),
        container(folder_rows)
            .width(Length::Fill)
            .style(theme::grouped_card_style),
    ]
    .spacing(8);

    // Estimated Context Cost Card (Stacked Multi-Segment Bar + Expandable Breakdowns!)
    let limit = project.budget_limit.max(1) as f32;
    let rules_ratio = (breakdown.rules_tokens as f32 / limit).clamp(0.0, 1.0);
    let other_total = breakdown.other_total();
    let skills_ratio = (breakdown.skills_tokens as f32 / limit).clamp(0.0, 1.0);
    let mcp_ratio = (breakdown.mcp_tokens as f32 / limit).clamp(0.0, 1.0);
    let hooks_ratio = (breakdown.hooks_tokens as f32 / limit).clamp(0.0, 1.0);

    let mut legend = column![].spacing(6);
    legend = legend.push(breakdown_row(
        app,
        BreakdownCategory::Rules,
        theme::CAT_RULES,
        "Rules",
        breakdown.rules_tokens,
        limit,
        breakdown.rules_items,
    ));
    legend = legend.push(breakdown_row(
        app,
        BreakdownCategory::Skills,
        theme::CAT_SKILLS,
        "Skills",
        breakdown.skills_tokens,
        limit,
        breakdown.skills_items,
    ));
    legend = legend.push(breakdown_row(
        app,
        BreakdownCategory::McpTools,
        theme::CAT_MCP,
        "MCP Tools",
        breakdown.mcp_tokens,
        limit,
        breakdown.mcp_items,
    ));
    legend = legend.push(breakdown_row(
        app,
        BreakdownCategory::Hooks,
        theme::CAT_HOOKS,
        "Hooks & Commands",
        breakdown.hooks_tokens,
        limit,
        breakdown.hooks_items,
    ));

    let mut cost_body = column![
        text("Estimated token footprint when these rules, skills, MCP tools, and hooks are loaded by your target AI agent. Click Show breakdowns to inspect heavy items before syncing (not live AI usage).")
            .size(12)
            .color(theme::FG_MUTED),
        column![
            row![
                text("Rules (Always-on · Tier 1)").size(12).color(theme::FG),
                Space::new().width(Length::Fill),
                text(format!("{} / {} tokens ({:.1}%)", breakdown.rules_tokens, project.budget_limit, rules_ratio * 100.0))
                    .size(11)
                    .color(theme::FG_MUTED),
            ],
            progress_bar(rules_ratio, theme::CAT_RULES),
        ]
        .spacing(6),
        column![
            row![
                text("Other Customizations (Stacked · Tier 2 On-Trigger)").size(12).color(theme::FG),
                Space::new().width(Length::Fill),
                text(format!("{} / {} tokens ({:.1}%)", other_total, project.budget_limit, (other_total as f32 / limit) * 100.0))
                    .size(11)
                    .color(theme::FG_MUTED),
            ],
            stacked_progress_bar(&[
                (skills_ratio, theme::CAT_SKILLS),
                (mcp_ratio, theme::CAT_MCP),
                (hooks_ratio, theme::CAT_HOOKS),
            ]),
        ]
        .spacing(6),
        legend,
    ]
    .spacing(12);

    let savings = &app.preview_cache.gateway_savings;
    if savings.skill_count > 0 {
        let is_gateway = project.injection_strategy == InjectionStrategy::McpGateway;
        let strategy_pill = if is_gateway {
            pill(
                "MCP Gateway",
                theme::PILL_LOCAL.0,
                theme::PILL_LOCAL.1,
                None,
            )
        } else {
            pill(
                "Managed Copy",
                theme::PILL_PLUGIN.0,
                theme::PILL_PLUGIN.1,
                None,
            )
        };
        let toggle_label = if is_gateway {
            "Use Managed Copy"
        } else {
            "Enable MCP Gateway"
        };
        let detail = format!(
            "{} skill(s): {} tok copied vs. ~{} tok gateway overhead — save {} tok ({}%)",
            savings.skill_count,
            savings.copy_skill_tokens,
            savings.gateway_overhead_tokens,
            savings.saved_tokens,
            savings.savings_percent,
        );
        cost_body = cost_body.push(
            container(
                row![
                    column![
                        row![
                            text("Copy vs. MCP Gateway").size(12).color(theme::FG),
                            strategy_pill,
                        ]
                        .spacing(8)
                        .align_y(Alignment::Center),
                        text(detail).size(11).color(theme::FG_MUTED),
                    ]
                    .spacing(3)
                    .width(Length::Fill),
                    button(text(toggle_label).size(11))
                        .padding([5, 10])
                        .style(theme::secondary_button)
                        .on_press(Message::ToggleProjectMcpGateway(app.active_project_idx)),
                ]
                .spacing(12)
                .align_y(Alignment::Center),
            )
            .padding([10, 12])
            .width(Length::Fill)
            .style(theme::code_box_style),
        );
    }

    if !budget.warnings.is_empty() {
        let mut warn_col = column![].spacing(4);
        for w in budget.warnings.iter().take(3) {
            let msg = match w {
                BudgetWarning::OversizedSkillBody {
                    skill_id,
                    lines,
                    threshold,
                } => {
                    format!("• OversizedSkillBody: {skill_id} ({lines} lines > {threshold})")
                }
                BudgetWarning::OverlappingScopes {
                    first_id,
                    second_id,
                    shared_scope,
                } => {
                    format!("• OverlappingScopes: {first_id} & {second_id} ({shared_scope})")
                }
                BudgetWarning::TransitiveDependency { pulled_id, .. } => {
                    format!("• TransitiveDependency: auto-included '{pulled_id}'")
                }
                BudgetWarning::OverBudget {
                    total_active_tokens,
                    budget_limit,
                } => {
                    format!("• OverBudget: {total_active_tokens} > {budget_limit} tok")
                }
                BudgetWarning::RouterSkillCandidate { skill_count, .. } => {
                    format!("• RouterSkillCandidate: {skill_count} always-on skills")
                }
            };
            warn_col = warn_col.push(text(msg).size(11).color(theme::TIER1_AMBER));
        }
        cost_body = cost_body.push(
            container(warn_col)
                .padding([8, 12])
                .width(Length::Fill)
                .style(theme::code_box_style),
        );
    }

    let cost_section = column![
        text("Estimated Context Cost").size(14).color(theme::FG),
        container(cost_body)
            .padding(16)
            .width(Length::Fill)
            .style(theme::grouped_card_style),
    ]
    .spacing(8);

    // Grouped Injected Skills List
    let mut skills_card = column![].spacing(0);
    if project.selected_ids.is_empty() {
        skills_card = skills_card.push(
            container(
                row![
                    text("No skills injected yet — browse Plugins to add items.")
                        .size(12)
                        .color(theme::FG_MUTED),
                    Space::new().width(Length::Fill),
                    button(text("Browse Catalog").size(11))
                        .padding([5, 10])
                        .style(theme::secondary_button)
                        .on_press(Message::OpenPluginsCatalog),
                ]
                .align_y(Alignment::Center),
            )
            .padding([12, 16]),
        );
    } else {
        for (idx, id) in project.selected_ids.iter().enumerate() {
            if idx > 0 {
                skills_card = skills_card.push(thin_divider());
            }
            let comp = app.resolve_component(id).map(|(_, _, _, c)| c);
            let display_id = comp.map(|c| c.id.as_str()).unwrap_or(id.as_str());
            let source_id_str = comp
                .map(|c| c.source_id.as_str())
                .or_else(|| id.split_once("::").map(|(s, _)| s))
                .unwrap_or("unknown");
            let sync_state = app.cached_component_sync_state(project, source_id_str, display_id);
            let desc = comp
                .map(|c| c.description.as_str())
                .unwrap_or("Selected workspace component");
            let source_lbl = format!("Source: {source_id_str}");
            let unsupported =
                comp.and_then(|c| adapter_for(project.target_platform).unsupported_reason(c.kind));
            let (s_lbl, (s_bg, s_fg)) = match project.injection_mode {
                InjectionMode::TeamCommitted => ("Team", theme::PILL_TEAM),
                InjectionMode::LocalOverlay => ("Local", theme::PILL_LOCAL),
            };
            let mut item_row = row![
                text(display_id).size(13).color(theme::FG),
                pill(s_lbl, s_bg, s_fg, None),
                pill(source_lbl, theme::PILL_PLUGIN.0, theme::PILL_PLUGIN.1, None),
            ]
            .spacing(8)
            .align_y(Alignment::Center);
            if let Some(status_badge) = sync_state_pill(sync_state) {
                item_row = item_row.push(status_badge);
            }
            if unsupported.is_some() {
                item_row = item_row.push(pill(
                    "Unsupported",
                    theme::PILL_WARN.0,
                    theme::PILL_WARN.1,
                    None,
                ));
            }
            item_row = item_row
                .push(Space::new().width(Length::Fill))
                .push(icon_btn(
                    icons::COPY,
                    13.0,
                    theme::FG_SUBTLE,
                    Message::CopyComponentId(id.clone()),
                    "Copy component ID",
                ));
            skills_card = skills_card.push(
                button(
                    column![
                        item_row,
                        text(truncate(desc, 88)).size(12).color(theme::FG_MUTED),
                    ]
                    .spacing(4),
                )
                .padding([12, 16])
                .width(Length::Fill)
                .style(theme::borderless_row_button(false))
                .on_press(Message::InspectComponent(id.clone())),
            );
        }
    }

    let skills_section = column![
        row![
            text("Skills").size(14).color(theme::FG),
            pill(
                project.selected_ids.len().to_string(),
                theme::TRACK_BG,
                theme::FG_MUTED,
                None
            ),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
        container(skills_card)
            .width(Length::Fill)
            .style(theme::grouped_card_style),
    ]
    .spacing(8);

    let mut overview_col = column![header, folders_section];
    if !project.cached_inventory.collisions.is_empty() {
        overview_col = overview_col.push(collision_warnings_card(
            &project.cached_inventory.collisions,
        ));
    }
    overview_col = overview_col.push(cost_section).push(skills_section);
    overview_col.spacing(20).into()
}

fn collision_warnings_card<'a>(collisions: &'a [NativeCollisionWarning]) -> Element<'a, Message> {
    let mut rows = column![].spacing(6);
    rows = rows.push(
        row![
            icons::icon(icons::WARNING_TRIANGLE, 14.0, theme::TIER1_AMBER),
            text(format!(
                "Pre-sync Native Collisions & Shadowing ({})",
                collisions.len()
            ))
            .size(12)
            .color(theme::TIER1_AMBER),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    );
    for w in collisions.iter().take(6) {
        let (tag, bg, fg) = match w.kind {
            NativeCollisionKind::CatalogOverridesNative => {
                ("OVERRIDE", theme::PILL_DANGER.0, theme::PILL_DANGER.1)
            }
            NativeCollisionKind::MonorepoFolderOverlap => {
                ("SHADOW", theme::PILL_WARN.0, theme::PILL_WARN.1)
            }
        };
        rows = rows.push(
            row![
                pill(tag, bg, fg, None),
                text(&w.message)
                    .size(11)
                    .color(theme::FG_SOFT)
                    .width(Length::Fill),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        );
    }
    if collisions.len() > 6 {
        rows = rows.push(
            text(format!(
                "...and {} more collision warning(s).",
                collisions.len() - 6
            ))
            .size(11)
            .color(theme::FG_MUTED),
        );
    }
    container(rows)
        .padding([12, 16])
        .width(Length::Fill)
        .style(|_| container::Style {
            background: Some(iced::Background::Color(Color::from_rgb(
                0.118, 0.086, 0.043,
            ))),
            border: iced::Border {
                color: theme::TIER1_AMBER,
                width: 1.0,
                radius: 10.0.into(),
            },
            ..Default::default()
        })
        .into()
}

fn risk_tier_pill<'a>(risk_tier: RiskTier) -> Element<'a, Message> {
    match risk_tier {
        RiskTier::Tier0Declarative => pill("Tier 0 · Text", theme::TRACK_BG, theme::FG_MUTED, None),
        RiskTier::Tier1Executable => pill(
            "Tier 1 · Script",
            theme::PILL_WARN.0,
            theme::TIER1_AMBER,
            Some(theme::TIER1_AMBER),
        ),
        RiskTier::Tier2Runtime => pill(
            "Tier 2 · Runtime",
            theme::PILL_DANGER.0,
            theme::TIER2_RED,
            Some(theme::TIER2_RED),
        ),
    }
}

fn platform_label(platform: Option<PlatformTarget>) -> &'static str {
    match platform {
        Some(p) => p.as_str(),
        None => "Shared",
    }
}

fn component_kind_label(kind: ComponentKind) -> &'static str {
    match kind {
        ComponentKind::Skill => "Skill",
        ComponentKind::Rule => "Rule",
        ComponentKind::Agent => "Agent",
        ComponentKind::Command => "Command",
        ComponentKind::Hook => "Hook",
        ComponentKind::McpServer => "MCP",
    }
}

fn filter_chip<'a>(label: impl Into<String>, active: bool, msg: Message) -> Element<'a, Message> {
    button(
        text(label.into())
            .size(11)
            .color(if active { theme::FG } else { theme::FG_MUTED }),
    )
    .padding([4, 9])
    .style(theme::segmented_item_button(active))
    .on_press(msg)
    .into()
}

fn project_injected_view<'a>(
    app: &'a Cockpit,
    _budget: pa_core::BudgetSummary,
) -> Element<'a, Message> {
    let Some(project) = app.active_project() else {
        return no_project_selected_view();
    };

    let header = project_header(
        app,
        project,
        "Unified inventory of managed injections and native project components — click any item to view or edit in the right sidebar.",
    );

    let (mode_lbl, (mode_bg, mode_fg)) = match project.injection_mode {
        InjectionMode::TeamCommitted => ("Team-Committed", theme::PILL_TEAM),
        InjectionMode::LocalOverlay => ("Local Overlay", theme::PILL_LOCAL),
    };
    let scope_display = project.scope_glob.trim();
    let native_count = project.cached_inventory.native_unmanaged_count();
    let collision_count = project.cached_inventory.collisions.len();

    let mut summary_pills = row![
        pill(
            format!("Platform: {}", project.target_platform.as_str()),
            theme::PILL_GLOBAL.0,
            theme::PILL_GLOBAL.1,
            None,
        ),
        pill(mode_lbl, mode_bg, mode_fg, None),
        pill(
            format!("Managed: {}", project.selected_ids.len()),
            theme::PILL_TEAM.0,
            theme::PILL_TEAM.1,
            None,
        ),
        pill(
            format!("Native: {native_count}"),
            theme::TRACK_BG,
            theme::FG_SOFT,
            None,
        ),
    ]
    .spacing(6)
    .align_y(Alignment::Center);
    if collision_count > 0 {
        summary_pills = summary_pills.push(pill(
            format!("{collision_count} collision"),
            theme::PILL_DANGER.0,
            theme::PILL_DANGER.1,
            None,
        ));
    }
    if !scope_display.is_empty() {
        summary_pills = summary_pills.push(pill(
            format!("Scope: {scope_display}"),
            theme::TRACK_BG,
            theme::FG_MUTED,
            None,
        ));
    }
    summary_pills = summary_pills.push(Space::new().width(Length::Fill));
    summary_pills = summary_pills.push(
        button(text("Browse Catalog").size(12))
            .padding([6, 12])
            .style(theme::secondary_button)
            .on_press(Message::OpenPluginsCatalog),
    );

    let summary_bar = container(summary_pills)
        .padding([12, 16])
        .width(Length::Fill)
        .style(theme::grouped_card_style);

    // Unified filter bar: Origin, Folder, Platform, Kind, Conflict state
    let origin_row = row![
        text("Origin:")
            .size(11)
            .color(theme::FG_SUBTLE)
            .width(Length::Fixed(58.0)),
        filter_chip(
            "All",
            app.inventory_origin_filter == InventoryOriginFilter::All,
            Message::SetInventoryOriginFilter(InventoryOriginFilter::All),
        ),
        filter_chip(
            "Managed",
            app.inventory_origin_filter == InventoryOriginFilter::Managed,
            Message::SetInventoryOriginFilter(InventoryOriginFilter::Managed),
        ),
        filter_chip(
            "Native",
            app.inventory_origin_filter == InventoryOriginFilter::Native,
            Message::SetInventoryOriginFilter(InventoryOriginFilter::Native),
        ),
        Space::new().width(Length::Fill),
        filter_chip(
            "Conflicts only",
            app.inventory_conflicts_only,
            Message::ToggleInventoryConflictsOnly,
        ),
    ]
    .spacing(4)
    .align_y(Alignment::Center);

    let folder_opts = inventory_folder_options(project);
    let mut folder_row = row![
        text("Folder:")
            .size(11)
            .color(theme::FG_SUBTLE)
            .width(Length::Fixed(58.0)),
        filter_chip(
            "All",
            app.inventory_folder_filter.is_none(),
            Message::SetInventoryFolderFilter(None),
        ),
    ]
    .spacing(4)
    .align_y(Alignment::Center);
    for (root, lbl) in folder_opts {
        let active = app.inventory_folder_filter.as_ref() == Some(&root);
        folder_row = folder_row.push(filter_chip(
            lbl,
            active,
            Message::SetInventoryFolderFilter(Some(root)),
        ));
    }

    let mut platform_row = row![
        text("Platform:")
            .size(11)
            .color(theme::FG_SUBTLE)
            .width(Length::Fixed(58.0)),
        filter_chip(
            "All",
            app.inventory_platform_filter == InventoryPlatformFilter::All,
            Message::SetInventoryPlatformFilter(InventoryPlatformFilter::All),
        ),
    ]
    .spacing(4)
    .align_y(Alignment::Center);
    for target in PlatformTarget::ALL {
        platform_row = platform_row.push(filter_chip(
            target.as_str(),
            app.inventory_platform_filter == InventoryPlatformFilter::Platform(target),
            Message::SetInventoryPlatformFilter(InventoryPlatformFilter::Platform(target)),
        ));
    }
    platform_row = platform_row.push(filter_chip(
        "Shared",
        app.inventory_platform_filter == InventoryPlatformFilter::Shared,
        Message::SetInventoryPlatformFilter(InventoryPlatformFilter::Shared),
    ));

    let mut kind_row = row![
        text("Kind:")
            .size(11)
            .color(theme::FG_SUBTLE)
            .width(Length::Fixed(58.0)),
        filter_chip(
            "All",
            app.inventory_kind_filter.is_none(),
            Message::SetInventoryKindFilter(None),
        ),
    ]
    .spacing(4)
    .align_y(Alignment::Center);
    for kind in [
        ComponentKind::Skill,
        ComponentKind::Rule,
        ComponentKind::Agent,
        ComponentKind::Command,
        ComponentKind::Hook,
        ComponentKind::McpServer,
    ] {
        kind_row = kind_row.push(filter_chip(
            component_kind_label(kind),
            app.inventory_kind_filter == Some(kind),
            Message::SetInventoryKindFilter(Some(kind)),
        ));
    }

    let has_active_filter = app.inventory_origin_filter != InventoryOriginFilter::All
        || app.inventory_folder_filter.is_some()
        || app.inventory_platform_filter != InventoryPlatformFilter::All
        || app.inventory_kind_filter.is_some()
        || app.inventory_conflicts_only;
    if has_active_filter {
        kind_row = kind_row.push(Space::new().width(Length::Fill));
        kind_row = kind_row.push(
            button(text("Reset").size(11).color(theme::LINK_BLUE))
                .padding([3, 8])
                .style(theme::ghost_button)
                .on_press(Message::ResetInventoryFilters),
        );
    }

    let filter_card = container(column![origin_row, folder_row, platform_row, kind_row].spacing(6))
        .padding([10, 14])
        .width(Length::Fill)
        .style(theme::grouped_card_style);

    // Build unified rows: Managed selections + Disk inventory entries (deduped)
    let primary_path = expand_tilde(project.primary_folder.trim());
    let mut selected_comp_ids = BTreeSet::new();
    let mut managed_rows: Vec<Element<'a, Message>> = Vec::new();

    if app.inventory_origin_filter != InventoryOriginFilter::Native {
        let folder_matches_primary = app
            .inventory_folder_filter
            .as_ref()
            .is_none_or(|f| f == &primary_path);
        let platform_matches_project = match app.inventory_platform_filter {
            InventoryPlatformFilter::All => true,
            InventoryPlatformFilter::Platform(p) => p == project.target_platform,
            InventoryPlatformFilter::Shared => false,
        };
        if folder_matches_primary && platform_matches_project {
            for id in &project.selected_ids {
                let resolved = app.resolve_component(id);
                let comp = resolved.map(|(_, _, _, c)| c);
                let display_id = comp.map(|c| c.id.as_str()).unwrap_or(id.as_str());
                selected_comp_ids.insert(display_id.to_string());

                if let Some(kind_filter) = app.inventory_kind_filter
                    && comp.is_some_and(|c| c.kind != kind_filter)
                {
                    continue;
                }
                let source_id_str = comp
                    .map(|c| c.source_id.as_str())
                    .or_else(|| id.split_once("::").map(|(s, _)| s))
                    .unwrap_or("unknown");
                let sync_state =
                    app.cached_component_sync_state(project, source_id_str, display_id);
                let has_collision = project
                    .cached_inventory
                    .collisions
                    .iter()
                    .any(|w| w.component_id == display_id);
                if app.inventory_conflicts_only
                    && sync_state != ComponentSyncState::Conflict
                    && !has_collision
                {
                    continue;
                }

                let short_sha = resolved
                    .and_then(|(_, _, idx, _)| idx.commit_sha.as_deref())
                    .map(|s| pa_core::truncate_prefix(s, 7));
                let unsupported = comp
                    .and_then(|c| adapter_for(project.target_platform).unsupported_reason(c.kind));
                let (code, t_bg, t_fg) = comp.map(|c| component_tile_spec(c.kind)).unwrap_or((
                    "CMP",
                    theme::TRACK_BG,
                    theme::FG_MUTED,
                ));
                let (orig_lbl, (orig_bg, orig_fg)) = match project.injection_mode {
                    InjectionMode::TeamCommitted => ("Team", theme::PILL_TEAM),
                    InjectionMode::LocalOverlay => ("Local Overlay", theme::PILL_LOCAL),
                };
                let desc = comp
                    .map(|c| c.description.as_str())
                    .unwrap_or("Not found in the currently indexed sources.");

                let mut meta_row = row![
                    text(display_id).size(13).color(theme::FG),
                    pill(orig_lbl, orig_bg, orig_fg, None),
                    pill("Primary", theme::PILL_GLOBAL.0, theme::PILL_GLOBAL.1, None),
                    pill(
                        format!("Source: {source_id_str}"),
                        theme::PILL_PLUGIN.0,
                        theme::PILL_PLUGIN.1,
                        None
                    ),
                ]
                .spacing(6)
                .align_y(Alignment::Center);
                if let Some(status_badge) = sync_state_pill(sync_state) {
                    meta_row = meta_row.push(status_badge);
                }
                if has_collision {
                    meta_row = meta_row.push(pill(
                        "Collision",
                        theme::PILL_DANGER.0,
                        theme::PILL_DANGER.1,
                        None,
                    ));
                }
                if let Some(c) = comp
                    && c.risk_tier != RiskTier::Tier0Declarative
                {
                    meta_row = meta_row.push(risk_tier_pill(c.risk_tier));
                }
                if unsupported.is_some() {
                    meta_row = meta_row.push(pill(
                        "Unsupported",
                        theme::PILL_WARN.0,
                        theme::PILL_WARN.1,
                        None,
                    ));
                }
                if let Some(sha) = short_sha {
                    meta_row = meta_row.push(pill(
                        format!("@ {sha}"),
                        theme::TRACK_BG,
                        theme::FG_MUTED,
                        None,
                    ));
                }

                managed_rows.push(
                    container(
                        row![
                            source_tile(code, t_bg, t_fg, 34.0),
                            column![
                                meta_row,
                                text(truncate(desc, 72)).size(12).color(theme::FG_MUTED),
                            ]
                            .spacing(3)
                            .width(Length::Fill),
                            row![
                                button(
                                    row![
                                        icons::icon(icons::COPY, 12.0, theme::FG_MUTED),
                                        text("Copy ID").size(11).color(theme::FG_MUTED),
                                    ]
                                    .spacing(4)
                                    .align_y(Alignment::Center),
                                )
                                .padding([5, 8])
                                .style(theme::ghost_button)
                                .on_press(Message::CopyComponentId(id.clone())),
                                button(text("Inspect").size(11))
                                    .padding([5, 10])
                                    .style(theme::secondary_button)
                                    .on_press(
                                        project
                                            .cached_inventory
                                            .components
                                            .iter()
                                            .find(|e| {
                                                e.ownership != ComponentOwnership::NativeUnmanaged
                                                    && e.folder_root == primary_path
                                                    && e.id == display_id
                                            })
                                            .map(|e| Message::InspectInventory {
                                                folder_root: e.folder_root.clone(),
                                                relative_path: e.relative_path.clone(),
                                            })
                                            .unwrap_or_else(|| {
                                                Message::InspectComponent(id.clone())
                                            }),
                                    ),
                                button(text("Remove").size(11))
                                    .padding([5, 10])
                                    .style(theme::ghost_danger_button)
                                    .on_press(Message::RequestToggleComponent(id.clone())),
                            ]
                            .spacing(6)
                            .align_y(Alignment::Center),
                        ]
                        .spacing(12)
                        .align_y(Alignment::Center),
                    )
                    .padding([12, 16])
                    .into(),
                );
            }
        }
    }

    let disk_entries = app.filtered_project_inventory(project);
    let mut disk_rows: Vec<Element<'a, Message>> = Vec::new();
    for entry in disk_entries {
        if entry.ownership != ComponentOwnership::NativeUnmanaged
            && entry.folder_root == primary_path
            && selected_comp_ids.contains(&entry.id)
        {
            continue;
        }
        disk_rows.push(inventory_item_row(app, project, entry));
    }

    let total_shown = managed_rows.len() + disk_rows.len();
    let unified_card: Element<'a, Message> = if total_shown == 0 {
        let empty_msg = if has_active_filter {
            "No components match the active filters."
        } else {
            "No managed selections or native project components discovered on disk."
        };
        container(
            column![
                icons::icon(icons::PLUGINS_GRID, 22.0, theme::FG_SUBTLE),
                text(empty_msg).size(13).color(theme::FG),
                text("Browse the Plugins catalog to stage components, or add folders containing existing agent configs.")
                    .size(12)
                    .color(theme::FG_MUTED),
                if has_active_filter {
                    button(text("Reset Filters").size(12))
                        .padding([7, 14])
                        .style(theme::secondary_button)
                        .on_press(Message::ResetInventoryFilters)
                } else {
                    button(text("Browse Catalog").size(12))
                        .padding([7, 14])
                        .style(theme::primary_button)
                        .on_press(Message::OpenPluginsCatalog)
                },
            ]
            .spacing(8)
            .align_x(Alignment::Center),
        )
        .padding(28)
        .width(Length::Fill)
        .center_x(Length::Fill)
        .style(theme::grouped_card_style)
        .into()
    } else {
        let mut rows = column![].spacing(0);
        let mut first = true;
        for row_el in managed_rows.into_iter().chain(disk_rows) {
            if !first {
                rows = rows.push(thin_divider());
            }
            first = false;
            rows = rows.push(row_el);
        }
        container(rows)
            .width(Length::Fill)
            .style(theme::grouped_card_style)
            .into()
    };

    let list_section = column![
        row![
            text("Project Components").size(14).color(theme::FG),
            pill(
                total_shown.to_string(),
                theme::TRACK_BG,
                theme::FG_MUTED,
                None,
            ),
            Space::new().width(Length::Fill),
            text(if app.allow_sidebar_file_edits {
                "Click an item to view or edit in Right Sidebar"
            } else {
                "Read-only inspection (editing disabled in Settings)"
            })
            .size(11)
            .color(theme::FG_SUBTLE),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
        unified_card,
    ]
    .spacing(8);

    let mut page = column![header, summary_bar];
    let cross_collisions = app.active_cross_source_collisions();
    if !cross_collisions.is_empty() {
        page = page.push(cross_source_collision_banner(
            &cross_collisions,
            app.namespace_colliding_slugs,
        ));
    }
    if !project.cached_inventory.collisions.is_empty() {
        page = page.push(collision_warnings_card(
            &project.cached_inventory.collisions,
        ));
    }
    page = page.push(filter_card).push(list_section);
    page.spacing(16).into()
}

fn inventory_item_row<'a>(
    app: &'a Cockpit,
    project: &'a crate::state::ProjectEntry,
    entry: &'a NativeComponentEntry,
) -> Element<'a, Message> {
    let inspected = matches!(
        &app.inspected_id,
        Some(InspectedTarget::Inventory {
            folder_root,
            relative_path,
        }) if folder_root == &entry.folder_root && relative_path == &entry.relative_path
    );
    let (code, t_bg, t_fg) = component_tile_spec(entry.kind);
    let folder_lbl = folder_attribution_label(&entry.folder_role);
    let (folder_bg, folder_fg) = if matches!(entry.folder_role, FolderRole::Primary) {
        theme::PILL_GLOBAL
    } else {
        (theme::TRACK_BG, theme::FG_MUTED)
    };
    let (orig_lbl, (orig_bg, orig_fg)) = match entry.ownership {
        ComponentOwnership::ManagedTeam => ("Team", theme::PILL_TEAM),
        ComponentOwnership::ManagedLocalOverlay => ("Local Overlay", theme::PILL_LOCAL),
        ComponentOwnership::NativeUnmanaged => ("Native", (theme::TRACK_BG, theme::FG_SOFT)),
    };
    let is_unmanaged = entry.ownership == ComponentOwnership::NativeUnmanaged;
    let is_sensitive_unmanaged = is_unmanaged
        && (entry.risk_tier != RiskTier::Tier0Declarative
            || matches!(
                entry.kind,
                ComponentKind::Hook | ComponentKind::Command | ComponentKind::McpServer
            ));
    let has_collision = !entry_collisions(project, entry).is_empty();
    let has_disk_conflict = entry_has_conflict(project, entry);

    let mut meta_row = row![
        text(&entry.id).size(13).color(theme::FG),
        pill(orig_lbl, orig_bg, orig_fg, None),
        pill(folder_lbl, folder_bg, folder_fg, None),
        pill(
            platform_label(entry.platform),
            theme::TRACK_BG,
            theme::FG_MUTED,
            None,
        ),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    if entry.risk_tier != RiskTier::Tier0Declarative {
        meta_row = meta_row.push(risk_tier_pill(entry.risk_tier));
    }
    if is_sensitive_unmanaged {
        meta_row = meta_row.push(pill(
            "Unmanaged",
            if entry.risk_tier == RiskTier::Tier2Runtime {
                theme::PILL_DANGER.0
            } else {
                theme::PILL_WARN.0
            },
            if entry.risk_tier == RiskTier::Tier2Runtime {
                theme::TIER2_RED
            } else {
                theme::TIER1_AMBER
            },
            None,
        ));
    } else if is_unmanaged {
        meta_row = meta_row.push(pill("Unmanaged", theme::TRACK_BG, theme::FG_SUBTLE, None));
    }
    if has_collision {
        meta_row = meta_row.push(pill(
            "Collision",
            theme::PILL_DANGER.0,
            theme::PILL_DANGER.1,
            None,
        ));
    } else if has_disk_conflict {
        meta_row = meta_row.push(pill(
            "Conflict",
            theme::PILL_DANGER.0,
            theme::PILL_DANGER.1,
            None,
        ));
    }

    let tok_label = format!("~{} tok", entry.token_estimate.total_tokens);
    let sub_text = if entry.paths.is_empty() {
        entry.relative_path.clone()
    } else {
        format!(
            "{} · paths: {}",
            entry.relative_path,
            entry.paths.join(", ")
        )
    };

    button(
        row![
            source_tile(code, t_bg, t_fg, 34.0),
            column![
                meta_row,
                text(truncate(&sub_text, 82))
                    .size(11)
                    .color(theme::FG_MUTED),
            ]
            .spacing(3)
            .width(Length::Fill),
            text(tok_label).size(11).color(theme::FG_SUBTLE),
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    )
    .padding([11, 16])
    .width(Length::Fill)
    .style(theme::borderless_row_button(inspected))
    .on_press(Message::InspectInventory {
        folder_root: entry.folder_root.clone(),
        relative_path: entry.relative_path.clone(),
    })
    .into()
}

fn breakdown_row<'a>(
    app: &'a Cockpit,
    cat: BreakdownCategory,
    color: Color,
    label: &'a str,
    tokens: usize,
    limit: f32,
    items: Vec<(String, usize)>,
) -> Element<'a, Message> {
    let pct = (tokens as f32 / limit) * 100.0;
    let is_open = app.expanded_breakdown == Some(cat);
    let action_txt = if is_open {
        format!(
            "Hide {} breakdown{}",
            items.len(),
            if items.len() == 1 { "" } else { "s" }
        )
    } else {
        format!(
            "Show {} breakdown{}",
            items.len(),
            if items.len() == 1 { "" } else { "s" }
        )
    };

    let head = row![
        dot_label(color, format!("{label} ({tokens} tokens)  {pct:.1}%")),
        Space::new().width(Length::Fill),
        button(text(action_txt).size(12).color(theme::LINK_BLUE))
            .padding([1, 4])
            .style(theme::ghost_button)
            .on_press(Message::ToggleBreakdown(cat)),
    ]
    .align_y(Alignment::Center);

    if !is_open || items.is_empty() {
        return head.into();
    }

    let mut rows = column![].spacing(4);
    for (name, tok) in items {
        rows = rows.push(row![
            text(name).size(11).color(theme::FG),
            Space::new().width(Length::Fill),
            text(format!("{tok} tok")).size(11).color(theme::FG_SUBTLE),
        ]);
    }
    column![
        head,
        container(rows)
            .padding([7, 12])
            .width(Length::Fill)
            .style(theme::code_box_style),
    ]
    .spacing(6)
    .into()
}

fn diff_sync_view<'a>(app: &'a Cockpit, _budget: pa_core::BudgetSummary) -> Element<'a, Message> {
    let Some(project) = app.active_project() else {
        return text("Select a project first.")
            .size(13)
            .color(theme::FG_MUTED)
            .into();
    };

    let mut target_cards = column![].spacing(12);
    let mut excluded_paths = BTreeSet::new();

    if let Some(multi) = &project.last_multi_report {
        for target_res in &multi.targets {
            for p in &target_res.report.excluded_overlay_paths {
                excluded_paths.insert(p.clone());
            }
            let heading = if target_res.is_primary {
                format!("Primary · {}", target_res.target_root.display())
            } else {
                format!("External Target · {}", target_res.target_root.display())
            };
            let scope_lbl = if target_res.effective_scopes.is_empty() {
                String::from("paths: all files")
            } else {
                format!("paths: {}", target_res.effective_scopes.join(", "))
            };
            target_cards = target_cards.push(diff_target_card(
                heading,
                scope_lbl,
                &target_res.report.plan.changes,
            ));
        }
    } else if let Some(rep) = &project.last_report {
        for p in &rep.excluded_overlay_paths {
            excluded_paths.insert(p.clone());
        }
        target_cards = target_cards.push(diff_target_card(
            format!("Primary · {}", project.primary_folder),
            if project.scope_glob.trim().is_empty() {
                String::from("paths: all files")
            } else {
                format!("paths: {}", project.scope_glob.trim())
            },
            &rep.plan.changes,
        ));
    } else {
        if project.injection_mode == InjectionMode::LocalOverlay {
            let adapter = adapter_for(project.target_platform);
            let (_, target_keys) = app.resolve_selected_with_deps(project);
            for key in &target_keys {
                if let Some((_, _, _, comp)) = app.resolve_component(key)
                    && let Some(rel) = adapter.target_path_for(Path::new(""), comp.kind, &comp.id)
                {
                    excluded_paths.insert(rel.to_string_lossy().replace('\\', "/"));
                }
            }
        }
        target_cards = target_cards.push(
            container(
                container(
                    text("Click Preview Dry-Run to inspect atomic changes before writing to disk.")
                        .size(12)
                        .color(theme::FG_MUTED),
                )
                .padding([14, 16]),
            )
            .width(Length::Fill)
            .style(theme::grouped_card_style),
        );
    }

    let exclude_preview = if excluded_paths.is_empty() {
        String::from("No local overlay files excluded.")
    } else {
        let mut lines = vec![String::from("# BEGIN plugin-agent local overlay (managed)")];
        lines.extend(excluded_paths);
        lines.push(String::from("# END plugin-agent local overlay"));
        lines.join("\n")
    };

    let mut page = column![
        row![
            column![
                text("Diff & Sync Preview").size(22).color(theme::FG),
                text(format!(
                    "{} · atomic write to manifest.toml & lock.json",
                    project.name
                ))
                .size(12)
                .color(theme::FG_MUTED),
            ]
            .spacing(2)
            .width(Length::Fill),
            button(text("Preview Dry-Run").size(12))
                .padding([7, 12])
                .style(theme::secondary_button)
                .on_press(Message::ComputeDryRun),
            button(text("Apply Atomic Sync").size(12))
                .padding([7, 14])
                .style(theme::primary_button)
                .on_press(Message::ApplySync),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    ];
    let cross_collisions = app.active_cross_source_collisions();
    if !cross_collisions.is_empty() {
        page = page.push(cross_source_collision_banner(
            &cross_collisions,
            app.namespace_colliding_slugs,
        ));
    }
    if !project.cached_inventory.collisions.is_empty() {
        page = page.push(collision_warnings_card(
            &project.cached_inventory.collisions,
        ));
    }
    page.push(target_cards)
        .push(
            column![
                text("MANAGED .git/info/exclude (LOCAL OVERLAY)")
                    .size(10)
                    .color(theme::FG_SUBTLE),
                container(text(exclude_preview).size(11).color(theme::FG_MUTED))
                    .padding(12)
                    .width(Length::Fill)
                    .style(theme::code_box_style),
            ]
            .spacing(6),
        )
        .spacing(18)
        .into()
}

fn diff_target_card<'a>(
    heading: String,
    scope_lbl: String,
    plan_changes: &'a [pa_core::PlannedFileChange],
) -> Element<'a, Message> {
    let mut rows = column![].spacing(0);
    if plan_changes.is_empty() {
        rows = rows.push(
            container(
                text("Everything is in sync — zero pending file writes.")
                    .size(12)
                    .color(theme::FG_MUTED),
            )
            .padding([12, 16]),
        );
    } else {
        for (i, ch) in plan_changes.iter().enumerate() {
            if i > 0 {
                rows = rows.push(thin_divider());
            }
            let (badge, (bg, fg)) = match ch.action {
                SyncActionKind::Create | SyncActionKind::Update => ("WRITE", theme::PILL_GLOBAL),
                SyncActionKind::Remove => ("REMOVE", theme::PILL_WARN),
                SyncActionKind::ConflictLocalModified => ("CONFLICT", theme::PILL_DANGER),
                SyncActionKind::Unchanged => ("CLEAN", theme::PILL_TEAM),
            };
            rows = rows.push(
                container(
                    row![
                        text(ch.relative_path.clone())
                            .size(12)
                            .color(theme::FG)
                            .width(Length::Fill),
                        pill(badge, bg, fg, None),
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center),
                )
                .padding([10, 16]),
            );
        }
    }

    column![
        row![
            text(heading).size(13).color(theme::FG).width(Length::Fill),
            pill(scope_lbl, theme::TRACK_BG, theme::FG_MUTED, None),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
        container(rows)
            .width(Length::Fill)
            .style(theme::grouped_card_style),
    ]
    .spacing(6)
    .into()
}

fn right_sidebar_pane<'a>(
    app: &'a Cockpit,
    preview: Option<pa_core::GraphPreview>,
) -> Element<'a, Message> {
    let pane_w = if app.right_sidebar_expanded {
        (app.viewport_size.0 * 0.40).clamp(360.0, 540.0)
    } else {
        (app.viewport_size.0 * 0.28).clamp(260.0, 360.0)
    };

    let mut top_controls = row![].spacing(6).align_y(Alignment::Center);
    if app.inspected_id.is_some() {
        top_controls = top_controls.push(
            button(
                row![
                    icons::icon(icons::ARROW_LEFT, 12.0, theme::FG_MUTED),
                    text("Back").size(11).color(theme::FG_MUTED),
                ]
                .spacing(5)
                .align_y(Alignment::Center),
            )
            .padding([4, 8])
            .style(theme::ghost_button)
            .on_press(Message::BackToRightHome),
        );
    }
    top_controls = top_controls
        .push(Space::new().width(Length::Fill))
        .push(icon_btn(
            icons::DIFF_SPLIT,
            13.0,
            if app.right_sidebar_expanded {
                theme::LINK_BLUE
            } else {
                theme::FG_MUTED
            },
            Message::ToggleRightSidebarExpanded,
            if app.right_sidebar_expanded {
                "Restore right sidebar width"
            } else {
                "Expand right sidebar width"
            },
        ))
        .push(icon_btn(
            icons::SIDEBAR_TOGGLE,
            13.0,
            theme::FG_MUTED,
            Message::ToggleRightSidebar,
            "Hide right sidebar (Ctrl+Shift+B)",
        ));

    let body: Element<'_, Message> = match &app.inspected_id {
        None => right_sidebar_home(app),
        Some(InspectedTarget::Catalog(id)) => {
            if let Some((_, _, idx, comp)) = app.resolve_component(id) {
                catalog_inspector_panel(app, comp, idx.commit_sha.as_deref(), preview)
            } else {
                right_sidebar_missing("Component not found in active catalog sources.")
            }
        }
        Some(InspectedTarget::Inventory { .. }) => {
            if let Some(entry) = app.resolve_inspected_inventory() {
                inventory_inspector_panel(app, entry)
            } else {
                right_sidebar_missing("Project component is no longer on disk.")
            }
        }
        Some(InspectedTarget::FilePath(path)) => file_path_inspector_panel(app, path),
    };

    let pane_content = column![top_controls, body].spacing(12).height(Length::Fill);

    container(pane_content)
        .padding([12, 16])
        .width(Length::Fixed(pane_w))
        .height(Length::Fill)
        .style(if app.inspected_id.is_some() {
            theme::drawer_style
        } else {
            theme::inset_canvas_style
        })
        .into()
}

fn right_sidebar_missing<'a>(msg: &'a str) -> Element<'a, Message> {
    column![
        text(msg).size(12).color(theme::FG_MUTED),
        button(text("Back to Quick Access").size(11))
            .padding([6, 12])
            .style(theme::secondary_button)
            .on_press(Message::BackToRightHome),
    ]
    .spacing(10)
    .into()
}

fn right_sidebar_home(app: &Cockpit) -> Element<'_, Message> {
    let search_input = text_input(
        "Search or enter a file path or skill...",
        &app.right_search_query,
    )
    .id(iced::widget::Id::new(RIGHT_SEARCH_ID))
    .on_input(Message::RightSearchChanged)
    .on_submit(Message::SubmitRightSearch)
    .padding([9, 14])
    .size(12)
    .width(Length::Fill)
    .style(theme::search_input);

    let mut content = column![Space::new().height(Length::Fixed(18.0)), search_input,].spacing(12);

    if let Some(banner) = dirty_nav_banner(app) {
        content = content.push(banner);
    }

    if !app.right_search_query.trim().is_empty() {
        let results = app.right_search_results();
        if results.is_empty() {
            content = content.push(
                text("No matches yet — press Enter to open an exact file path.")
                    .size(11)
                    .color(theme::FG_SUBTLE),
            );
        } else {
            let mut list = column![].spacing(4);
            for item in results {
                let target_msg = match item.target {
                    InspectedTarget::Catalog(id) => Message::InspectComponent(id),
                    InspectedTarget::Inventory {
                        folder_root,
                        relative_path,
                    } => Message::InspectInventory {
                        folder_root,
                        relative_path,
                    },
                    InspectedTarget::FilePath(p) => Message::InspectFilePath(p),
                };
                list = list.push(
                    button(
                        row![
                            column![
                                text(item.label).size(12).color(theme::FG),
                                text(truncate(&item.subtitle, 36))
                                    .size(10)
                                    .color(theme::FG_SUBTLE),
                            ]
                            .spacing(2)
                            .width(Length::Fill),
                            pill(item.badge, theme::TRACK_BG, theme::FG_MUTED, None),
                        ]
                        .spacing(8)
                        .align_y(Alignment::Center),
                    )
                    .padding([7, 10])
                    .width(Length::Fill)
                    .style(theme::borderless_row_button(false))
                    .on_press(target_msg),
                );
            }
            content = content.push(scrollable(list).height(Length::Fixed(220.0)));
        }
    }

    let quick_row = |ic, label: &'static str, trailing: Option<&'static str>, msg: Message| {
        let mut r = row![
            icons::icon(ic, 14.0, theme::FG_MUTED),
            text(label)
                .size(12)
                .color(theme::FG_SOFT)
                .width(Length::Fill),
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        if let Some(t) = trailing {
            r = r.push(text(t).size(12).color(theme::FG_SUBTLE));
        }
        button(r)
            .padding([8, 10])
            .width(Length::Fill)
            .style(theme::borderless_row_button(false))
            .on_press(msg)
    };

    let quick_access = column![
        quick_row(
            icons::SKILL_DOC,
            "Open File",
            None,
            Message::PickOpenFileNative
        ),
        quick_row(
            icons::DIFF_SPLIT,
            "Terminal · Dry-Run Diff",
            None,
            Message::OpenDiffView,
        ),
        quick_row(
            icons::PLUGINS_GRID,
            "Browser · Catalog",
            None,
            Message::OpenPluginsCatalog,
        ),
        quick_row(
            icons::MCP_PLUG,
            "Plugins",
            Some(">"),
            Message::OpenPluginsInstalled,
        ),
    ]
    .spacing(2);

    content = content
        .push(quick_access)
        .push(Space::new().height(Length::Fill));

    if !app.allow_sidebar_file_edits {
        content = content.push(
            text("Right-sidebar editing is disabled in Settings → Permissions.")
                .size(10)
                .color(theme::FG_SUBTLE),
        );
    } else {
        content = content.push(
            text("Select any skill, rule, or project file to inspect or edit in place.")
                .size(10)
                .color(theme::FG_SUBTLE),
        );
    }

    content.height(Length::Fill).into()
}

fn dirty_nav_banner<'a>(app: &'a Cockpit) -> Option<Element<'a, Message>> {
    app.pending_inspector_nav.as_ref()?;
    Some(
        container(
            column![
                row![
                    icons::icon(icons::WARNING_TRIANGLE, 13.0, theme::TIER1_AMBER),
                    text("Unsaved changes in editor")
                        .size(12)
                        .color(theme::TIER1_AMBER),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
                text("Save or discard your edits before navigating away.")
                    .size(11)
                    .color(theme::FG_SOFT),
                row![
                    button(text("Save & Continue").size(11))
                        .padding([5, 9])
                        .style(theme::primary_button)
                        .on_press(Message::ConfirmPendingSaveAndContinue),
                    button(text("Discard Changes").size(11))
                        .padding([5, 9])
                        .style(theme::danger_button)
                        .on_press(Message::ConfirmPendingDiscardAndContinue),
                    button(text("Cancel").size(11))
                        .padding([5, 8])
                        .style(theme::ghost_button)
                        .on_press(Message::CancelPendingNav),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            ]
            .spacing(8),
        )
        .padding(10)
        .width(Length::Fill)
        .style(|_| container::Style {
            background: Some(iced::Background::Color(Color::from_rgb(
                0.118, 0.086, 0.043,
            ))),
            border: iced::Border {
                color: theme::TIER1_AMBER,
                width: 1.0,
                radius: 8.0.into(),
            },
            ..Default::default()
        })
        .into(),
    )
}

fn file_ru_section<'a>(app: &'a Cockpit, file: &'a InspectedFileState) -> Element<'a, Message> {
    let mut section = column![].spacing(8).height(Length::Fill);

    if let Some(banner) = dirty_nav_banner(app) {
        section = section.push(banner);
    }

    if file.external_conflict {
        section = section.push(
            container(
                column![
                    row![
                        icons::icon(icons::WARNING_TRIANGLE, 13.0, theme::TIER2_RED),
                        text("External file change detected")
                            .size(12)
                            .color(theme::DANGER_FG),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                    text("Disk contents changed after this file was opened.")
                        .size(11)
                        .color(theme::FG_SOFT),
                    row![
                        button(text("Reload from Disk").size(11))
                            .padding([5, 9])
                            .style(theme::secondary_button)
                            .on_press(Message::ReloadInspectedFileFromDisk),
                        button(text("Overwrite External Change").size(11))
                            .padding([5, 9])
                            .style(theme::danger_button)
                            .on_press(Message::OverwriteExternalChange),
                    ]
                    .spacing(6),
                ]
                .spacing(8),
            )
            .padding(10)
            .width(Length::Fill)
            .style(theme::modal_style(theme::TIER2_RED)),
        );
    }

    let mut status_row = row![
        pill(
            if file.editable {
                "Editable"
            } else {
                "Read-Only"
            },
            if file.editable {
                theme::PILL_TEAM.0
            } else {
                theme::TRACK_BG
            },
            if file.editable {
                theme::PILL_TEAM.1
            } else {
                theme::FG_MUTED
            },
            None,
        ),
        pill(
            &file.source_label,
            theme::PILL_GLOBAL.0,
            theme::PILL_GLOBAL.1,
            None
        ),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    if file.dirty {
        status_row = status_row.push(pill(
            "Unsaved",
            theme::PILL_WARN.0,
            theme::PILL_WARN.1,
            None,
        ));
    }
    status_row = status_row.push(Space::new().width(Length::Fill)).push(
        text(format!(
            "{} lines · ~{} tok",
            file.line_count, file.token_count
        ))
        .size(10)
        .color(theme::FG_SUBTLE),
    );
    section = section.push(status_row);

    if file.editable {
        let can_save = file.dirty && file.validation_error.is_none();
        let mut toolbar = row![
            segmented_switcher(vec![
                (
                    "Preview".into(),
                    !file.edit_mode,
                    if file.edit_mode {
                        Message::ToggleEditMode
                    } else {
                        Message::Noop
                    },
                ),
                (
                    "Edit".into(),
                    file.edit_mode,
                    if file.edit_mode {
                        Message::Noop
                    } else {
                        Message::ToggleEditMode
                    },
                ),
            ]),
            Space::new().width(Length::Fill),
        ]
        .spacing(6)
        .align_y(Alignment::Center);

        if file.dirty {
            toolbar = toolbar.push(
                button(
                    row![
                        icons::icon(icons::ROLLBACK, 11.0, theme::FG_MUTED),
                        text("Revert").size(11),
                    ]
                    .spacing(4)
                    .align_y(Alignment::Center),
                )
                .padding([5, 10])
                .style(theme::secondary_button)
                .on_press(Message::RevertInspectedFile),
            );
        }

        let mut save_btn = button(text("Save").size(11))
            .padding([5, 12])
            .style(if can_save {
                theme::primary_button
            } else {
                theme::secondary_button
            });
        if can_save {
            save_btn = save_btn.on_press(Message::SaveInspectedFile);
        }
        toolbar = toolbar.push(save_btn);
        section = section.push(toolbar);
    } else if let Some(reason) = &file.read_only_reason {
        section = section.push(
            container(text(reason).size(11).color(theme::FG_MUTED))
                .padding([7, 10])
                .width(Length::Fill)
                .style(theme::code_box_style),
        );
    }

    if let Some(err) = &file.validation_error {
        section = section.push(
            container(
                row![
                    icons::icon(icons::WARNING_TRIANGLE, 12.0, theme::TIER1_AMBER),
                    text(format!("SKILL.md frontmatter: {err}"))
                        .size(11)
                        .color(theme::TIER1_AMBER),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .padding([7, 10])
            .width(Length::Fill)
            .style(theme::code_box_style),
        );
    }

    let body_box: Element<'_, Message> = if file.editable && file.edit_mode {
        text_editor(&file.content)
            .on_action(Message::EditorAction)
            .height(Length::Fill)
            .padding(10)
            .size(12)
            .style(theme::text_editor_style)
            .into()
    } else {
        scrollable(
            container(text(file.content.text()).size(12).color(theme::FG_SOFT))
                .padding(10)
                .width(Length::Fill)
                .style(theme::code_box_style),
        )
        .height(Length::Fill)
        .into()
    };

    section = section.push(body_box);
    section.into()
}

fn catalog_inspector_panel<'a>(
    app: &'a Cockpit,
    comp: &'a DiscoveredComponent,
    source_sha: Option<&'a str>,
    preview: Option<pa_core::GraphPreview>,
) -> Element<'a, Message> {
    let comp_key = make_selection_key(&comp.source_id, &comp.id);
    let active_project = app.active_project();
    let sync_state = active_project
        .map(|p| app.cached_component_sync_state(p, &comp.source_id, &comp.id))
        .unwrap_or(ComponentSyncState::NotSelected);
    let selected = sync_state != ComponentSyncState::NotSelected;
    let unsupported_reason =
        active_project.and_then(|p| adapter_for(p.target_platform).unsupported_reason(comp.kind));
    let (code, t_bg, t_fg) = component_tile_spec(comp.kind);
    let (risk_lbl, (r_bg, r_fg)) = match comp.risk_tier {
        RiskTier::Tier0Declarative => ("Tier 0 · Text", theme::PILL_LOCAL),
        RiskTier::Tier1Executable => ("Tier 1 · Script", theme::PILL_WARN),
        RiskTier::Tier2Runtime => ("Tier 2 · Runtime", theme::PILL_DANGER),
    };
    let deps_count = app.preview_cache.inspected_component_deps;
    let _ = preview;
    let sha_short = source_sha
        .map(|s| pa_core::truncate_prefix(s, 7))
        .unwrap_or("unversioned");

    let mut badges = row![
        pill(risk_lbl, r_bg, r_fg, None),
        pill(
            &comp.source_id,
            theme::PILL_PLUGIN.0,
            theme::PILL_PLUGIN.1,
            None
        ),
        pill(
            format!("@ {sha_short}"),
            theme::TRACK_BG,
            theme::FG_MUTED,
            None
        ),
    ]
    .spacing(6);
    if let Some(status_badge) = sync_state_pill(sync_state) {
        badges = badges.push(status_badge);
    }
    if unsupported_reason.is_some() {
        badges = badges.push(pill(
            "Unsupported",
            theme::PILL_WARN.0,
            theme::PILL_WARN.1,
            None,
        ));
    }

    let mut body_col = column![
        row![
            source_tile(code, t_bg, t_fg, 28.0),
            text(&comp.id).size(14).color(theme::FG).width(Length::Fill),
            icon_btn(
                icons::CLOSE,
                14.0,
                theme::FG_SUBTLE,
                Message::CloseInspector,
                "Close inspector (Esc)",
            ),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
        badges,
        text(truncate(&comp.description, 140))
            .size(12)
            .color(theme::FG_MUTED),
        text(format!(
            "Path: {} · Transitive deps: {deps_count}",
            comp.relative_path.to_string_lossy()
        ))
        .size(10)
        .color(theme::FG_SUBTLE),
    ]
    .spacing(8);

    if let Some(reason) = unsupported_reason {
        body_col = body_col.push(
            container(
                row![
                    icons::icon(icons::WARNING_TRIANGLE, 13.0, theme::TIER1_AMBER),
                    text(reason).size(11).color(theme::TIER1_AMBER),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .padding(8)
            .width(Length::Fill)
            .style(theme::code_box_style),
        );
    }

    if let Some(file) = &app.inspected_file {
        body_col = body_col.push(file_ru_section(app, file));
    } else {
        body_col = body_col.push(Space::new().height(Length::Fill));
    }

    let no_project = active_project.is_none();
    let blocked = (unsupported_reason.is_some() || no_project) && !selected;
    let cta_lbl = if selected {
        "Remove from Project"
    } else if no_project {
        "Create a Project First"
    } else if unsupported_reason.is_some() {
        "Unsupported on Platform"
    } else {
        "Stage for Project"
    };

    let mut cta_btn = button(text(cta_lbl).size(12))
        .padding([9, 14])
        .width(Length::Fill)
        .style(if selected || blocked {
            theme::secondary_button
        } else {
            theme::primary_button
        });
    if !blocked {
        cta_btn = cta_btn.on_press(Message::RequestToggleComponent(comp_key.clone()));
    }

    let standalone_actions = row![
        button(text("Save Pinned").size(11))
            .padding([6, 10])
            .width(Length::FillPortion(1))
            .style(theme::secondary_button)
            .on_press(Message::SaveStandaloneSkill {
                key: comp_key.clone(),
                detach: false,
            }),
        button(text("Detach / Fork").size(11))
            .padding([6, 10])
            .width(Length::FillPortion(1))
            .style(theme::secondary_button)
            .on_press(Message::SaveStandaloneSkill {
                key: comp_key,
                detach: true,
            }),
    ]
    .spacing(8);

    body_col
        .push(thin_divider())
        .push(standalone_actions)
        .push(cta_btn)
        .height(Length::Fill)
        .into()
}

fn inventory_inspector_panel<'a>(
    app: &'a Cockpit,
    entry: &'a NativeComponentEntry,
) -> Element<'a, Message> {
    let project = app.active_project();
    let (code, t_bg, t_fg) = component_tile_spec(entry.kind);
    let (orig_lbl, (orig_bg, orig_fg)) = match entry.ownership {
        ComponentOwnership::ManagedTeam => ("Team", theme::PILL_TEAM),
        ComponentOwnership::ManagedLocalOverlay => ("Local Overlay", theme::PILL_LOCAL),
        ComponentOwnership::NativeUnmanaged => {
            ("Native · Unmanaged", (theme::TRACK_BG, theme::FG_SOFT))
        }
    };
    let folder_lbl = folder_attribution_label(&entry.folder_role);
    let (folder_bg, folder_fg) = if matches!(entry.folder_role, FolderRole::Primary) {
        theme::PILL_GLOBAL
    } else {
        (theme::TRACK_BG, theme::FG_MUTED)
    };
    let collisions = project
        .map(|p| entry_collisions(p, entry))
        .unwrap_or_default();
    let short_hash = pa_core::truncate_prefix(&entry.content_hash, 12);
    let full_path = entry.folder_root.join(&entry.relative_path);
    let containing_dir = full_path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| entry.folder_root.clone());

    let mut body_col = column![
        row![
            source_tile(code, t_bg, t_fg, 28.0),
            text(&entry.id)
                .size(14)
                .color(theme::FG)
                .width(Length::Fill),
            icon_btn(
                icons::CLOSE,
                14.0,
                theme::FG_SUBTLE,
                Message::CloseInspector,
                "Close inspector (Esc)",
            ),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
        row![
            pill(orig_lbl, orig_bg, orig_fg, None),
            pill(folder_lbl, folder_bg, folder_fg, None),
            pill(
                platform_label(entry.platform),
                theme::TRACK_BG,
                theme::FG_MUTED,
                None,
            ),
            risk_tier_pill(entry.risk_tier),
        ]
        .spacing(5),
        text(format!(
            "{} · sha256: {short_hash} · ~{} tok",
            entry.relative_path, entry.token_estimate.total_tokens
        ))
        .size(10)
        .color(theme::FG_SUBTLE),
    ]
    .spacing(8);

    if entry.ownership == ComponentOwnership::NativeUnmanaged
        && (entry.risk_tier != RiskTier::Tier0Declarative
            || matches!(
                entry.kind,
                ComponentKind::Hook | ComponentKind::Command | ComponentKind::McpServer
            ))
    {
        let accent = if entry.risk_tier == RiskTier::Tier2Runtime {
            theme::TIER2_RED
        } else {
            theme::TIER1_AMBER
        };
        let notice = if entry.risk_tier == RiskTier::Tier2Runtime {
            "Unmanaged Tier 2 external server/runtime config — review carefully."
        } else {
            "Unmanaged Tier 1 executable script/hook — runs outside approval gates."
        };
        body_col = body_col.push(
            container(
                row![
                    icons::icon(icons::WARNING_TRIANGLE, 12.0, accent),
                    text(notice).size(11).color(accent),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .padding(8)
            .width(Length::Fill)
            .style(theme::code_box_style),
        );
    }

    if !collisions.is_empty() {
        let mut warn_col = column![
            text(format!("COLLISION WARNINGS ({})", collisions.len()))
                .size(10)
                .color(theme::TIER1_AMBER),
        ]
        .spacing(3);
        for w in collisions.iter().take(2) {
            warn_col = warn_col.push(text(&w.message).size(10).color(theme::FG_SOFT));
        }
        body_col = body_col.push(
            container(warn_col)
                .padding(8)
                .width(Length::Fill)
                .style(theme::code_box_style),
        );
    }

    if let Some(file) = &app.inspected_file {
        body_col = body_col.push(file_ru_section(app, file));
    } else {
        body_col = body_col.push(Space::new().height(Length::Fill));
    }

    let open_btn = button(
        row![
            icons::icon(icons::FOLDER, 13.0, theme::FG),
            text("Open Containing Folder").size(12).color(theme::FG),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .padding([9, 14])
    .width(Length::Fill)
    .style(theme::secondary_button)
    .on_press(Message::OpenContainingFolder(containing_dir));

    body_col
        .push(thin_divider())
        .push(open_btn)
        .height(Length::Fill)
        .into()
}

fn file_path_inspector_panel<'a>(app: &'a Cockpit, path: &'a Path) -> Element<'a, Message> {
    let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let containing_dir = path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| path.to_path_buf());

    let mut body_col = column![
        row![
            source_tile("FIL", theme::PILL_LOCAL.0, theme::PILL_LOCAL.1, 28.0),
            text(file_name)
                .size(14)
                .color(theme::FG)
                .width(Length::Fill),
            icon_btn(
                icons::CLOSE,
                14.0,
                theme::FG_SUBTLE,
                Message::CloseInspector,
                "Close inspector (Esc)",
            ),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
        text(path.display().to_string())
            .size(10)
            .color(theme::FG_SUBTLE),
    ]
    .spacing(8);

    if let Some(file) = &app.inspected_file {
        body_col = body_col.push(file_ru_section(app, file));
    } else {
        body_col = body_col.push(Space::new().height(Length::Fill));
    }

    let open_btn = button(
        row![
            icons::icon(icons::FOLDER, 13.0, theme::FG),
            text("Open Containing Folder").size(12).color(theme::FG),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .padding([9, 14])
    .width(Length::Fill)
    .style(theme::secondary_button)
    .on_press(Message::OpenContainingFolder(containing_dir));

    body_col
        .push(thin_divider())
        .push(open_btn)
        .height(Length::Fill)
        .into()
}

fn overlay_view(app: &Cockpit) -> Element<'_, Message> {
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

fn workspace_overflow_menu<'a>(app: &'a Cockpit) -> Element<'a, Message> {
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

fn project_context_menu<'a>(app: &'a Cockpit, idx: usize) -> Element<'a, Message> {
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

fn create_project_modal(app: &Cockpit) -> Element<'_, Message> {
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

fn settings_modal<'a>(app: &'a Cockpit, active: SettingsSection) -> Element<'a, Message> {
    let nav_btn = |ic, label: &'a str, sec: SettingsSection| -> Element<'a, Message> {
        nav_row(ic, label, active == sec, Message::OpenSettings(sec))
    };

    let matched = matching_settings_sections(app);

    let mut left_col = column![
        text_input("Search settings", &app.settings_search)
            .id(iced::widget::Id::new(SETTINGS_SEARCH_ID))
            .on_input(Message::SettingsSearchChanged)
            .padding([7, 10])
            .size(12)
            .style(theme::search_input),
    ]
    .spacing(6);

    let mut any_match = false;

    if matched.general {
        any_match = true;
        left_col = left_col.push(text("PREFERENCES").size(10).color(theme::FG_SUBTLE));
        left_col = left_col.push(nav_btn(
            icons::SETTINGS,
            "General",
            SettingsSection::General,
        ));
    }

    if !matched.safety.is_empty() {
        any_match = true;
        left_col = left_col.push(text("INJECTION & SAFETY").size(10).color(theme::FG_SUBTLE));
        for sec in matched.safety {
            let (ic, label) = match sec {
                SettingsSection::Defaults => (icons::AGENT_SPARK, "Defaults"),
                SettingsSection::Permissions => (icons::RULE_SHIELD, "Permissions & Tiers"),
                SettingsSection::TokenLimits => (icons::HOOK_BOLT, "Context Limits"),
                _ => continue,
            };
            left_col = left_col.push(nav_btn(ic, label, sec));
        }
    }

    if matched.git_cache {
        any_match = true;
        left_col = left_col.push(text("SYSTEM").size(10).color(theme::FG_SUBTLE));
        left_col = left_col.push(nav_btn(
            icons::REFRESH_SHA,
            "Git & Cache",
            SettingsSection::GitCache,
        ));
    }

    if !matched.projects.is_empty() {
        any_match = true;
        left_col = left_col.push(text("PROJECTS").size(10).color(theme::FG_SUBTLE));
        for idx in matched.projects {
            let p = &app.projects[idx];
            left_col = left_col.push(nav_row(
                if p.pinned {
                    icons::FOLDER_PRIMARY
                } else {
                    icons::FOLDER
                },
                &p.name,
                active == SettingsSection::Project(idx),
                Message::OpenSettings(SettingsSection::Project(idx)),
            ));
        }
    }

    if !any_match {
        left_col = left_col.push(
            text("No matching settings")
                .size(11)
                .color(theme::FG_SUBTLE),
        );
    }

    left_col = left_col.push(Space::new().height(Length::Fill));
    left_col = left_col.push(
        text("pa-cockpit · MIT / Apache-2.0")
            .size(10)
            .color(theme::FG_SUBTLE),
    );

    let right_body: Element<'_, Message> = match active {
        SettingsSection::Project(idx) => {
            if let Some(p) = app.projects.get(idx) {
                let primary_dir = expand_tilde(p.primary_folder.trim());
                let mut member_list = column![].spacing(6);
                if p.member_folders.is_empty() {
                    member_list = member_list.push(
                        text("No member folders added yet.")
                            .size(11)
                            .color(theme::FG_SUBTLE),
                    );
                } else {
                    for (m_idx, m_path) in p.member_folders.iter().enumerate() {
                        member_list = member_list.push(
                            row![
                                icons::icon(icons::FOLDER, 13.0, theme::FG_MUTED),
                                text(m_path)
                                    .size(11)
                                    .color(theme::FG_SOFT)
                                    .width(Length::Fill),
                                button(text("Remove").size(10))
                                    .padding([3, 8])
                                    .style(theme::ghost_danger_button)
                                    .on_press(Message::RemoveMemberFolder(m_idx)),
                            ]
                            .spacing(8)
                            .align_y(Alignment::Center),
                        );
                    }
                }
                member_list = member_list.push(
                    row![
                        text_input("/path/to/member", &app.member_input)
                            .on_input(Message::MemberInputChanged)
                            .on_submit(Message::AddMemberFolder)
                            .padding([6, 10])
                            .size(12)
                            .width(Length::Fill)
                            .style(theme::plain_input),
                        button(text("Browse...").size(11))
                            .padding([6, 10])
                            .style(theme::secondary_button)
                            .on_press(Message::PickAddMemberFolderNative),
                        button(text("Add").size(11))
                            .padding([6, 12])
                            .style(theme::secondary_button)
                            .on_press(Message::AddMemberFolder),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                );

                column![
                    text(format!("Project: {}", p.name)).size(20).color(theme::FG),
                    text("Configure pinning, per-project token budget, folders, scope globs, and platform target.")
                        .size(12)
                        .color(theme::FG_MUTED),
                    container(
                        column![
                            row![
                                text("Project name").size(12).color(theme::FG),
                                Space::new().width(Length::Fill),
                                text_input("project-name", &p.name)
                                    .on_input(Message::ProjectNameChanged)
                                    .padding([6, 10])
                                    .size(12)
                                    .width(Length::Fixed(200.0))
                                    .style(theme::plain_input),
                            ]
                            .align_y(Alignment::Center),
                            thin_divider(),
                            row![
                                column![
                                    text("Pin project").size(12).color(theme::FG),
                                    text("Keep this project in the Pinned section of the left sidebar.")
                                        .size(11)
                                        .color(theme::FG_MUTED),
                                ]
                                .spacing(2)
                                .width(Length::Fill),
                                toggle_switch(p.pinned, Message::TogglePinProject(idx)),
                            ]
                            .align_y(Alignment::Center),
                            thin_divider(),
                            row![
                                column![
                                    text("Token budget limit").size(12).color(theme::FG),
                                    text("Per-project Estimated Context Cost limit (does not alter global default).")
                                        .size(11)
                                        .color(theme::FG_MUTED),
                                ]
                                .spacing(2)
                                .width(Length::Fill),
                                text_input("20000", &app.project_budget_input)
                                    .on_input(move |v| Message::ProjectBudgetLimitChanged(idx, v))
                                    .padding([6, 10])
                                    .size(12)
                                    .width(Length::Fixed(100.0))
                                    .style(theme::plain_input),
                            ]
                            .align_y(Alignment::Center),
                            thin_divider(),
                            row![
                                column![
                                    text("Primary folder").size(12).color(theme::FG),
                                    text(&p.primary_folder).size(11).color(theme::FG_MUTED),
                                ]
                                .spacing(2)
                                .width(Length::Fill),
                                button(text("Open Folder").size(11))
                                    .padding([5, 10])
                                    .style(theme::secondary_button)
                                    .on_press(Message::OpenContainingFolder(primary_dir)),
                            ]
                            .align_y(Alignment::Center),
                            thin_divider(),
                            row![
                                text("Injection mode").size(12).color(theme::FG),
                                Space::new().width(Length::Fill),
                                segmented_switcher(vec![
                                    (
                                        "Team".into(),
                                        p.injection_mode == InjectionMode::TeamCommitted,
                                        Message::SelectMode(InjectionMode::TeamCommitted),
                                    ),
                                    (
                                        "Local Overlay".into(),
                                        p.injection_mode == InjectionMode::LocalOverlay,
                                        Message::SelectMode(InjectionMode::LocalOverlay),
                                    ),
                                ]),
                            ]
                            .align_y(Alignment::Center),
                            thin_divider(),
                            row![
                                column![
                                    text("Zero-file MCP Gateway (pa mcp-gateway)").size(12).color(theme::FG),
                                    text("Emit a single MCP config entry instead of copying SKILL.md files.")
                                        .size(11)
                                        .color(theme::FG_MUTED),
                                ]
                                .spacing(2)
                                .width(Length::Fill),
                                toggle_switch(
                                    p.injection_strategy == InjectionStrategy::McpGateway,
                                    Message::ToggleProjectMcpGateway(idx),
                                ),
                            ]
                            .align_y(Alignment::Center),
                            thin_divider(),
                            row![
                                text("Scope globs").size(12).color(theme::FG),
                                Space::new().width(Length::Fill),
                                text_input("crates/**/*.rs", &p.scope_glob)
                                    .on_input(Message::ScopeGlobChanged)
                                    .padding([6, 10])
                                    .size(12)
                                    .width(Length::Fixed(200.0))
                                    .style(theme::plain_input),
                            ]
                            .align_y(Alignment::Center),
                            thin_divider(),
                            column![
                                text("Member folders").size(12).color(theme::FG),
                                member_list,
                            ]
                            .spacing(6),
                            thin_divider(),
                            column![
                                text("Target platform").size(12).color(theme::FG),
                                compact_segmented_switcher(
                                    PlatformTarget::ALL
                                        .iter()
                                        .map(|&t| (
                                            t.label().to_string(),
                                            p.target_platform == t,
                                            Message::SelectPlatform(t),
                                        ))
                                        .collect(),
                                ),
                            ]
                            .spacing(6),
                            thin_divider(),
                            row![
                                text("Remove from Cockpit (keeps disk files)").size(12).color(theme::DANGER_FG),
                                Space::new().width(Length::Fill),
                                button(text("Delete Project").size(11))
                                    .padding([6, 12])
                                    .style(theme::danger_button)
                                    .on_press(Message::PromptDeleteProject(idx)),
                            ]
                            .align_y(Alignment::Center),
                        ]
                        .spacing(10),
                    )
                    .padding(16)
                    .width(Length::Fill)
                    .style(theme::grouped_card_style),
                ]
                .spacing(16)
                .into()
            } else {
                text("Project not found.").size(13).color(theme::FG_MUTED).into()
            }
        }
        SettingsSection::GitCache => {
            let mut src_rows = column![].spacing(0);
            if app.sources.is_empty() {
                src_rows = src_rows.push(
                    container(
                        text("No sources registered yet. Add a local folder or Git repository below.")
                            .size(12)
                            .color(theme::FG_MUTED),
                    )
                    .padding([12, 16]),
                );
            } else {
                for (i, src) in app.sources.iter().enumerate() {
                    if i > 0 {
                        src_rows = src_rows.push(thin_divider());
                    }
                    let (prov_lbl, (p_bg, p_fg)) = match src.provider {
                        ProviderKind::Git => ("Git", theme::PILL_GLOBAL),
                        ProviderKind::Local => ("Local", theme::PILL_LOCAL),
                        _ => ("Other", theme::PILL_LOCAL),
                    };
                    let sha_badge = if !src.enabled {
                        String::from("disabled")
                    } else if let Some(sha) = app
                        .source_indices
                        .get(&src.id)
                        .and_then(|idx| idx.commit_sha.as_deref())
                        .or(src.pinned_sha.as_deref())
                    {
                        format!("@ {}", pa_core::truncate_prefix(sha, 7))
                    } else if app.source_indices.contains_key(&src.id) {
                        String::from("indexed")
                    } else if src.provider == ProviderKind::Git {
                        String::from("not fetched")
                    } else {
                        String::from("offline")
                    };
                    let (action_lbl, action_msg) = if src.provider == ProviderKind::Git {
                        (
                            if app.source_indices.contains_key(&src.id) {
                                "Update"
                            } else {
                                "Fetch"
                            },
                            Message::FetchGitSource(src.id.clone()),
                        )
                    } else {
                        ("Reload", Message::ReloadSource)
                    };
                    src_rows = src_rows.push(
                        container(
                            row![
                                toggle_switch(
                                    src.enabled,
                                    Message::ToggleSourceEnabled(src.id.clone())
                                ),
                                column![
                                    row![
                                        text(&src.id).size(13).color(theme::FG),
                                        pill(prov_lbl, p_bg, p_fg, None),
                                        pill(
                                            sha_badge,
                                            theme::TRACK_BG,
                                            theme::FG_MUTED,
                                            None
                                        ),
                                    ]
                                    .spacing(6)
                                    .align_y(Alignment::Center),
                                    text(truncate(&src.location, 48))
                                        .size(11)
                                        .color(theme::FG_MUTED),
                                ]
                                .spacing(2)
                                .width(Length::Fill),
                                button(text(action_lbl).size(11))
                                    .padding([6, 12])
                                    .style(theme::secondary_button)
                                    .on_press(action_msg),
                                icon_btn(
                                    icons::TRASH,
                                    13.0,
                                    theme::DANGER_FG,
                                    Message::RemoveSource(src.id.clone()),
                                    "Remove source",
                                ),
                            ]
                            .spacing(10)
                            .align_y(Alignment::Center),
                        )
                        .padding([12, 16]),
                    );
                }
            }

            let mut add_fields = column![
                row![
                    text("Add Source").size(13).color(theme::FG),
                    Space::new().width(Length::Fill),
                    segmented_switcher(vec![
                        (
                            "Git Repo".into(),
                            app.new_source_is_git,
                            if app.new_source_is_git {
                                Message::Noop
                            } else {
                                Message::ToggleNewSourceIsGit
                            },
                        ),
                        (
                            "Local Dir".into(),
                            !app.new_source_is_git,
                            if app.new_source_is_git {
                                Message::ToggleNewSourceIsGit
                            } else {
                                Message::Noop
                            },
                        ),
                    ]),
                ]
                .align_y(Alignment::Center),
                row![
                    text_input("Source ID (e.g. team-skills)", &app.new_source_id)
                        .on_input(Message::NewSourceIdChanged)
                        .padding([7, 10])
                        .size(12)
                        .width(Length::Fixed(180.0))
                        .style(theme::plain_input),
                    text_input(
                        if app.new_source_is_git {
                            "https://github.com/org/repo.git"
                        } else {
                            "~/my-plugins"
                        },
                        &app.new_source_location,
                    )
                    .on_input(Message::NewSourceLocationChanged)
                    .padding([7, 10])
                    .size(12)
                    .width(Length::Fill)
                    .style(theme::plain_input),
                ]
                .spacing(8),
            ]
            .spacing(10);

            if app.new_source_is_git {
                add_fields = add_fields.push(
                    row![
                        text_input("Branch / ref (default: main)", &app.new_source_git_ref)
                            .on_input(Message::NewSourceGitRefChanged)
                            .padding([7, 10])
                            .size(12)
                            .width(Length::Fill)
                            .style(theme::plain_input),
                        button(text("Add Source").size(12))
                            .padding([7, 14])
                            .style(theme::primary_button)
                            .on_press(Message::AddSource),
                    ]
                    .spacing(8),
                );
            } else {
                add_fields = add_fields.push(
                    row![
                        Space::new().width(Length::Fill),
                        button(text("Add Source").size(12))
                            .padding([7, 14])
                            .style(theme::primary_button)
                            .on_press(Message::AddSource),
                    ]
                    .spacing(8),
                );
            }

            let cache_dir_lbl = app
                .effective_cache_root()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| String::from("Unavailable"));
            let standalone_dir_lbl = app
                .standalone_skills_dir()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| String::from("In-memory (no config dir)"));

            column![
                text("Git & Local Sources").size(20).color(theme::FG),
                text("Manage local plugin directories, read-only upstream Git caches, and detached standalone skills.")
                    .size(12)
                    .color(theme::FG_MUTED),
                container(
                    column![
                        setting_row(
                            "Source cache directory",
                            "Upstream Git checkouts remain strictly read-only in Cockpit.",
                            row![
                                container(text(truncate(&cache_dir_lbl, 34)).size(10).color(theme::FG_SOFT))
                                    .padding([5, 8])
                                    .style(theme::code_box_style),
                                button(text("Open Cache Folder").size(11))
                                    .padding([5, 10])
                                    .style(theme::secondary_button)
                                    .on_press(Message::OpenCacheFolder),
                                button(text("Reload All").size(11))
                                    .padding([5, 10])
                                    .style(theme::secondary_button)
                                    .on_press(Message::ReloadSource),
                            ]
                            .spacing(6)
                            .align_y(Alignment::Center)
                            .into(),
                        ),
                        thin_divider(),
                        setting_row(
                            "Standalone skills",
                            "Pinned upstream and detached local skills saved outside projects.",
                            row![
                                pill(
                                    format!("{} saved", app.standalone_skills.len()),
                                    theme::TRACK_BG,
                                    theme::FG_MUTED,
                                    None,
                                ),
                                container(text(truncate(&standalone_dir_lbl, 26)).size(10).color(theme::FG_SOFT))
                                    .padding([5, 8])
                                    .style(theme::code_box_style),
                                button(text("Open Folder").size(11))
                                    .padding([5, 10])
                                    .style(theme::secondary_button)
                                    .on_press(Message::OpenStandaloneSkillsFolder),
                            ]
                            .spacing(6)
                            .align_y(Alignment::Center)
                            .into(),
                        ),
                    ]
                    .spacing(0),
                )
                .width(Length::Fill)
                .style(theme::grouped_card_style),
                container(src_rows)
                    .width(Length::Fill)
                    .style(theme::grouped_card_style),
                container(add_fields)
                    .padding(16)
                    .width(Length::Fill)
                    .style(theme::grouped_card_style),
                column![
                    text("Local Source Quick Edit").size(12).color(theme::FG_MUTED),
                    container(
                        row![
                            text_input("plugins", &app.source_path)
                                .on_input(Message::SourcePathChanged)
                                .padding([8, 12])
                                .size(12)
                                .width(Length::Fill)
                                .style(theme::plain_input),
                            button(text("Reload All").size(12))
                                .padding([8, 14])
                                .style(theme::secondary_button)
                                .on_press(Message::ReloadSource),
                        ]
                        .spacing(10),
                    )
                    .padding(12)
                    .width(Length::Fill)
                    .style(theme::grouped_card_style),
                ]
                .spacing(6),
            ]
            .spacing(14)
            .into()
        }
        SettingsSection::General => {
            let config_path_lbl = app
                .config_path
                .as_deref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| String::from("In-memory (no XDG path)"));
            let enabled_sources = app.sources.iter().filter(|s| s.enabled).count();
            let shortcut_row = |keys: &'static str, desc: &'static str| -> Element<'_, Message> {
                row![
                    container(text(keys).size(10).color(theme::FG_SOFT))
                        .padding([3, 7])
                        .style(theme::code_box_style),
                    text(desc).size(11).color(theme::FG_MUTED),
                ]
                .spacing(10)
                .align_y(Alignment::Center)
                .into()
            };
            column![
                text("General").size(20).color(theme::FG),
                text("Application metadata, persisted desktop configuration, and 3-pane workspace UI defaults.")
                    .size(12)
                    .color(theme::FG_MUTED),
                container(
                    column![
                        setting_row(
                            "App version",
                            "Compiled pa-cockpit desktop release.",
                            text(env!("CARGO_PKG_VERSION"))
                                .size(12)
                                .color(theme::FG_MUTED)
                                .into(),
                        ),
                        thin_divider(),
                        setting_row(
                            "Persisted config",
                            "XDG configuration file saved atomically on changes.",
                            row![
                                container(text(truncate(&config_path_lbl, 34)).size(11).color(theme::FG_SOFT))
                                    .padding([5, 10])
                                    .style(theme::code_box_style),
                                button(text("Open Config Folder").size(11))
                                    .padding([5, 10])
                                    .style(theme::secondary_button)
                                    .on_press(Message::OpenConfigFolder),
                            ]
                            .spacing(8)
                            .align_y(Alignment::Center)
                            .into(),
                        ),
                        thin_divider(),
                        setting_row(
                            "Workspace summary",
                            "Registered projects and enabled component sources.",
                            text(format!(
                                "{} project(s) · {} source(s)",
                                app.projects.len(),
                                enabled_sources
                            ))
                            .size(12)
                            .color(theme::FG_MUTED)
                            .into(),
                        ),
                    ]
                    .spacing(0),
                )
                .width(Length::Fill)
                .style(theme::grouped_card_style),
                container(
                    column![
                        setting_row(
                            "Collapse left sidebar",
                            "Hide the left navigation rail to maximize canvas width.",
                            toggle_switch(app.sidebar_collapsed, Message::ToggleSidebar),
                        ),
                        thin_divider(),
                        setting_row(
                            "Show right sidebar",
                            "Keep the 3rd-pane Quick Access & Skill/File RU Inspector open.",
                            toggle_switch(app.right_sidebar_open, Message::ToggleRightSidebarDefault),
                        ),
                        thin_divider(),
                        setting_row(
                            "Expanded right sidebar width",
                            "Widen the right sidebar pane for comfortable file & SKILL.md editing.",
                            toggle_switch(
                                app.right_sidebar_expanded,
                                Message::ToggleRightSidebarExpandedDefault,
                            ),
                        ),
                        thin_divider(),
                        setting_row(
                            "Validate SKILL.md frontmatter on save",
                            "Verify YAML frontmatter (name, description, paths) before saving SKILL.md edits.",
                            toggle_switch(
                                app.validate_skill_on_save,
                                Message::ToggleValidateSkillOnSave,
                            ),
                        ),
                    ]
                    .spacing(0),
                )
                .width(Length::Fill)
                .style(theme::grouped_card_style),
                column![
                    text("Keyboard Shortcuts").size(13).color(theme::FG),
                    container(
                        column![
                            shortcut_row("Ctrl+B", "Toggle left sidebar"),
                            shortcut_row("Ctrl+Shift+B / Ctrl+\\", "Toggle right sidebar"),
                            shortcut_row("Ctrl+K / Ctrl+F", "Focus catalog or settings search"),
                            shortcut_row("Ctrl+N", "Create new project"),
                            shortcut_row("Ctrl+,", "Toggle Settings modal"),
                            shortcut_row("Alt+Left / Alt+Right", "Navigate workspace history"),
                            shortcut_row("Esc", "Dismiss modal or close inspector"),
                        ]
                        .spacing(6),
                    )
                    .padding(14)
                    .width(Length::Fill)
                    .style(theme::grouped_card_style),
                ]
                .spacing(8),
            ]
            .spacing(16)
            .into()
        }
        SettingsSection::Defaults => column![
            text("Defaults").size(20).color(theme::FG),
            text("Configure default target platform, injection mode, and sync conflict behavior for projects.")
                .size(12)
                .color(theme::FG_MUTED),
            container(
                column![
                    text("Default target platform").size(13).color(theme::FG),
                    text("Pre-selected target platform when creating new projects.")
                        .size(11)
                        .color(theme::FG_MUTED),
                    compact_segmented_switcher(
                        PlatformTarget::ALL
                            .iter()
                            .map(|&t| (
                                t.label().to_string(),
                                app.default_platform == t,
                                Message::SetDefaultPlatform(t),
                            ))
                            .collect(),
                    ),
                ]
                .spacing(8),
            )
            .padding([12, 16])
            .width(Length::Fill)
            .style(theme::grouped_card_style),
            column![
                text("Default Injection Mode").size(13).color(theme::FG),
                row![
                    selectable_mode_card(
                        icons::FOLDER,
                        "Local Overlay",
                        "Write machine-local skills into .git/info/exclude with zero repo diff.",
                        app.default_mode == InjectionMode::LocalOverlay,
                        Message::SetDefaultMode(InjectionMode::LocalOverlay),
                    ),
                    selectable_mode_card(
                        icons::RULE_SHIELD,
                        "Team-Committed",
                        "Track manifest.toml and SHA-pinned lock.json for shared reproducibility.",
                        app.default_mode == InjectionMode::TeamCommitted,
                        Message::SetDefaultMode(InjectionMode::TeamCommitted),
                    ),
                ]
                .spacing(12),
            ]
            .spacing(8),
            container(
                column![
                    setting_row(
                        "Zero-file MCP Gateway (default)",
                        "Serve selected skills on demand via pa mcp-gateway instead of copying SKILL.md files into new projects.",
                        toggle_switch(
                            app.default_strategy == InjectionStrategy::McpGateway,
                            Message::ToggleDefaultMcpGateway,
                        ),
                    ),
                    thin_divider(),
                    setting_row(
                        "Sync conflict policy",
                        "Ask highlights drifted files in Diff & Sync; Keep Local records skipped local edits quietly.",
                        segmented_switcher(vec![
                            (
                                "Ask".into(),
                                app.conflict_ask,
                                Message::SetConflictPolicyAsk(true),
                            ),
                            (
                                "Keep Local".into(),
                                !app.conflict_ask,
                                Message::SetConflictPolicyAsk(false),
                            ),
                        ]),
                    ),
                    thin_divider(),
                    container(
                        text("Note: locally modified files are never clobbered during sync regardless of policy.")
                            .size(11)
                            .color(theme::FG_SUBTLE),
                    )
                    .padding([10, 16]),
                ]
                .spacing(0),
            )
            .width(Length::Fill)
            .style(theme::grouped_card_style),
        ]
        .spacing(16)
        .into(),
        SettingsSection::Permissions => column![
            text("Permissions & Tiers").size(20).color(theme::FG),
            text("Control file-editing boundaries in the right sidebar and approval guardrails for executable components.")
                .size(12)
                .color(theme::FG_MUTED),
            container(
                column![
                    setting_row(
                        "Allow editing project & detached files in Right Sidebar",
                        "Permits atomic RU updates inside active project folders and detached standalone skills.",
                        toggle_switch(
                            app.allow_sidebar_file_edits,
                            Message::ToggleAllowSidebarFileEdits,
                        ),
                    ),
                    thin_divider(),
                    container(
                        text("Read-only cache guarantee: upstream Git source checkouts and symlinks are always read-only.")
                            .size(11)
                            .color(theme::FG_SUBTLE),
                    )
                    .padding([10, 16]),
                    thin_divider(),
                    setting_row(
                        "Tier 1 Script Approval",
                        "Always prompt before enabling executable scripts or hooks.",
                        toggle_switch(app.prompt_tier1, Message::ToggleTier1Prompt),
                    ),
                ]
                .spacing(0),
            )
            .width(Length::Fill)
            .style(theme::grouped_card_style),
            column![
                text("Risk Tier Overview").size(13).color(theme::FG),
                container(
                    column![
                        setting_row(
                            "Tier 0 · Declarative",
                            "Markdown skills, rules, and instructions with no executable code.",
                            pill("Auto-allowed", theme::PILL_LOCAL.0, theme::PILL_LOCAL.1, None),
                        ),
                        thin_divider(),
                        setting_row(
                            "Tier 1 · Executable",
                            "Local scripts and hooks that can run commands inside your workspace.",
                            pill(
                                if app.prompt_tier1 {
                                    "Prompt Enabled"
                                } else {
                                    "Prompt Disabled"
                                },
                                theme::PILL_WARN.0,
                                theme::PILL_WARN.1,
                                None,
                            ),
                        ),
                        thin_divider(),
                        setting_row(
                            "Tier 2 · External Runtime",
                            "MCP servers and external tools that require explicit per-project opt-in.",
                            pill(
                                "Always Prompt",
                                theme::PILL_DANGER.0,
                                theme::PILL_DANGER.1,
                                None,
                            ),
                        ),
                    ]
                    .spacing(0),
                )
                .width(Length::Fill)
                .style(theme::grouped_card_style),
            ]
            .spacing(8),
        ]
        .spacing(16)
        .into(),
        SettingsSection::TokenLimits => {
            let live_budget = &app.preview_cache.budget;
            let active_summary: Element<'_, Message> = if let Some(proj) = app.active_project() {
                container(
                    column![
                        row![
                            text(format!("Active Project: {}", proj.name))
                                .size(13)
                                .color(theme::FG)
                                .width(Length::Fill),
                            pill(
                                format!(
                                    "{} / {} tok",
                                    live_budget.total_active_tokens, proj.budget_limit
                                ),
                                if live_budget.over_budget {
                                    theme::PILL_DANGER.0
                                } else {
                                    theme::PILL_TEAM.0
                                },
                                if live_budget.over_budget {
                                    theme::PILL_DANGER.1
                                } else {
                                    theme::PILL_TEAM.1
                                },
                                None,
                            ),
                        ]
                        .align_y(Alignment::Center),
                        text(format!(
                            "Tier 1 (always-on): {} tok · Tier 2 (on-trigger): {} tok · Tier 3 (references): {} tok · Warnings: {}",
                            live_budget.tier1_always_on_tokens,
                            live_budget.tier2_on_demand_tokens,
                            live_budget.tier3_references_tokens,
                            live_budget.warnings.len(),
                        ))
                        .size(11)
                        .color(theme::FG_MUTED),
                    ]
                    .spacing(6),
                )
                .padding(14)
                .width(Length::Fill)
                .style(theme::grouped_card_style)
                .into()
            } else {
                container(
                    text("No active project selected — create or select a project to inspect live token usage.")
                        .size(11)
                        .color(theme::FG_SUBTLE),
                )
                .padding(14)
                .width(Length::Fill)
                .style(theme::grouped_card_style)
                .into()
            };

            column![
                text("Context Limits").size(20).color(theme::FG),
                text("Tune pre-flight Estimated Context Cost thresholds and lazy-loaded reference accounting.")
                    .size(12)
                    .color(theme::FG_MUTED),
                container(
                    column![
                        setting_row(
                            "Reference context limit",
                            "Used for pre-flight Estimated Context Cost progress bars and default new-project budget (minimum 500 tokens).",
                            text_input("20000", &app.budget_limit_input)
                                .on_input(Message::BudgetLimitChanged)
                                .padding([6, 10])
                                .size(12)
                                .width(Length::Fixed(100.0))
                                .style(theme::plain_input)
                                .into(),
                        ),
                        thin_divider(),
                        setting_row(
                            "Include Tier 3 references/",
                            "Count lazy-loaded reference files inside secondary context cost warnings.",
                            toggle_switch(app.include_tier3, Message::ToggleIncludeTier3),
                        ),
                    ]
                    .spacing(0),
                )
                .width(Length::Fill)
                .style(theme::grouped_card_style),
                column![
                    text("Built-in Analyzer Thresholds").size(13).color(theme::FG),
                    container(
                        column![
                            setting_row(
                                "SKILL.md body split threshold",
                                "Triggers OversizedSkillBody warning recommending extraction into references/.",
                                pill(
                                    format!("{SKILL_BODY_LINE_WARN_THRESHOLD} lines"),
                                    theme::PILL_WARN.0,
                                    theme::PILL_WARN.1,
                                    None,
                                ),
                            ),
                            thin_divider(),
                            setting_row(
                                "Router skill consolidation threshold",
                                "Triggers RouterSkillCandidate warning when many skills are active simultaneously.",
                                pill(
                                    "8+ skills",
                                    theme::PILL_GLOBAL.0,
                                    theme::PILL_GLOBAL.1,
                                    None,
                                ),
                            ),
                        ]
                        .spacing(0),
                    )
                    .width(Length::Fill)
                    .style(theme::grouped_card_style),
                ]
                .spacing(8),
                column![
                    text("Live Active Project Summary").size(13).color(theme::FG),
                    active_summary,
                ]
                .spacing(8),
            ]
            .spacing(16)
            .into()
        }
    };

    let right_panel = column![
        row![
            Space::new().width(Length::Fill),
            icon_btn(
                icons::CLOSE,
                16.0,
                theme::FG_MUTED,
                Message::CloseOverlay,
                "Close settings (Esc)",
            ),
        ],
        scrollable(right_body).height(Length::Fill),
    ]
    .spacing(6)
    .padding([20, 28]);

    let modal_w = (app.viewport_size.0 - 32.0).clamp(480.0, 920.0);
    let modal_h = (app.viewport_size.1 - 32.0).clamp(360.0, 640.0);
    let nav_w = (modal_w * 0.25).clamp(160.0, 228.0);
    container(
        row![
            container(scrollable(left_col).height(Length::Fill))
                .padding([16, 14])
                .width(Length::Fixed(nav_w))
                .height(Length::Fill)
                .style(theme::settings_left_nav_style),
            container(right_panel)
                .width(Length::Fill)
                .height(Length::Fill),
        ]
        .spacing(0),
    )
    .width(Length::Fixed(modal_w))
    .height(Length::Fixed(modal_h))
    .style(theme::settings_shell_style)
    .into()
}

fn setting_row<'a>(
    title: &'a str,
    desc: &'a str,
    control: Element<'a, Message>,
) -> Element<'a, Message> {
    container(
        row![
            column![
                text(title).size(13).color(theme::FG),
                text(desc).size(11).color(theme::FG_MUTED),
            ]
            .spacing(2)
            .width(Length::Fill),
            control,
        ]
        .spacing(14)
        .align_y(Alignment::Center),
    )
    .padding([12, 16])
    .into()
}

fn delete_confirm_modal<'a>(app: &'a Cockpit, idx: usize) -> Element<'a, Message> {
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
fn risk_modal<'a>(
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

fn thin_divider<'a>() -> Element<'a, Message> {
    rule::horizontal(1)
        .style(|_| rule::Style {
            color: theme::BORDER_SUBTLE,
            radius: 0.0.into(),
            fill_mode: rule::FillMode::Full,
            snap: true,
        })
        .into()
}

fn component_tile_spec(kind: ComponentKind) -> (&'static str, Color, Color) {
    match kind {
        ComponentKind::Skill => ("SKL", theme::PILL_TEAM.0, theme::PILL_TEAM.1),
        ComponentKind::Rule => ("RUL", theme::PILL_GLOBAL.0, theme::PILL_GLOBAL.1),
        ComponentKind::Agent => ("AGT", theme::PILL_GLOBAL.0, theme::PILL_GLOBAL.1),
        ComponentKind::McpServer => ("MCP", theme::PILL_PLUGIN.0, theme::PILL_PLUGIN.1),
        ComponentKind::Hook | ComponentKind::Command => {
            ("HK", theme::PILL_WARN.0, theme::PILL_WARN.1)
        }
    }
}

fn truncate(s: &str, max_chars: usize) -> String {
    let char_count = s.chars().count();
    if char_count <= max_chars {
        return s.to_string();
    }
    let slice: String = s.chars().take(max_chars).collect();
    let trimmed = slice
        .rfind(' ')
        .filter(|&idx| idx > max_chars / 2)
        .map(|idx| &slice[..idx])
        .unwrap_or(slice.as_str())
        .trim_end_matches([',', '.', ';', ':', '-', ' ']);
    format!("{trimmed}...")
}

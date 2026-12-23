//! Antigravity-aligned v2.1 views, right inspector drawer, popovers, and modals.

use iced::widget::{
    Space, button, column, container, mouse_area, row, rule, scrollable, text, text_input,
};
use iced::{Alignment, Color, Element, Length};
use pa_adapters::{DEFAULT_ECC_REPO_URL, DiscoveredComponent};
use pa_core::{
    BudgetWarning, ComponentKind, InjectionMode, PlatformTarget, RiskTier, SyncActionKind,
};

use crate::controls::{
    dot_label, pill, progress_bar, segmented_switcher, selectable_mode_card, source_tile,
    stacked_progress_bar, toggle_switch,
};
use crate::icons;
use crate::state::{
    BreakdownCategory, CATALOG_SEARCH_ID, CategoryBreakdown, Cockpit, CreateProjectTab, MainView,
    Message, OverlayModal, SETTINGS_SEARCH_ID, SettingsSection,
};
use crate::theme;

const CONTENT_MAX_W: f32 = 820.0;

pub fn root_view(app: &Cockpit) -> Element<'_, Message> {
    let (preview, budget, breakdown) = app.compute_preview();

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
        .padding([28, 32]),
    )
    .height(Length::Fill);

    let main_body: Element<'_, Message> = if app.sidebar_collapsed {
        let reopen_bar = container(
            row![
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
                Space::new().width(Length::Fill),
                icon_btn(
                    icons::PLUS,
                    14.0,
                    theme::FG_MUTED,
                    Message::OpenCreateProject,
                ),
                icon_btn(
                    icons::SETTINGS,
                    14.0,
                    theme::FG_MUTED,
                    Message::OpenSettings(SettingsSection::General),
                ),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .padding(iced::Padding {
            top: 10.0,
            right: 16.0,
            bottom: 0.0,
            left: 16.0,
        });
        column![reopen_bar, main_scroll].spacing(0).into()
    } else {
        main_scroll.into()
    };

    let main_canvas = container(main_body)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(theme::inset_canvas_style);

    shell = shell.push(main_canvas);

    // Optional Right Contextual Inspector Drawer (360px)
    if let Some(id) = &app.inspected_id
        && let Some(comp) = app
            .index
            .as_ref()
            .and_then(|idx| idx.components.iter().find(|c| &c.id == id))
    {
        shell = shell.push(inspector_drawer(app, comp, preview));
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
        Space::new().width(Length::Fill),
        icon_btn(
            icons::SIDEBAR_TOGGLE,
            14.0,
            theme::FG_MUTED,
            Message::ToggleSidebar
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
        ),
        icon_btn(icons::SEARCH, 14.0, theme::FG_MUTED, Message::FocusSearch),
    ]
    .spacing(4)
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
                icons::PLUGINS_GRID,
                "Plugins",
                in_plugins,
                Message::OpenPluginsCatalog
            ),
            nav_row(
                icons::DIFF_SPLIT,
                "Sync & Diff",
                in_diff,
                Message::OpenDiffView
            ),
        ]
        .spacing(2),
    ]
    .spacing(10);

    // Pinned section
    col = col.push(section_header(
        if app.pinned_expanded {
            "Pinned  ⌄"
        } else {
            "Pinned  ›"
        },
        Message::TogglePinnedSection,
        None,
    ));
    if app.pinned_expanded {
        let mut pinned_list = column![].spacing(2);
        for (idx, p) in app.projects.iter().enumerate().filter(|(_, p)| p.pinned) {
            pinned_list = pinned_list.push(project_sidebar_item(app, idx, p));
        }
        col = col.push(pinned_list);
    }

    // Projects section (unpinned)
    col = col.push(section_header(
        if app.projects_expanded {
            "Projects  ⌄"
        } else {
            "Projects  ›"
        },
        Message::ToggleProjectsSection,
        Some((icons::PLUS, Message::OpenCreateProject)),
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
            for (idx, p) in unpinned {
                proj_list = proj_list.push(project_sidebar_item(app, idx, p));
            }
        }
        col = col.push(proj_list);
    }

    // Sources section
    col = col.push(section_header(
        if app.sources_expanded {
            "Sources  ⌄"
        } else {
            "Sources  ›"
        },
        Message::ToggleSourcesSection,
        Some((icons::REFRESH_SHA, Message::ReloadSource)),
    ));
    if app.sources_expanded {
        let short_sha = app
            .index
            .as_ref()
            .and_then(|i| i.commit_sha.as_deref())
            .map(|s| &s[..s.len().min(7)])
            .unwrap_or("offline");
        let dot_color = if app.index.is_some() {
            theme::CAT_SKILLS
        } else {
            theme::FG_SUBTLE
        };
        col = col.push(
            column![
                container(dot_label(
                    dot_color,
                    format!("{} @ {short_sha}", app.source_path)
                ))
                .padding([3, 10]),
                container(dot_label(theme::FG_SUBTLE, "ecc upstream (pin ready)")).padding([3, 10]),
            ]
            .spacing(2),
        );
    }

    col = col.push(Space::new().height(Length::Fill));

    // Compact status + pinned Settings footer
    col = col.push(
        container(
            text(truncate(&app.status_message, 32))
                .size(10)
                .color(theme::FG_SUBTLE),
        )
        .padding([0, 10]),
    );
    col = col.push(nav_row(
        icons::SETTINGS,
        "Settings",
        matches!(app.overlay, OverlayModal::Settings(_)),
        Message::OpenSettings(SettingsSection::General),
    ));

    container(col)
        .padding([12, 12])
        .width(Length::Fixed(252.0))
        .height(Length::Fill)
        .style(theme::chrome_bg)
        .into()
}

fn project_sidebar_item<'a>(
    app: &'a Cockpit,
    idx: usize,
    p: &'a crate::state::ProjectEntry,
) -> Element<'a, Message> {
    let is_active = matches!(
        app.view,
        MainView::ProjectOverview | MainView::ProjectInjected | MainView::DiffAndSync
    ) && app.active_project_idx == idx;
    let is_hovered = app.hovered_project == Some(idx);

    let folder_icon = if is_active {
        icons::FOLDER_PRIMARY
    } else {
        icons::FOLDER
    };
    let mut item_row = row![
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
    .spacing(8)
    .align_y(Alignment::Center);

    if is_hovered || is_active {
        item_row = item_row.push(icon_btn(
            icons::MORE_VERTICAL,
            13.0,
            theme::FG_MUTED,
            Message::OpenProjectContextMenu(idx),
        ));
        item_row = item_row.push(icon_btn(
            icons::PLUS,
            13.0,
            theme::FG_MUTED,
            Message::QuickAddToProject(idx),
        ));
    }

    let main_btn = mouse_area(
        button(item_row)
            .padding([6, 8])
            .width(Length::Fill)
            .style(theme::nav_item_button(is_active))
            .on_press(Message::SelectProject(idx)),
    )
    .on_enter(Message::HoverProject(Some(idx)))
    .on_exit(Message::HoverProject(None));

    if !is_active {
        return main_btn.into();
    }

    let pending_writes = p
        .last_report
        .as_ref()
        .map(|r| r.written_files.len())
        .unwrap_or(0);
    let sub = column![
        sub_link(
            "Overview & Folders",
            theme::FG_MUTED,
            Message::OpenProjectSub(idx, MainView::ProjectOverview)
        ),
        sub_link(
            format!("Injected Skills ({})", p.selected_ids.len()),
            theme::FG_SUBTLE,
            Message::OpenProjectSub(idx, MainView::ProjectInjected),
        ),
        sub_link(
            format!("Pending Diff ({pending_writes})"),
            theme::LINK_BLUE,
            Message::OpenProjectSub(idx, MainView::DiffAndSync),
        ),
    ]
    .spacing(2)
    .padding(iced::Padding {
        top: 2.0,
        right: 0.0,
        bottom: 2.0,
        left: 26.0,
    });

    column![main_btn, sub].spacing(2).into()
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
    action: Option<(&'static [u8], Message)>,
) -> Element<'a, Message> {
    let mut r = row![
        button(text(label).size(11).color(theme::FG_SUBTLE))
            .padding([3, 4])
            .style(theme::ghost_button)
            .on_press(on_toggle),
        Space::new().width(Length::Fill),
    ]
    .align_y(Alignment::Center);
    if let Some((action_icon, on_action)) = action {
        r = r.push(icon_btn(action_icon, 13.0, theme::FG_SUBTLE, on_action));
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
) -> Element<'a, Message> {
    button(icons::icon(bytes, size, color))
        .padding(4)
        .style(theme::ghost_button)
        .on_press(msg)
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
        button(icons::icon(icons::FILTER, 15.0, icon_color))
            .padding(10)
            .style(theme::mode_card_button(filter_active))
            .on_press(Message::ToggleCatalogFilter),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .into()
}

fn catalog_search_block<'a>(app: &'a Cockpit, placeholder: &'a str) -> Element<'a, Message> {
    let filter_active = app.catalog_filter_open || app.kind_filter.is_some();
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
        block = block.push(
            container(chip_row)
                .padding(3)
                .style(theme::segmented_track_style),
        );
    }

    block.into()
}

fn plugins_catalog_view(app: &Cockpit) -> Element<'_, Message> {
    let items = app.filtered_components();
    let short_sha = app
        .index
        .as_ref()
        .and_then(|i| i.commit_sha.as_deref())
        .map(|s| &s[..s.len().min(7)])
        .unwrap_or("unversioned");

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
        catalog_search_block(
            app,
            "Search skills, rules, agents, hooks, or MCP sources..."
        ),
        column![
            text("Workspace & Upstream Catalog")
                .size(15)
                .color(theme::FG),
            text(format!(
                "Indexed from '{}' @ {short_sha} · ECC upstream ready: {DEFAULT_ECC_REPO_URL}",
                app.source_path
            ))
            .size(12)
            .color(theme::FG_MUTED),
        ]
        .spacing(2),
    ]
    .spacing(20);

    if app.projects.is_empty() {
        content = content.push(
            container(
                row![
                    icons::icon(icons::FOLDER, 16.0, theme::FG_MUTED),
                    text("No projects registered yet — create one to inject components from this catalog.")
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
            .style(theme::grouped_card_style),
        );
    }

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

    content.into()
}

fn catalog_item_cell<'a>(app: &'a Cockpit, comp: &'a DiscoveredComponent) -> Element<'a, Message> {
    let selected = app
        .active_project()
        .is_some_and(|p| p.selected_ids.contains(&comp.id));
    let inspected = app.inspected_id.as_deref() == Some(comp.id.as_str());
    let (code, t_bg, t_fg) = component_tile_spec(comp.kind);

    let mut title_row = row![text(&comp.id).size(13).color(theme::FG)]
        .spacing(6)
        .align_y(Alignment::Center);
    if selected {
        title_row = title_row.push(pill(
            "Injected",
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

    let action_icon = if selected {
        icons::MORE_VERTICAL
    } else {
        icons::PLUS
    };

    let body = button(
        row![
            source_tile(code, t_bg, t_fg, 36.0),
            column![
                title_row,
                text(truncate(&comp.description, 44))
                    .size(12)
                    .color(theme::FG_MUTED),
            ]
            .spacing(2)
            .width(Length::Fill),
            icon_btn(
                action_icon,
                16.0,
                theme::FG_MUTED,
                Message::RequestToggleComponent(comp.id.clone()),
            ),
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    )
    .padding([8, 6])
    .width(Length::FillPortion(1))
    .style(theme::borderless_row_button(inspected))
    .on_press(Message::InspectComponent(comp.id.clone()));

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

    let mut content = column![
        plugins_header(false),
        catalog_search_block(
            app,
            "Filter installed bundles, skills, agents, MCP servers..."
        ),
        row![
            bundle_tile(
                "LCL",
                theme::PILL_LOCAL.0,
                theme::PILL_LOCAL.1,
                "Local Workspace Plugins",
                &format!("Indexed from '{}' · {} items", app.source_path, all.len()),
                "Built In",
                Message::OpenSettings(SettingsSection::GitCache),
                icons::REFRESH_SHA,
                Message::ReloadSource,
            ),
            bundle_tile(
                "ECC",
                theme::PILL_GLOBAL.0,
                theme::PILL_GLOBAL.1,
                "ECC Upstream Bundle",
                "affaan-m/everything-claude-code (git pin ready)",
                "Ready",
                Message::OpenSettings(SettingsSection::GitCache),
                icons::SETTINGS,
                Message::OpenSettings(SettingsSection::GitCache),
            ),
        ]
        .spacing(24),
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
            icon_btn(action_icon, 14.0, theme::FG_MUTED, on_action),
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
        let selected = app
            .active_project()
            .is_some_and(|p| p.selected_ids.contains(&comp.id));
        let (b_lbl, (b_bg, b_fg)) = if selected {
            ("Team", theme::PILL_TEAM)
        } else {
            ("Global", theme::PILL_GLOBAL)
        };
        list = list.push(
            button(
                row![
                    text(format!("/{}", comp.id))
                        .size(12)
                        .color(theme::FG)
                        .width(Length::Fixed(200.0)),
                    pill(b_lbl, b_bg, b_fg, None),
                    text(truncate(&comp.description, 58))
                        .size(12)
                        .color(theme::FG_MUTED)
                        .width(Length::Fill),
                    icon_btn(
                        if selected { icons::CLOSE } else { icons::PLUS },
                        14.0,
                        theme::FG_MUTED,
                        Message::RequestToggleComponent(comp.id.clone()),
                    ),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            )
            .padding([6, 4])
            .width(Length::Fill)
            .style(theme::borderless_row_button(false))
            .on_press(Message::InspectComponent(comp.id.clone())),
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

fn project_header<'a>(
    app: &'a Cockpit,
    project: &'a crate::state::ProjectEntry,
    subtitle: &'a str,
) -> Element<'a, Message> {
    let pending_writes = project
        .last_report
        .as_ref()
        .map(|r| r.written_files.len())
        .unwrap_or(0);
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
                "Injected".into(),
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
    for (i, m) in project.member_folders.iter().enumerate() {
        folder_rows = folder_rows.push(thin_divider());
        folder_rows = folder_rows.push(
            container(
                row![
                    icons::icon(icons::FOLDER, 15.0, theme::FG_MUTED),
                    text(format!("{}/", m.trim_end_matches('/')))
                        .size(13)
                        .color(theme::FG)
                        .width(Length::Fill),
                    pill("Member", theme::PILL_LOCAL.0, theme::PILL_LOCAL.1, None),
                    icon_btn(
                        icons::CLOSE,
                        13.0,
                        theme::FG_SUBTLE,
                        Message::RemoveMemberFolder(i)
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
            let comp = app
                .index
                .as_ref()
                .and_then(|i| i.components.iter().find(|c| &c.id == id));
            let desc = comp
                .map(|c| c.description.as_str())
                .unwrap_or("Selected workspace component");
            let source_lbl = format!(
                "Source: {}",
                comp.map(|c| c.source_id.as_str()).unwrap_or("unknown")
            );
            let (s_lbl, (s_bg, s_fg)) = match project.injection_mode {
                InjectionMode::TeamCommitted => ("Team", theme::PILL_TEAM),
                InjectionMode::LocalOverlay => ("Local", theme::PILL_LOCAL),
            };
            skills_card = skills_card.push(
                button(
                    column![
                        row![
                            text(id).size(13).color(theme::FG),
                            pill(s_lbl, s_bg, s_fg, None),
                            pill(source_lbl, theme::PILL_PLUGIN.0, theme::PILL_PLUGIN.1, None),
                            Space::new().width(Length::Fill),
                            icon_btn(
                                icons::COPY,
                                13.0,
                                theme::FG_SUBTLE,
                                Message::CopyComponentId(id.clone()),
                            ),
                        ]
                        .spacing(8)
                        .align_y(Alignment::Center),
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

    column![header, folders_section, cost_section, skills_section]
        .spacing(20)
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
        "Review and manage components selected for injection into this project.",
    );

    let (mode_lbl, (mode_bg, mode_fg)) = match project.injection_mode {
        InjectionMode::TeamCommitted => ("Team-Committed", theme::PILL_TEAM),
        InjectionMode::LocalOverlay => ("Local Overlay", theme::PILL_LOCAL),
    };
    let scope_display = project.scope_glob.trim();
    let short_sha = app
        .index
        .as_ref()
        .and_then(|i| i.commit_sha.as_deref())
        .map(|s| &s[..s.len().min(7)]);

    let mut summary_pills = row![
        pill(
            format!("Platform: {}", project.target_platform.as_str()),
            theme::PILL_GLOBAL.0,
            theme::PILL_GLOBAL.1,
            None,
        ),
        pill(mode_lbl, mode_bg, mode_fg, None),
        pill(
            if scope_display.is_empty() {
                String::from("Scope: all files")
            } else {
                format!("Scope: {scope_display}")
            },
            theme::TRACK_BG,
            theme::FG_MUTED,
            None,
        ),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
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

    let injected_card: Element<'a, Message> = if project.selected_ids.is_empty() {
        container(
            column![
                icons::icon(icons::PLUGINS_GRID, 22.0, theme::FG_SUBTLE),
                text("No components selected yet")
                    .size(14)
                    .color(theme::FG),
                text("Browse the Plugins catalog to select skills, rules, agents, hooks, or MCP servers for this project.")
                    .size(12)
                    .color(theme::FG_MUTED),
                button(text("Browse Catalog").size(12))
                    .padding([7, 14])
                    .style(theme::primary_button)
                    .on_press(Message::OpenPluginsCatalog),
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
        for (idx, id) in project.selected_ids.iter().enumerate() {
            if idx > 0 {
                rows = rows.push(thin_divider());
            }
            let comp = app
                .index
                .as_ref()
                .and_then(|i| i.components.iter().find(|c| &c.id == id));
            let (code, t_bg, t_fg) = comp.map(|c| component_tile_spec(c.kind)).unwrap_or((
                "CMP",
                theme::TRACK_BG,
                theme::FG_MUTED,
            ));
            let source_lbl = format!(
                "Source: {}",
                comp.map(|c| c.source_id.as_str()).unwrap_or("unknown")
            );
            let desc = comp
                .map(|c| c.description.as_str())
                .unwrap_or("Not found in the currently indexed source.");

            let mut meta_row = row![
                text(id).size(13).color(theme::FG),
                pill(source_lbl, theme::PILL_PLUGIN.0, theme::PILL_PLUGIN.1, None),
            ]
            .spacing(6)
            .align_y(Alignment::Center);
            if let Some(sha) = short_sha {
                meta_row = meta_row.push(pill(
                    format!("@ {sha}"),
                    theme::TRACK_BG,
                    theme::FG_MUTED,
                    None,
                ));
            }
            if !scope_display.is_empty() {
                meta_row = meta_row.push(pill(
                    scope_display,
                    theme::PILL_LOCAL.0,
                    theme::PILL_LOCAL.1,
                    None,
                ));
            }

            rows = rows.push(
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
                                .on_press(Message::InspectComponent(id.clone())),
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
                .padding([12, 16]),
            );
        }
        container(rows)
            .width(Length::Fill)
            .style(theme::grouped_card_style)
            .into()
    };

    let list_section = column![
        row![
            text("Selected Components").size(14).color(theme::FG),
            pill(
                project.selected_ids.len().to_string(),
                theme::TRACK_BG,
                theme::FG_MUTED,
                None,
            ),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
        injected_card,
    ]
    .spacing(8);

    column![header, summary_bar, list_section]
        .spacing(20)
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
    let report = project.last_report.as_ref();

    let mut changes = column![].spacing(0);
    if let Some(rep) = report {
        if rep.plan.changes.is_empty() {
            changes = changes.push(
                container(
                    text("Everything is in sync — zero pending file writes.")
                        .size(12)
                        .color(theme::FG_MUTED),
                )
                .padding([14, 16]),
            );
        } else {
            for (i, ch) in rep.plan.changes.iter().enumerate() {
                if i > 0 {
                    changes = changes.push(thin_divider());
                }
                let (badge, (bg, fg)) = match ch.action {
                    SyncActionKind::Create | SyncActionKind::Update => {
                        ("WRITE", theme::PILL_GLOBAL)
                    }
                    SyncActionKind::Remove => ("REMOVE", theme::PILL_WARN),
                    SyncActionKind::ConflictLocalModified => ("CONFLICT", theme::PILL_DANGER),
                    SyncActionKind::Unchanged => ("CLEAN", theme::PILL_TEAM),
                };
                changes = changes.push(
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
                    .padding([11, 16]),
                );
            }
        }
    } else {
        changes = changes.push(
            container(
                text("Click Preview Dry-Run to inspect atomic changes before writing to disk.")
                    .size(12)
                    .color(theme::FG_MUTED),
            )
            .padding([14, 16]),
        );
    }

    column![
        row![
            column![
                text("Diff & Sync Preview").size(22).color(theme::FG),
                text(format!("{} · atomic write to manifest.toml & lock.json", project.name))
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
        container(changes)
            .width(Length::Fill)
            .style(theme::grouped_card_style),
        column![
            text("MANAGED .git/info/exclude (LOCAL OVERLAY)").size(10).color(theme::FG_SUBTLE),
            container(
                text("# BEGIN plugin-agent managed\n.agents/skills/<local-overlay-id>/\n# END plugin-agent managed")
                    .size(11)
                    .color(theme::FG_MUTED),
            )
            .padding(12)
            .width(Length::Fill)
            .style(theme::code_box_style),
        ]
        .spacing(6),
    ]
    .spacing(18)
    .into()
}

fn inspector_drawer<'a>(
    app: &'a Cockpit,
    comp: &'a DiscoveredComponent,
    preview: Option<pa_core::GraphPreview>,
) -> Element<'a, Message> {
    let selected = app
        .active_project()
        .is_some_and(|p| p.selected_ids.contains(&comp.id));
    let (code, t_bg, t_fg) = component_tile_spec(comp.kind);
    let (risk_lbl, (r_bg, r_fg)) = match comp.risk_tier {
        RiskTier::Tier0Declarative => ("Tier 0 · Text", theme::PILL_LOCAL),
        RiskTier::Tier1Executable => ("Tier 1 · Script", theme::PILL_WARN),
        RiskTier::Tier2Runtime => ("Tier 2 · Runtime", theme::PILL_DANGER),
    };
    let deps_count = preview.map(|p| p.transitive_additions.len()).unwrap_or(0);
    let sha_short = app
        .index
        .as_ref()
        .and_then(|i| i.commit_sha.as_deref())
        .map(|s| &s[..s.len().min(7)])
        .unwrap_or("unversioned");

    let cta_lbl = if selected {
        "Remove from Project"
    } else {
        "Inject to Project"
    };

    container(
        column![
            row![
                source_tile(code, t_bg, t_fg, 28.0),
                text(&comp.id).size(14).color(theme::FG).width(Length::Fill),
                icon_btn(
                    icons::CLOSE,
                    15.0,
                    theme::FG_SUBTLE,
                    Message::CloseInspector
                ),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
            row![
                pill(risk_lbl, r_bg, r_fg, None),
                pill(
                    format!("@ {sha_short}"),
                    theme::PILL_PLUGIN.0,
                    theme::PILL_PLUGIN.1,
                    None
                ),
            ]
            .spacing(6),
            thin_divider(),
            text(&comp.description).size(12).color(theme::FG_MUTED),
            thin_divider(),
            column![
                text("RELATIVE SOURCE PATH")
                    .size(10)
                    .color(theme::FG_SUBTLE),
                container(
                    text(comp.relative_path.to_string_lossy().to_string())
                        .size(11)
                        .color(theme::FG_SOFT),
                )
                .padding(10)
                .width(Length::Fill)
                .style(theme::code_box_style),
            ]
            .spacing(6),
            column![
                text(format!("TRANSITIVE DEPENDENCIES ({deps_count})"))
                    .size(10)
                    .color(theme::FG_SUBTLE),
                text(if deps_count == 0 {
                    "None detected for current selection."
                } else {
                    "Auto-included in dependency graph preview."
                })
                .size(11)
                .color(theme::FG_MUTED),
            ]
            .spacing(4),
            Space::new().height(Length::Fill),
            button(text(cta_lbl).size(12))
                .padding([10, 14])
                .width(Length::Fill)
                .style(if selected {
                    theme::secondary_button
                } else {
                    theme::primary_button
                })
                .on_press(Message::RequestToggleComponent(comp.id.clone())),
        ]
        .spacing(14),
    )
    .padding([20, 16])
    .width(Length::Fixed(340.0))
    .height(Length::Fill)
    .style(theme::drawer_style)
    .into()
}

fn overlay_view(app: &Cockpit) -> Element<'_, Message> {
    let content: Element<'_, Message> = match &app.overlay {
        OverlayModal::None => Space::new().into(),
        OverlayModal::Settings(sec) => settings_modal(app, *sec),
        OverlayModal::CreateProject => create_project_modal(app),
        OverlayModal::ProjectContextMenu(idx) => project_context_menu(app, *idx),
        OverlayModal::DeleteProjectConfirm(idx) => delete_confirm_modal(app, *idx),
        OverlayModal::Tier1Approval(id) => risk_modal(
            "TIER 1 · EXECUTABLE",
            theme::TIER1_AMBER,
            "Approve executable script or hook?",
            "This item contains executable code. Inspect its source before enabling it in this project.",
            id,
            "Approve & Enable",
            Message::ApproveTier1(id.clone()),
        ),
        OverlayModal::Tier2Bootstrap(id) => risk_modal(
            "TIER 2 · EXTERNAL RUNTIME",
            theme::TIER2_RED,
            "Enable isolated external runtime?",
            "External runtimes are never vendored silently and run only with explicit env allowlists.",
            id,
            "Enable Once",
            Message::ApproveTier2(id.clone()),
        ),
    };

    let backdrop_dismissible = matches!(
        app.overlay,
        OverlayModal::Settings(_)
            | OverlayModal::CreateProject
            | OverlayModal::ProjectContextMenu(_)
    );

    let absorbed_content: Element<'_, Message> = if backdrop_dismissible {
        mouse_area(content).on_press(Message::Noop).into()
    } else {
        content
    };

    let backdrop = container(absorbed_content)
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .style(theme::backdrop_style);

    if backdrop_dismissible {
        mouse_area(backdrop).on_press(Message::CloseOverlay).into()
    } else {
        backdrop.into()
    }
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
                                Message::RemoveDraftFolder(i)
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

    container(
        column![
            row![
                text("Create Project").size(15).color(theme::FG),
                Space::new().width(Length::Fill),
                icon_btn(icons::CLOSE, 15.0, theme::FG_SUBTLE, Message::CloseOverlay),
            ]
            .align_y(Alignment::Center),
            tabs,
            body,
            footer,
        ]
        .spacing(14),
    )
    .padding(20)
    .width(Length::Fixed(460.0))
    .style(theme::modal_style(theme::POPOVER_BORDER))
    .into()
}

fn settings_modal<'a>(app: &'a Cockpit, active: SettingsSection) -> Element<'a, Message> {
    let nav_btn = |ic, label: &'a str, sec: SettingsSection| -> Element<'a, Message> {
        nav_row(ic, label, active == sec, Message::OpenSettings(sec))
    };

    let q = app.settings_search.trim().to_ascii_lowercase();
    let matches_query = |label: &str| q.is_empty() || label.to_ascii_lowercase().contains(&q);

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

    if matches_query("General") {
        any_match = true;
        left_col = left_col.push(text("PREFERENCES").size(10).color(theme::FG_SUBTLE));
        left_col = left_col.push(nav_btn(
            icons::SETTINGS,
            "General",
            SettingsSection::General,
        ));
    }

    let safety_items: [(&[u8], &str, SettingsSection); 3] = [
        (icons::FOLDER, "Defaults", SettingsSection::Defaults),
        (
            icons::RULE_SHIELD,
            "Permissions & Tiers",
            SettingsSection::Permissions,
        ),
        (
            icons::HOOK_BOLT,
            "Context Limits",
            SettingsSection::TokenLimits,
        ),
    ];
    let matched_safety: Vec<_> = safety_items
        .into_iter()
        .filter(|(_, label, _)| matches_query(label))
        .collect();
    if !matched_safety.is_empty() {
        any_match = true;
        left_col = left_col.push(text("INJECTION & SAFETY").size(10).color(theme::FG_SUBTLE));
        for (ic, label, sec) in matched_safety {
            left_col = left_col.push(nav_btn(ic, label, sec));
        }
    }

    if matches_query("Git & Cache") || matches_query("Sources") {
        any_match = true;
        left_col = left_col.push(text("SYSTEM").size(10).color(theme::FG_SUBTLE));
        left_col = left_col.push(nav_btn(
            icons::REFRESH_SHA,
            "Git & Cache",
            SettingsSection::GitCache,
        ));
    }

    let matched_projects: Vec<_> = app
        .projects
        .iter()
        .enumerate()
        .filter(|(_, p)| matches_query(&p.name))
        .collect();
    if !matched_projects.is_empty() {
        any_match = true;
        left_col = left_col.push(text("PROJECTS").size(10).color(theme::FG_SUBTLE));
        for (idx, p) in matched_projects {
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
                column![
                    text(format!("Project: {}", p.name)).size(20).color(theme::FG),
                    text("Configure default injection mode, scope globs, and platform target.")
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
                                    .width(Length::Fixed(220.0))
                                    .style(theme::plain_input),
                            ]
                            .align_y(Alignment::Center),
                            thin_divider(),
                            row![
                                text("Primary folder").size(12).color(theme::FG),
                                Space::new().width(Length::Fill),
                                text(&p.primary_folder).size(11).color(theme::FG_MUTED),
                            ],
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
                                text("Scope globs").size(12).color(theme::FG),
                                Space::new().width(Length::Fill),
                                text_input("crates/**/*.rs", &p.scope_glob)
                                    .on_input(Message::ScopeGlobChanged)
                                    .padding([6, 10])
                                    .size(12)
                                    .width(Length::Fixed(220.0))
                                    .style(theme::plain_input),
                            ]
                            .align_y(Alignment::Center),
                            thin_divider(),
                            row![
                                text("Add member folder").size(12).color(theme::FG),
                                Space::new().width(Length::Fill),
                                text_input("/path/to/member", &app.member_input)
                                    .on_input(Message::MemberInputChanged)
                                    .on_submit(Message::AddMemberFolder)
                                    .padding([6, 10])
                                    .size(12)
                                    .width(Length::Fixed(220.0))
                                    .style(theme::plain_input),
                                button(text("Add").size(11))
                                    .padding([6, 12])
                                    .style(theme::secondary_button)
                                    .on_press(Message::AddMemberFolder),
                            ]
                            .spacing(8)
                            .align_y(Alignment::Center),
                            thin_divider(),
                            row![
                                text("Target platform").size(12).color(theme::FG),
                                Space::new().width(Length::Fill),
                                segmented_switcher(
                                    PlatformTarget::ALL
                                        .iter()
                                        .map(|&t| (t.as_str().to_string(), p.target_platform == t, Message::SelectPlatform(t)))
                                        .collect()
                                ),
                            ]
                            .align_y(Alignment::Center),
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
        SettingsSection::GitCache => column![
            text("Git & Local Sources").size(20).color(theme::FG),
            text("Configure the local directory scanned for skills, rules, agents, MCP servers, and hooks.")
                .size(12)
                .color(theme::FG_MUTED),
            container(
                row![
                    text_input("plugins", &app.source_path)
                        .on_input(Message::SourcePathChanged)
                        .padding([8, 12])
                        .size(12)
                        .width(Length::Fill)
                        .style(theme::plain_input),
                    button(text("Reload Index").size(12))
                        .padding([8, 14])
                        .style(theme::primary_button)
                        .on_press(Message::ReloadSource),
                ]
                .spacing(10),
            )
            .padding(16)
            .width(Length::Fill)
            .style(theme::grouped_card_style),
        ]
        .spacing(16)
        .into(),
        SettingsSection::General => {
            let config_path_lbl = app
                .config_path
                .as_deref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| String::from("In-memory (no XDG path)"));
            let enabled_sources = app.sources.iter().filter(|s| s.enabled).count();
            column![
                text("General").size(20).color(theme::FG),
                text("Application metadata, persisted desktop configuration, and workspace UI defaults.")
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
                            container(text(config_path_lbl).size(11).color(theme::FG_SOFT))
                                .padding([5, 10])
                                .style(theme::code_box_style)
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
                container(setting_row(
                    "Collapse sidebar",
                    "Hide the left navigation rail to maximize canvas width.",
                    toggle_switch(app.sidebar_collapsed, Message::ToggleSidebar),
                ))
                .width(Length::Fill)
                .style(theme::grouped_card_style),
            ]
            .spacing(16)
            .into()
        }
        SettingsSection::Defaults => column![
            text("Defaults").size(20).color(theme::FG),
            text("Configure default injection mode for new projects and sync conflict preference.")
                .size(12)
                .color(theme::FG_MUTED),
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
                        "Sync conflict policy",
                        "Preferred behavior when disk checksum drifts from lock.json.",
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
                        text("Note: preference is persisted to cockpit.toml for conflict prompts. Full sync policy enforcement lands in PR 3 (#63).")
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
            text("Control approval guardrails for executable scripts, hooks, and external runtimes.")
                .size(12)
                .color(theme::FG_MUTED),
            container(setting_row(
                "Tier 1 Script Approval",
                "Always prompt before enabling executable scripts or hooks.",
                toggle_switch(app.prompt_tier1, Message::ToggleTier1Prompt),
            ))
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
        SettingsSection::TokenLimits => column![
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
        ]
        .spacing(16)
        .into(),
    };

    let right_panel = column![
        row![
            Space::new().width(Length::Fill),
            icon_btn(icons::CLOSE, 16.0, theme::FG_MUTED, Message::CloseOverlay),
        ],
        scrollable(right_body).height(Length::Fill),
    ]
    .spacing(6)
    .padding([20, 28]);

    container(
        row![
            container(left_col)
                .padding([16, 14])
                .width(Length::Fixed(228.0))
                .height(Length::Fill)
                .style(theme::settings_left_nav_style),
            container(right_panel)
                .width(Length::Fill)
                .height(Length::Fill),
        ]
        .spacing(0),
    )
    .width(Length::Fixed(920.0))
    .height(Length::Fixed(640.0))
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
    container(
        column![
            row![
                pill("DESTRUCTIVE · REGISTRATION ONLY", theme::PILL_DANGER.0, theme::PILL_DANGER.1, Some(theme::TIER2_RED)),
                Space::new().width(Length::Fill),
                icon_btn(icons::CLOSE, 14.0, theme::FG_SUBTLE, Message::CloseOverlay),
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
    .width(Length::Fixed(440.0))
    .style(theme::modal_style(theme::TIER2_RED))
    .into()
}

fn risk_modal<'a>(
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
    container(
        column![
            row![
                pill(badge, bg, fg, Some(accent)),
                Space::new().width(Length::Fill),
                icon_btn(icons::CLOSE, 14.0, theme::FG_SUBTLE, Message::CloseOverlay),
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
    .width(Length::Fixed(460.0))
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

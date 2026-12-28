//! Plugins catalog view, target project bar, multi-component plugin packs, and standalone skills.

use std::path::PathBuf;

use iced::widget::{Space, button, column, container, row, text, text_input, tooltip};
use iced::{Alignment, Element, Length};
use pa_adapters::{DiscoveredComponent, adapter_for};
use pa_core::{ComponentKind, InjectionMode, PlatformTarget, RiskTier};

use crate::controls::{pill, segmented_switcher, source_tile, with_tooltip};
use crate::icons;
use crate::state::{
    CATALOG_SEARCH_ID, Cockpit, ComponentSyncState, InspectedTarget, MainView, Message,
    make_selection_key,
};
use crate::theme;

use super::badges::{component_kind_label, component_tile_spec, sync_state_pill, unsupported_pill};
use super::banners::dependency_recommendation_banner;
use super::shell::{icon_btn_opt, thin_divider, truncate};

pub(super) fn target_project_bar(app: &Cockpit) -> Element<'_, Message> {
    let Some(active) = app.active_project() else {
        return container(
            row![
                icons::icon(icons::FOLDER, 16.0, theme::palette().fg_muted),
                text("No projects registered yet — create one to stage and sync components from this catalog.")
                    .size(12)
                    .color(theme::palette().fg_muted)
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
        InjectionMode::TeamCommitted => ("Team", theme::palette().pill_team),
        InjectionMode::LocalOverlay => ("Local", theme::palette().pill_local),
    };

    let mut top_row = row![
        icons::icon(icons::FOLDER_PRIMARY, 14.0, theme::palette().fg),
        text("Target:").size(12).color(theme::palette().fg_muted),
        text(&active.name).size(13).color(theme::palette().fg),
        pill(
            active.target_platform.as_str(),
            theme::palette().pill_global.0,
            theme::palette().pill_global.1,
            None,
        ),
        pill(mode_lbl, mode_bg, mode_fg, None),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    if conflict_count > 0 {
        top_row = top_row.push(pill(
            format!("{conflict_count} conflict"),
            theme::palette().pill_danger.0,
            theme::palette().pill_danger.1,
            None,
        ));
    }
    if staged_count > 0 {
        top_row = top_row.push(pill(
            format!("{staged_count} staged"),
            theme::palette().pill_global.0,
            theme::palette().pill_global.1,
            None,
        ));
    } else if !active.selected_ids.is_empty() && conflict_count == 0 {
        top_row = top_row.push(pill(
            "All synced",
            theme::palette().pill_team.0,
            theme::palette().pill_team.1,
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
        let mut switcher = row![
            text("Switch project:")
                .size(11)
                .color(theme::palette().fg_subtle)
        ]
        .spacing(6)
        .align_y(Alignment::Center);
        for (idx, p) in app.projects.iter().enumerate() {
            let is_active = idx == app.active_project_idx;
            switcher = switcher.push(
                button(text(&p.name).size(11).color(if is_active {
                    theme::palette().fg
                } else {
                    theme::palette().fg_muted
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

pub(super) fn plugins_header<'a>(active: MainView) -> Element<'a, Message> {
    row![
        text("Plugins").size(22).color(theme::palette().fg),
        Space::new().width(Length::Fill),
        segmented_switcher(vec![
            (
                "Catalog".into(),
                active == MainView::PluginsCatalog,
                Message::OpenPluginsCatalog
            ),
            (
                "Installed".into(),
                active == MainView::PluginsInstalled,
                Message::OpenPluginsInstalled,
            ),
            (
                "Manage".into(),
                active == MainView::InstallPreview,
                Message::OpenInstallPreview
            ),
        ]),
    ]
    .align_y(Alignment::Center)
    .into()
}

pub(super) fn search_row<'a>(
    query: &'a str,
    placeholder: &'a str,
    filter_active: bool,
) -> Element<'a, Message> {
    let icon_color = if filter_active {
        theme::palette().link_blue
    } else {
        theme::palette().fg_muted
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

pub(super) fn catalog_search_block<'a>(
    app: &'a Cockpit,
    placeholder: &'a str,
) -> Element<'a, Message> {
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
                    theme::palette().fg
                } else {
                    theme::palette().fg_muted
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
                theme::palette().fg
            } else {
                theme::palette().fg_muted
            }))
            .padding([5, 12])
            .style(theme::segmented_item_button(all_src_active))
            .on_press(Message::SetSourceFilter(None)),
        );
        for src in &app.sources {
            let active = app.source_filter.as_deref() == Some(src.id.as_str());
            source_chip_row = source_chip_row.push(
                button(text(&src.id).size(12).color(if active {
                    theme::palette().fg
                } else {
                    theme::palette().fg_muted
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
                theme::palette().fg
            } else {
                theme::palette().fg_muted
            }))
            .padding([5, 12])
            .style(theme::segmented_item_button(all_plat_active))
            .on_press(Message::SetCatalogPlatformFilter(None)),
        );
        for target in PlatformTarget::ALL {
            let active = app.platform_filter == Some(target);
            platform_chip_row = platform_chip_row.push(
                button(text(target.as_str()).size(12).color(if active {
                    theme::palette().fg
                } else {
                    theme::palette().fg_muted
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

pub(super) fn plugins_catalog_view(app: &Cockpit) -> Element<'_, Message> {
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
        plugins_header(app.view),
        target_project_bar(app),
        catalog_search_block(
            app,
            "Search skills, rules, agents, hooks, or MCP sources..."
        ),
        column![
            text("Workspace & Upstream Catalog")
                .size(15)
                .color(theme::palette().fg),
            text(format!(
                "{total_indexed} item(s) indexed across {source_count} source(s) · showing {}",
                items.len()
            ))
            .size(12)
            .color(theme::palette().fg_muted),
        ]
        .spacing(2),
    ]
    .spacing(20);

    if items.is_empty() {
        content = content.push(
            container(
                column![
                    icons::icon(icons::FOLDER, 22.0, theme::palette().fg_subtle),
                    text("No components match this source or filter")
                        .size(14)
                        .color(theme::palette().fg),
                    text("Try reloading or changing the source path in Settings → Git & Cache.")
                        .size(12)
                        .color(theme::palette().fg_muted),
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
                button(text(lbl).size(12).color(theme::palette().fg_muted))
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

pub(super) fn multi_component_plugins_section<'a>(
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
                    theme::palette().fg
                } else {
                    theme::palette().fg_subtle
                }
            ),
            text(plugin_id.to_string())
                .size(13)
                .color(theme::palette().fg),
            pill(
                src_id.to_string(),
                theme::palette().pill_plugin.0,
                theme::palette().pill_plugin.1,
                None
            ),
            pill(
                format!("{} components · ~{group_tokens} tok", items.len()),
                theme::palette().track_bg,
                theme::palette().fg_muted,
                None,
            ),
            Space::new().width(Length::Fill),
            text(if expanded { "Collapse" } else { "Cherry-Pick" })
                .size(11)
                .color(theme::palette().link_blue),
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        if let Some(license) = items.iter().find_map(|c| c.license.as_deref()) {
            hdr_row = hdr_row.push(pill(
                license,
                theme::palette().track_bg,
                theme::palette().fg_subtle,
                None,
            ));
        }

        card = card.push(
            row![
                button(hdr_row)
                    .padding([10, 14])
                    .width(Length::Fill)
                    .style(theme::borderless_row_button(expanded))
                    .on_press(Message::ToggleExpandPlugin(group_key.clone())),
                button(text("Stage Group").size(10))
                    .padding([3, 8])
                    .style(theme::secondary_button)
                    .on_press(Message::RequestStageGroup(group_key.clone())),
            ]
            .align_y(Alignment::Center)
            .spacing(6)
            .padding(iced::Padding::default().right(12)),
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
                        theme::palette().track_bg,
                        theme::palette().fg_soft,
                        None,
                    ),
                    text(&comp.id).size(12).color(theme::palette().fg),
                    Space::new().width(Length::Fill),
                ]
                .spacing(6)
                .align_y(Alignment::Center);
                for plat in &comp.supported_platforms {
                    item_row = item_row.push(pill(
                        plat.as_str(),
                        theme::palette().pill_global.0,
                        theme::palette().pill_global.1,
                        None,
                    ));
                }
                item_row = item_row.push(
                    button(text("Pin").size(10).color(theme::palette().fg_soft))
                        .padding([3, 7])
                        .style(theme::secondary_button)
                        .on_press(Message::SaveStandaloneSkill {
                            key: comp_key.clone(),
                            detach: false,
                        }),
                );
                item_row = item_row.push(
                    button(text("Detach").size(10).color(theme::palette().fg_soft))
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
            .color(theme::palette().fg),
        container(card)
            .width(Length::Fill)
            .style(theme::grouped_card_style),
    ]
    .spacing(8)
    .into()
}

pub(super) fn standalone_skills_section<'a>(app: &'a Cockpit) -> Element<'a, Message> {
    let mut rows = column![].spacing(0);
    for (idx, rec) in app.standalone_skills.iter().enumerate() {
        if idx > 0 {
            rows = rows.push(thin_divider());
        }
        let (badge_lbl, (bg, fg)) = if rec.origin.is_detached() {
            ("Detached Local", theme::palette().pill_warn)
        } else {
            ("Pinned Upstream", theme::palette().pill_team)
        };
        let mut r = row![
            text(&rec.id).size(12).color(theme::palette().fg),
            pill(
                &rec.source_id,
                theme::palette().pill_plugin.0,
                theme::palette().pill_plugin.1,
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
            text("Saved Standalone Skills")
                .size(14)
                .color(theme::palette().fg),
            pill(
                app.standalone_skills.len().to_string(),
                theme::palette().track_bg,
                theme::palette().fg_muted,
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

pub(super) fn catalog_item_cell<'a>(
    app: &'a Cockpit,
    comp: &'a DiscoveredComponent,
) -> Element<'a, Message> {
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
        (c, theme::palette().track_bg, theme::palette().fg_subtle)
    } else {
        component_tile_spec(comp.kind)
    };
    let title_color = if unsupported.is_some() && !selected {
        theme::palette().fg_subtle
    } else {
        theme::palette().fg
    };
    let desc_color = if unsupported.is_some() && !selected {
        theme::palette().disabled_text
    } else {
        theme::palette().fg_muted
    };
    let (src_bg, src_fg) = if unsupported.is_some() && !selected {
        (theme::palette().track_bg, theme::palette().fg_subtle)
    } else {
        theme::palette().pill_plugin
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
        title_row = title_row.push(unsupported_pill());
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
            theme::palette().pill_global.0,
            theme::palette().pill_global.1,
            None,
        ));
    }
    match comp.risk_tier {
        RiskTier::Tier1Executable => {
            title_row = title_row.push(pill(
                "Tier 1",
                theme::palette().pill_warn.0,
                theme::palette().pill_warn.1,
                None,
            ));
        }
        RiskTier::Tier2Runtime => {
            title_row = title_row.push(pill(
                "Tier 2",
                theme::palette().pill_danger.0,
                theme::palette().pill_danger.1,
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
                title_row.wrap(),
                text(truncate(&comp.description, 44))
                    .size(12)
                    .color(desc_color),
            ]
            .spacing(2)
            .width(Length::Fill),
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    )
    .padding([8, 6])
    .width(Length::Fill)
    .style(theme::borderless_row_button(inspected))
    .on_press(Message::InspectComponent(comp_key.clone()));

    row![
        body,
        icon_btn_opt(
            action_icon,
            16.0,
            if blocked {
                theme::palette().disabled_text
            } else {
                theme::palette().link_blue
            },
            if blocked {
                None
            } else {
                Some(Message::RequestToggleComponent(comp_key))
            },
            action_tip,
        ),
    ]
    .align_y(Alignment::Center)
    .width(Length::FillPortion(1))
    .into()
}

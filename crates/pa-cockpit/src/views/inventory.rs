//! Unified managed + native project component inventory view and 5-axis filter bar.

use std::collections::BTreeSet;

use iced::widget::{Space, button, column, container, row, text};
use iced::{Alignment, Element, Length};
use pa_adapters::adapter_for;
use pa_core::{
    ComponentKind, ComponentOwnership, FolderRole, NativeCollisionKind, NativeCollisionWarning,
    NativeComponentEntry, PlatformTarget, RiskTier,
};

use crate::config::expand_tilde;
use crate::controls::{pill, source_tile};
use crate::icons;
use crate::state::{
    Cockpit, ComponentSyncState, InspectedTarget, InventoryOriginFilter, InventoryPlatformFilter,
    Message, entry_collisions, entry_has_conflict, folder_attribution_label,
    inventory_folder_options,
};
use crate::theme;

use super::badges::{
    component_kind_label, component_tile_spec, filter_chip, injection_mode_pill, ownership_pill,
    platform_label, risk_tier_pill, sync_state_pill, unsupported_pill,
};
use super::banners::cross_source_collision_banner;
use super::project::{no_project_selected_view, project_header};
use super::shell::{thin_divider, truncate};

pub(super) fn collision_warnings_card<'a>(
    collisions: &'a [NativeCollisionWarning],
) -> Element<'a, Message> {
    let mut rows = column![].spacing(6);
    rows = rows.push(
        row![
            icons::icon(icons::WARNING_TRIANGLE, 14.0, theme::palette().tier1_amber),
            text(format!(
                "Pre-sync Native Collisions & Shadowing ({})",
                collisions.len()
            ))
            .size(12)
            .color(theme::palette().tier1_amber),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    );
    for w in collisions.iter().take(6) {
        let (tag, bg, fg) = match w.kind {
            NativeCollisionKind::CatalogOverridesNative => (
                "OVERRIDE",
                theme::palette().pill_danger.0,
                theme::palette().pill_danger.1,
            ),
            NativeCollisionKind::MonorepoFolderOverlap => (
                "SHADOW",
                theme::palette().pill_warn.0,
                theme::palette().pill_warn.1,
            ),
        };
        rows = rows.push(
            row![
                pill(tag, bg, fg, None),
                text(&w.message)
                    .size(11)
                    .color(theme::palette().fg_soft)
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
            .color(theme::palette().fg_muted),
        );
    }
    container(rows)
        .padding([12, 16])
        .width(Length::Fill)
        .style(theme::warn_banner_style(10.0))
        .into()
}

pub(super) fn project_injected_view<'a>(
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

    let scope_display = project.scope_glob.trim();
    let native_count = project.cached_inventory.native_unmanaged_count();
    let collision_count = project.cached_inventory.collisions.len();

    let mut summary_pills = row![
        pill(
            format!("Platform: {}", project.target_platform.as_str()),
            theme::palette().pill_global.0,
            theme::palette().pill_global.1,
            None,
        ),
        injection_mode_pill(project.injection_mode, true),
        pill(
            format!("Managed: {}", project.selected_ids.len()),
            theme::palette().pill_team.0,
            theme::palette().pill_team.1,
            None,
        ),
        pill(
            format!("Native: {native_count}"),
            theme::palette().track_bg,
            theme::palette().fg_soft,
            None,
        ),
    ]
    .spacing(6)
    .align_y(Alignment::Center);
    if collision_count > 0 {
        summary_pills = summary_pills.push(pill(
            format!("{collision_count} collision"),
            theme::palette().pill_danger.0,
            theme::palette().pill_danger.1,
            None,
        ));
    }
    if !scope_display.is_empty() {
        summary_pills = summary_pills.push(pill(
            format!("Scope: {scope_display}"),
            theme::palette().track_bg,
            theme::palette().fg_muted,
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
            .color(theme::palette().fg_subtle)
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
            .color(theme::palette().fg_subtle)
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
            .color(theme::palette().fg_subtle)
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
            .color(theme::palette().fg_subtle)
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
            button(text("Reset").size(11).color(theme::palette().link_blue))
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
                    theme::palette().track_bg,
                    theme::palette().fg_muted,
                ));
                let desc = comp
                    .map(|c| c.description.as_str())
                    .unwrap_or("Not found in the currently indexed sources.");

                let mut meta_row = row![
                    text(display_id).size(13).color(theme::palette().fg),
                    injection_mode_pill(project.injection_mode, false),
                    pill(
                        "Primary",
                        theme::palette().pill_global.0,
                        theme::palette().pill_global.1,
                        None
                    ),
                    pill(
                        format!("Source: {source_id_str}"),
                        theme::palette().pill_plugin.0,
                        theme::palette().pill_plugin.1,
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
                        theme::palette().pill_danger.0,
                        theme::palette().pill_danger.1,
                        None,
                    ));
                }
                if let Some(c) = comp
                    && c.risk_tier != RiskTier::Tier0Declarative
                {
                    meta_row = meta_row.push(risk_tier_pill(c.risk_tier));
                }
                if unsupported.is_some() {
                    meta_row = meta_row.push(unsupported_pill());
                }
                if let Some(sha) = short_sha {
                    meta_row = meta_row.push(pill(
                        format!("@ {sha}"),
                        theme::palette().track_bg,
                        theme::palette().fg_muted,
                        None,
                    ));
                }

                managed_rows.push(
                    container(
                        row![
                            source_tile(code, t_bg, t_fg, 34.0),
                            column![
                                meta_row,
                                text(truncate(desc, 72))
                                    .size(12)
                                    .color(theme::palette().fg_muted),
                            ]
                            .spacing(3)
                            .width(Length::Fill),
                            row![
                                button(
                                    row![
                                        icons::icon(icons::COPY, 12.0, theme::palette().fg_muted),
                                        text("Copy ID").size(11).color(theme::palette().fg_muted),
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
                icons::icon(icons::PLUGINS_GRID, 22.0, theme::palette().fg_subtle),
                text(empty_msg).size(13).color(theme::palette().fg),
                text("Browse the Plugins catalog to stage components, or add folders containing existing agent configs.")
                    .size(12)
                    .color(theme::palette().fg_muted),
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
            text("Project Components")
                .size(14)
                .color(theme::palette().fg),
            pill(
                total_shown.to_string(),
                theme::palette().track_bg,
                theme::palette().fg_muted,
                None,
            ),
            Space::new().width(Length::Fill),
            text(if app.allow_sidebar_file_edits {
                "Click an item to view or edit in Right Sidebar"
            } else {
                "Read-only inspection (editing disabled in Settings)"
            })
            .size(11)
            .color(theme::palette().fg_subtle),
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

pub(super) fn inventory_item_row<'a>(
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
        theme::palette().pill_global
    } else {
        (theme::palette().track_bg, theme::palette().fg_muted)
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
        text(&entry.id).size(13).color(theme::palette().fg),
        ownership_pill(entry.ownership, false),
        pill(folder_lbl, folder_bg, folder_fg, None),
        pill(
            platform_label(entry.platform),
            theme::palette().track_bg,
            theme::palette().fg_muted,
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
                theme::palette().pill_danger.0
            } else {
                theme::palette().pill_warn.0
            },
            if entry.risk_tier == RiskTier::Tier2Runtime {
                theme::palette().tier2_red
            } else {
                theme::palette().tier1_amber
            },
            None,
        ));
    } else if is_unmanaged {
        meta_row = meta_row.push(pill(
            "Unmanaged",
            theme::palette().track_bg,
            theme::palette().fg_subtle,
            None,
        ));
    }
    if has_collision {
        meta_row = meta_row.push(pill(
            "Collision",
            theme::palette().pill_danger.0,
            theme::palette().pill_danger.1,
            None,
        ));
    } else if has_disk_conflict {
        meta_row = meta_row.push(pill(
            "Conflict",
            theme::palette().pill_danger.0,
            theme::palette().pill_danger.1,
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
                    .color(theme::palette().fg_muted),
            ]
            .spacing(3)
            .width(Length::Fill),
            text(tok_label).size(11).color(theme::palette().fg_subtle),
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

//! Multi-target Diff & Sync preview view.

use std::collections::BTreeSet;
use std::path::Path;

use iced::widget::{button, column, container, row, text};
use iced::{Alignment, Element, Length};
use pa_adapters::adapter_for;
use pa_core::{InjectionMode, SyncActionKind};

use crate::controls::pill;
use crate::state::{Cockpit, Message};
use crate::theme;

use super::banners::cross_source_collision_banner;
use super::inventory::collision_warnings_card;
use super::shell::thin_divider;

pub(super) fn diff_sync_view<'a>(
    app: &'a Cockpit,
    _budget: pa_core::BudgetSummary,
) -> Element<'a, Message> {
    let Some(project) = app.active_project() else {
        return text("Select a project first.")
            .size(13)
            .color(theme::palette().fg_muted)
            .into();
    };

    if let Some(key) = app.missing_selection(project) {
        let actions = row![
            button("Open Plugins")
                .style(theme::primary_button)
                .on_press(Message::OpenPluginsCatalog),
            button("Unstage missing selection")
                .style(theme::secondary_button)
                .on_press(Message::RequestToggleComponent(key.to_owned())),
        ]
        .spacing(10);
        let warning = column![
            text("Sync paused").size(22).color(theme::palette().fg),
            text(format!("Missing selection · {key}")).size(15).color(theme::palette().fg),
            text("Refresh the original source in Settings. If the component moved, stage its replacement in Plugins, then unstage the missing selection here.").size(14),
            text("Unstaging without a replacement can remove managed files on the next sync. Preview changes before applying.")
                .size(13)
                .color(theme::palette().fg_muted),
            actions,
        ]
        .spacing(14);
        return container(warning)
            .padding(20)
            .width(Length::Fill)
            .style(theme::grouped_card_style)
            .into();
    }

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
            target_cards =
                target_cards.push(diff_target_card(heading, scope_lbl, &target_res.report));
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
            rep,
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
                        .color(theme::palette().fg_muted),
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
        lines.extend(
            excluded_paths
                .iter()
                .map(|path| pa_core::injector::git_exclude_pattern(path)),
        );
        lines.push(String::from("# END plugin-agent local overlay"));
        lines.join("\n")
    };

    let mut page = column![
        row![
            column![
                text("Diff & Sync Preview")
                    .size(22)
                    .color(theme::palette().fg),
                text(format!(
                    "{} · atomic write to manifest.toml & lock.json",
                    project.name
                ))
                .size(12)
                .color(theme::palette().fg_muted),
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
                    .color(theme::palette().fg_subtle),
                container(
                    text(exclude_preview)
                        .size(11)
                        .color(theme::palette().fg_muted)
                )
                .padding(12)
                .width(Length::Fill)
                .style(theme::code_box_style),
            ]
            .spacing(6),
        )
        .spacing(18)
        .into()
}

pub(super) fn diff_target_card<'a>(
    heading: String,
    scope_lbl: String,
    report: &'a pa_core::InjectionReport,
) -> Element<'a, Message> {
    let plan_changes = &report.plan.changes;
    let mut rows = column![].spacing(0);
    if plan_changes.is_empty() {
        rows = rows.push(
            container(
                text("Everything is in sync — zero pending file writes.")
                    .size(12)
                    .color(theme::palette().fg_muted),
            )
            .padding([12, 16]),
        );
    } else {
        for (i, ch) in plan_changes.iter().enumerate() {
            if i > 0 {
                rows = rows.push(thin_divider());
            }
            let (badge, (bg, fg)) = match ch.action {
                SyncActionKind::Create | SyncActionKind::Update if !report.dry_run => {
                    ("WRITTEN", theme::palette().pill_team)
                }
                SyncActionKind::Remove if !report.dry_run => {
                    ("REMOVED", theme::palette().pill_team)
                }
                SyncActionKind::Create | SyncActionKind::Update => {
                    ("WRITE", theme::palette().pill_global)
                }
                SyncActionKind::Remove => ("REMOVE", theme::palette().pill_warn),
                SyncActionKind::ConflictLocalModified => ("CONFLICT", theme::palette().pill_danger),
                SyncActionKind::Unchanged => ("CLEAN", theme::palette().pill_team),
            };
            rows = rows.push(
                container(
                    row![
                        text(ch.relative_path.clone())
                            .size(12)
                            .color(theme::palette().fg)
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
            text(heading)
                .size(13)
                .color(theme::palette().fg)
                .width(Length::Fill),
            pill(
                scope_lbl,
                theme::palette().track_bg,
                theme::palette().fg_muted,
                None
            ),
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

//! Project overview workspace, folder targets, stacked token cost chart, and gateway savings banner.

use crate::focus::button;
use iced::widget::{Space, column, container, row, text};
use iced::{Alignment, Color, Element, Length};
use pa_adapters::adapter_for;
use pa_core::{BudgetWarning, InjectionStrategy, MemberFolderKind};

use crate::config::expand_tilde;
use crate::controls::{dot_label, pill, progress_bar, segmented_switcher, stacked_progress_bar};
use crate::icons;
use crate::state::{BreakdownCategory, CategoryBreakdown, Cockpit, MainView, Message};
use crate::theme;

use super::badges::{injection_mode_pill, sync_state_pill, unsupported_pill};
use super::inventory::collision_warnings_card;
use super::shell::{icon_btn, thin_divider, truncate};

pub(super) fn no_project_selected_view<'a>() -> Element<'a, Message> {
    container(
        column![
            icons::icon(icons::FOLDER, 24.0, theme::palette().fg_subtle),
            text("No project selected")
                .size(15)
                .color(theme::palette().fg),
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

pub(super) fn project_diff_label(app: &Cockpit, project: &crate::state::ProjectEntry) -> String {
    let (staged, conflicts) = app.cached_project_staged_and_conflict_counts(project);
    if conflicts > 0 {
        let label = if conflicts == 1 {
            "conflict"
        } else {
            "conflicts"
        };
        return format!("Diff ({conflicts} {label})");
    }
    let changes = project_pending_changes(project);
    if changes == 0 && staged > 0 {
        return format!("Diff ({staged} staged)");
    }
    format!("Diff ({changes})")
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

pub(super) fn project_header<'a>(
    app: &'a Cockpit,
    project: &'a crate::state::ProjectEntry,
    subtitle: &'a str,
) -> Element<'a, Message> {
    let diff_lbl = project_diff_label(app, project);
    let missing = app.missing_selection(project);
    let name: Element<'_, Message> = if app.panes.rename {
        iced::widget::text_input("Project name", &project.name)
            .id(iced::widget::Id::new("rename"))
            .padding(5)
            .size(15)
            .on_input(Message::ProjectNameChanged)
            .on_submit(Message::RenameProject)
            .style(theme::plain_input)
            .into()
    } else {
        text(&project.name)
            .size(19)
            .color(theme::palette().fg)
            .width(Length::Fill)
            .into()
    };
    let header = column![
        column![
            row![
                name,
                icon_btn(
                    icons::EDIT_PENCIL,
                    14.0,
                    theme::palette().fg_subtle,
                    Message::RenameProject,
                    "Rename project",
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            text(subtitle).size(12).color(theme::palette().fg_muted),
        ]
        .spacing(2)
        .width(Length::Fill),
        row![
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
                .on_press_maybe(missing.is_none().then_some(Message::ApplySync)),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .wrap()
    ]
    .spacing(8);

    if let Some(key) = missing {
        column![
            header,
            text(format!(
                "Sync paused. Restore {key} or unstage it in Diff to enable Apply Sync."
            ))
            .size(12)
            .color(theme::palette().fg_muted)
        ]
        .spacing(6)
        .into()
    } else {
        header.into()
    }
}

pub(super) fn project_workspace_view<'a>(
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
    let mode_pill = injection_mode_pill(project.injection_mode, false);
    folder_rows = folder_rows.push(
        container(
            row![
                icons::icon(icons::FOLDER_PRIMARY, 15.0, theme::palette().fg),
                text(format!("{}/", project.primary_folder.trim_end_matches('/')))
                    .size(13)
                    .color(theme::palette().fg)
                    .width(Length::Fill),
                pill(
                    "Primary",
                    theme::palette().pill_global.0,
                    theme::palette().pill_global.1,
                    None
                ),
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
                    icons::icon(icons::FOLDER, 15.0, theme::palette().fg_muted),
                    text(format!("{}/", m.trim_end_matches('/')))
                        .size(13)
                        .color(theme::palette().fg)
                        .width(Length::Fill),
                    pill(
                        badge_text,
                        theme::palette().pill_local.0,
                        theme::palette().pill_local.1,
                        None
                    ),
                    icon_btn(
                        icons::CLOSE,
                        13.0,
                        theme::palette().fg_subtle,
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
                icons::icon(icons::PLUS, 14.0, theme::palette().fg),
                text("Add Folder").size(12).color(theme::palette().fg),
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
        text("Folders").size(14).color(theme::palette().fg),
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
        theme::palette().cat_rules,
        "Rules",
        breakdown.rules_tokens,
        limit,
        breakdown.rules_items,
    ));
    legend = legend.push(breakdown_row(
        app,
        BreakdownCategory::Skills,
        theme::palette().cat_skills,
        "Skills",
        breakdown.skills_tokens,
        limit,
        breakdown.skills_items,
    ));
    legend = legend.push(breakdown_row(
        app,
        BreakdownCategory::McpTools,
        theme::palette().cat_mcp,
        "MCP Tools",
        breakdown.mcp_tokens,
        limit,
        breakdown.mcp_items,
    ));
    legend = legend.push(breakdown_row(
        app,
        BreakdownCategory::Hooks,
        theme::palette().cat_hooks,
        "Hooks & Commands",
        breakdown.hooks_tokens,
        limit,
        breakdown.hooks_items,
    ));

    let mut cost_body = column![
        text("Estimated token footprint when these rules, skills, MCP tools, and hooks are loaded by your target AI agent. Click Show breakdowns to inspect heavy items before syncing (not live AI usage).")
            .size(12)
            .color(theme::palette().fg_muted),
        column![
            row![
                text("Rules (Always-on · Tier 1)").size(12).color(theme::palette().fg),
                Space::new().width(Length::Fill),
                text(format!("{} / {} tokens ({:.1}%)", breakdown.rules_tokens, project.budget_limit, rules_ratio * 100.0))
                    .size(11)
                    .color(theme::palette().fg_muted),
            ],
            progress_bar(rules_ratio, theme::palette().cat_rules),
        ]
        .spacing(6),
        column![
            row![
                text("Other Customizations (Stacked · Tier 2 On-Trigger)").size(12).color(theme::palette().fg),
                Space::new().width(Length::Fill),
                text(format!("{} / {} tokens ({:.1}%)", other_total, project.budget_limit, (other_total as f32 / limit) * 100.0))
                    .size(11)
                    .color(theme::palette().fg_muted),
            ],
            stacked_progress_bar(&[
                (skills_ratio, theme::palette().cat_skills),
                (mcp_ratio, theme::palette().cat_mcp),
                (hooks_ratio, theme::palette().cat_hooks),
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
                theme::palette().pill_local.0,
                theme::palette().pill_local.1,
                None,
            )
        } else {
            pill(
                "Managed Copy",
                theme::palette().pill_plugin.0,
                theme::palette().pill_plugin.1,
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
                            text("Copy vs. MCP Gateway")
                                .size(12)
                                .color(theme::palette().fg),
                            strategy_pill,
                        ]
                        .spacing(8)
                        .align_y(Alignment::Center),
                        text(detail).size(11).color(theme::palette().fg_muted),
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
            warn_col = warn_col.push(text(msg).size(11).color(theme::palette().tier1_amber));
        }
        cost_body = cost_body.push(
            container(warn_col)
                .padding([8, 12])
                .width(Length::Fill)
                .style(theme::code_box_style),
        );
    }

    let cost_section = column![
        text("Estimated Context Cost")
            .size(14)
            .color(theme::palette().fg),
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
                        .color(theme::palette().fg_muted),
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
            let mut item_row = row![
                text(display_id).size(13).color(theme::palette().fg),
                injection_mode_pill(project.injection_mode, false),
                pill(
                    source_lbl,
                    theme::palette().pill_plugin.0,
                    theme::palette().pill_plugin.1,
                    None
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center);
            if let Some(status_badge) = sync_state_pill(sync_state) {
                item_row = item_row.push(status_badge);
            }
            if unsupported.is_some() {
                item_row = item_row.push(unsupported_pill());
            }
            skills_card = skills_card.push(
                row![
                    button(
                        column![
                            item_row.wrap(),
                            text(truncate(desc, 88))
                                .size(12)
                                .color(theme::palette().fg_muted),
                        ]
                        .spacing(4),
                    )
                    .padding([12, 16])
                    .width(Length::Fill)
                    .style(theme::borderless_row_button(false))
                    .on_press(Message::InspectComponent(id.clone())),
                    icon_btn(
                        icons::COPY,
                        13.0,
                        theme::palette().fg_subtle,
                        Message::CopyComponentId(id.clone()),
                        "Copy component ID",
                    )
                ]
                .align_y(Alignment::Center)
                .padding(iced::Padding::default().right(12)),
            );
        }
    }

    let skills_section = column![
        row![
            text("Components").size(14).color(theme::palette().fg),
            pill(
                project.selected_ids.len().to_string(),
                theme::palette().track_bg,
                theme::palette().fg_muted,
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

pub(super) fn breakdown_row<'a>(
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
        button(text(action_txt).size(12).color(theme::palette().link_blue))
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
            text(name).size(11).color(theme::palette().fg),
            Space::new().width(Length::Fill),
            text(format!("{tok} tok"))
                .size(11)
                .color(theme::palette().fg_subtle),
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

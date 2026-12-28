//! Installed source bundles view and collapsible component-kind accordions.

use crate::focus::button;
use iced::widget::{Space, column, row, rule, text};
use iced::{Alignment, Color, Element, Length};
use pa_adapters::{DiscoveredComponent, adapter_for};
use pa_core::{ComponentKind, ProviderKind};

use crate::controls::{pill, source_tile};
use crate::icons;
use crate::state::{Cockpit, ComponentSyncState, Message, SettingsSection, make_selection_key};
use crate::theme;

use super::badges::{sync_state_pill, unsupported_pill};
use super::catalog::{catalog_search_block, plugins_header, target_project_bar};
use super::shell::{icon_btn, icon_btn_opt, truncate};

pub(super) fn plugins_installed_view(app: &Cockpit) -> Element<'_, Message> {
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
            theme::palette().pill_local.0,
            theme::palette().pill_local.1,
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
        let columns = if app.content_width() < 680. { 1 } else { 2 };
        for pair in app.sources.chunks(columns) {
            let mut bundle_row = row![].spacing(24);
            for src in pair {
                let (code, bg, fg, badge, action_msg) = match src.provider {
                    ProviderKind::Git => {
                        let badge = if app.in_flight_git_fetches.contains(&src.id) {
                            "Fetching..."
                        } else if app.source_indices.contains_key(&src.id) {
                            "Cached"
                        } else {
                            "Fetch"
                        };
                        (
                            "GIT",
                            theme::palette().pill_global.0,
                            theme::palette().pill_global.1,
                            badge,
                            Message::FetchGitSource(src.id.clone()),
                        )
                    }
                    _ => (
                        "LCL",
                        theme::palette().pill_local.0,
                        theme::palette().pill_local.1,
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
            if pair.len() < columns {
                bundle_row = bundle_row.push(Space::new().width(Length::FillPortion(1)));
            }
            bundles_col = bundles_col.push(bundle_row);
        }
    }

    let mut content = column![
        plugins_header(app.view),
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
            color: theme::palette().border_subtle,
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
pub(super) fn bundle_tile<'a>(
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
    let body = button(
        row![
            source_tile(code, bg, fg, 36.0),
            column![
                row![
                    text(title).size(13).color(theme::palette().fg),
                    pill(
                        badge,
                        theme::palette().pill_local.0,
                        theme::palette().pill_local.1,
                        None
                    ),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
                text(desc.to_string())
                    .size(12)
                    .color(theme::palette().fg_muted),
            ]
            .spacing(2)
            .width(Length::Fill),
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    )
    .padding([8, 6])
    .width(Length::Fill)
    .style(theme::borderless_row_button(false))
    .on_press(on_press);
    row![
        body,
        icon_btn(
            action_icon,
            14.0,
            theme::palette().fg_muted,
            on_action,
            "Refresh or configure source",
        ),
    ]
    .align_y(Alignment::Center)
    .width(Length::FillPortion(1))
    .into()
}

pub(super) fn accordion_section<'a>(
    app: &'a Cockpit,
    title: &'a str,
    count: usize,
    open: bool,
    on_toggle: Message,
    items: &[&'a DiscoveredComponent],
) -> Element<'a, Message> {
    let hdr = button(
        row![
            text(title).size(14).color(theme::palette().fg),
            pill(
                count.to_string(),
                theme::palette().track_bg,
                theme::palette().fg_muted,
                None
            ),
            icons::icon(
                icons::CHEVRON_DOWN,
                13.0,
                if open {
                    theme::palette().fg_muted
                } else {
                    theme::palette().fg_subtle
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
            (theme::palette().track_bg, theme::palette().fg_subtle)
        } else {
            theme::palette().pill_plugin
        };
        let desc_color = if unsupported.is_some() && !selected {
            theme::palette().disabled_text
        } else {
            theme::palette().fg_muted
        };
        let mut row_content = row![
            text(format!("/{}", comp.id))
                .size(12)
                .color(if unsupported.is_some() && !selected {
                    theme::palette().fg_subtle
                } else {
                    theme::palette().fg
                })
                .width(Length::Fixed(180.0)),
            pill(&comp.source_id, src_bg, src_fg, None),
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        if let Some(status_badge) = sync_state_pill(sync_state) {
            row_content = row_content.push(status_badge);
        } else if unsupported.is_some() {
            row_content = row_content.push(pill(
                "Blocked",
                theme::palette().track_bg,
                theme::palette().fg_subtle,
                None,
            ));
        } else {
            row_content = row_content.push(pill(
                "Available",
                theme::palette().pill_local.0,
                theme::palette().pill_local.1,
                None,
            ));
        }
        if unsupported.is_some() {
            row_content = row_content.push(unsupported_pill());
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
        row_content = row_content.push(
            text(truncate(&comp.description, 48))
                .size(12)
                .color(desc_color)
                .width(Length::Fill),
        );

        list = list.push(
            row![
                button(row_content.wrap())
                    .padding([6, 4])
                    .width(Length::Fill)
                    .style(theme::borderless_row_button(false))
                    .on_press(Message::InspectComponent(comp_key.clone())),
                icon_btn_opt(
                    if selected { icons::CLOSE } else { icons::PLUS },
                    14.0,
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
                )
            ]
            .align_y(Alignment::Center),
        );
    }
    list.into()
}

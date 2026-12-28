//! Per-project and Git/Sources settings sections extracted from `views/settings.rs`.

use crate::focus::button;
use iced::widget::{Space, column, container, row, text, text_input};
use iced::{Alignment, Element, Length};
use pa_core::{InjectionMode, InjectionStrategy, PlatformTarget, ProviderKind};

use crate::config::expand_tilde;
use crate::controls::{compact_segmented_switcher, pill, segmented_switcher, toggle_switch};
use crate::icons;
use crate::state::{Cockpit, Message};
use crate::theme;

use super::settings::stacked_setting;
use super::shell::{icon_btn, thin_divider, truncate};

pub(super) fn project_settings_section<'a>(app: &'a Cockpit, idx: usize) -> Element<'a, Message> {
    if let Some(p) = app.projects.get(idx) {
        let primary_dir = expand_tilde(p.primary_folder.trim());
        let mut member_list = column![].spacing(6);
        if p.member_folders.is_empty() {
            member_list = member_list.push(
                text("No member folders added yet.")
                    .size(11)
                    .color(theme::palette().fg_subtle),
            );
        } else {
            for (m_idx, m_path) in p.member_folders.iter().enumerate() {
                member_list = member_list.push(
                    row![
                        icons::icon(icons::FOLDER, 13.0, theme::palette().fg_muted),
                        text(m_path)
                            .size(11)
                            .color(theme::palette().fg_soft)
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
                text(format!("Project: {}", p.name)).size(20).color(theme::palette().fg),
                text("Configure pinning, per-project token budget, folders, scope globs, and platform target.")
                    .size(12)
                    .color(theme::palette().fg_muted),
                container(
                    column![
                        row![
                            text("Project name").size(12).color(theme::palette().fg),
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
                                text("Pin project").size(12).color(theme::palette().fg),
                                text("Keep this project in the Pinned section of the left sidebar.")
                                    .size(11)
                                    .color(theme::palette().fg_muted),
                            ]
                            .spacing(2)
                            .width(Length::Fill),
                            toggle_switch(p.pinned, Message::TogglePinProject(idx)),
                        ]
                        .align_y(Alignment::Center),
                        thin_divider(),
                        row![
                            column![
                                text("Token budget limit").size(12).color(theme::palette().fg),
                                text(crate::state::budget_hint(&app.project_budget_input).unwrap_or("Per-project Estimated Context Cost limit (does not alter global default)."))
                                    .size(11)
                                    .color(theme::palette().fg_muted),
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
                                text("Primary folder").size(12).color(theme::palette().fg),
                                text(&p.primary_folder).size(11).color(theme::palette().fg_muted),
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
                            text("Injection mode").size(12).color(theme::palette().fg),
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
                                text("Zero-file MCP Gateway (pa mcp-gateway)").size(12).color(theme::palette().fg),
                                text("Emit a single MCP config entry instead of copying SKILL.md files.")
                                    .size(11)
                                    .color(theme::palette().fg_muted),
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
                            text("Scope globs").size(12).color(theme::palette().fg),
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
                            text("Member folders").size(12).color(theme::palette().fg),
                            member_list,
                        ]
                        .spacing(6),
                        thin_divider(),
                        column![
                            text("Target platform").size(12).color(theme::palette().fg),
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
                            text("Remove from Cockpit (keeps disk files)").size(12).color(theme::palette().danger_fg),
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
        text("Project not found.")
            .size(13)
            .color(theme::palette().fg_muted)
            .into()
    }
}

pub(super) fn git_cache_settings_section<'a>(app: &'a Cockpit) -> Element<'a, Message> {
    let mut src_rows = column![].spacing(0);
    if app.sources.is_empty() {
        src_rows = src_rows.push(
            container(
                text("No sources registered yet. Add a local folder or Git repository below.")
                    .size(12)
                    .color(theme::palette().fg_muted),
            )
            .padding([12, 16]),
        );
    } else {
        for (i, src) in app.sources.iter().enumerate() {
            if i > 0 {
                src_rows = src_rows.push(thin_divider());
            }
            let (prov_lbl, (p_bg, p_fg)) = match src.provider {
                ProviderKind::Git => ("Git", theme::palette().pill_global),
                ProviderKind::Local => ("Local", theme::palette().pill_local),
                _ => ("Other", theme::palette().pill_local),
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
            let fetching = app.in_flight_git_fetches.contains(&src.id);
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
                        toggle_switch(src.enabled, Message::ToggleSourceEnabled(src.id.clone())),
                        column![
                            row![
                                text(&src.id).size(13).color(theme::palette().fg),
                                pill(prov_lbl, p_bg, p_fg, None),
                                pill(
                                    sha_badge,
                                    theme::palette().track_bg,
                                    theme::palette().fg_muted,
                                    None
                                ),
                            ]
                            .spacing(6)
                            .align_y(Alignment::Center)
                            .wrap(),
                            text(truncate(&src.location, 48))
                                .size(11)
                                .color(theme::palette().fg_muted),
                        ]
                        .spacing(2)
                        .width(Length::Fill),
                        button(text(if fetching { "Fetching..." } else { action_lbl }).size(11))
                            .padding([6, 12])
                            .style(theme::secondary_button)
                            .on_press_maybe((!fetching).then_some(action_msg)),
                        icon_btn(
                            icons::TRASH,
                            13.0,
                            theme::palette().danger_fg,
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
            text("Add Source").size(13).color(theme::palette().fg),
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
        column![
            text_input("Source ID (e.g. team-skills)", &app.new_source_id)
                .on_input(Message::NewSourceIdChanged)
                .padding([7, 10])
                .size(12)
                .width(Length::Fill)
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
            text("Git & Local Sources").size(20).color(theme::palette().fg),
            text("Manage local plugin directories, read-only upstream Git caches, and detached standalone skills.")
                .size(12)
                .color(theme::palette().fg_muted),
            container(
                column![
                    stacked_setting(
                        "Source cache directory",
                        "Upstream Git checkouts remain strictly read-only in Cockpit.",
                        row![
                            container(text(truncate(&cache_dir_lbl, 34)).size(10).color(theme::palette().fg_soft))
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
                        .align_y(Alignment::Center).wrap()
                        .into(),
                    ),
                    thin_divider(),
                    stacked_setting(
                        "Standalone skills",
                        "Pinned upstream and detached local skills saved outside projects.",
                        row![
                            pill(
                                format!("{} saved", app.standalone_skills.len()),
                                theme::palette().track_bg,
                                theme::palette().fg_muted,
                                None,
                            ),
                            container(text(truncate(&standalone_dir_lbl, 26)).size(10).color(theme::palette().fg_soft))
                                .padding([5, 8])
                                .style(theme::code_box_style),
                            button(text("Open Folder").size(11))
                                .padding([5, 10])
                                .style(theme::secondary_button)
                                .on_press(Message::OpenStandaloneSkillsFolder),
                        ]
                        .spacing(6)
                        .align_y(Alignment::Center).wrap()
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
                text("Local Source Quick Edit").size(12).color(theme::palette().fg_muted),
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

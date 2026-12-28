//! Global settings modal shell and General / Defaults / Permissions / Token Limits sections.

use crate::focus::button;
use iced::widget::{Space, column, container, row, scrollable, text, text_input};
use iced::{Alignment, Element, Length};
use pa_core::{InjectionMode, InjectionStrategy, PlatformTarget, SKILL_BODY_LINE_WARN_THRESHOLD};

use crate::controls::{
    compact_segmented_switcher, pill, segmented_switcher, selectable_mode_card, toggle_switch,
};
use crate::icons;
use crate::state::{Cockpit, Message, SETTINGS_SEARCH_ID, SettingsSection};
use crate::theme;

use super::modals::matching_settings_sections;
use super::settings_sections::{git_cache_settings_section, project_settings_section};
use super::shell::{icon_btn, nav_row, thin_divider, truncate};

pub(super) fn settings_modal<'a>(
    app: &'a Cockpit,
    active: SettingsSection,
) -> Element<'a, Message> {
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
        left_col = left_col.push(
            text("PREFERENCES")
                .size(10)
                .color(theme::palette().fg_subtle),
        );
        left_col = left_col.push(nav_btn(
            icons::SETTINGS,
            "General",
            SettingsSection::General,
        ));
    }

    if !matched.safety.is_empty() {
        any_match = true;
        left_col = left_col.push(
            text("INJECTION & SAFETY")
                .size(10)
                .color(theme::palette().fg_subtle),
        );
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
        left_col = left_col.push(text("SYSTEM").size(10).color(theme::palette().fg_subtle));
        left_col = left_col.push(nav_btn(
            icons::REFRESH_SHA,
            "Git & Cache",
            SettingsSection::GitCache,
        ));
    }

    if !matched.projects.is_empty() {
        any_match = true;
        left_col = left_col.push(text("PROJECTS").size(10).color(theme::palette().fg_subtle));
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
                .color(theme::palette().fg_subtle),
        );
    }

    left_col = left_col.push(Space::new().height(Length::Fill));
    left_col = left_col.push(
        text("pa-cockpit · MIT / Apache-2.0")
            .size(10)
            .color(theme::palette().fg_subtle),
    );

    let right_body: Element<'_, Message> = match active {
        SettingsSection::Project(idx) => project_settings_section(app, idx),
        SettingsSection::GitCache => git_cache_settings_section(app),
        SettingsSection::General => {
            let config_path_lbl = app
                .config_path
                .as_deref()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| String::from("In-memory (no XDG path)"));
            let enabled_sources = app.sources.iter().filter(|s| s.enabled).count();
            let shortcut_row = |keys: &'static str, desc: &'static str| -> Element<'_, Message> {
                row![
                    container(text(keys).size(10).color(theme::palette().fg_soft))
                        .padding([3, 7])
                        .style(theme::code_box_style),
                    text(desc).size(11).color(theme::palette().fg_muted),
                ]
                .spacing(10)
                .align_y(Alignment::Center)
                .into()
            };
            column![
                text("General").size(20).color(theme::palette().fg),
                text("Application metadata, persisted desktop configuration, and 3-pane workspace UI defaults.")
                    .size(12)
                    .color(theme::palette().fg_muted),
                container(
                    column![
                        setting_row(
                            "App version",
                            "Compiled pa-cockpit desktop release.",
                            text(env!("CARGO_PKG_VERSION"))
                                .size(12)
                                .color(theme::palette().fg_muted)
                                .into(),
                        ),
                        thin_divider(),
                        stacked_setting(
                            "Persisted config",
                            "XDG configuration file saved atomically on changes.",
                            row![
                                container(text(truncate(&config_path_lbl, 34)).size(11).color(theme::palette().fg_soft))
                                    .padding([5, 10])
                                    .style(theme::code_box_style),
                                button(text("Open Config Folder").size(11))
                                    .padding([5, 10])
                                    .style(theme::secondary_button)
                                    .on_press(Message::OpenConfigFolder),
                            ]
                            .spacing(8)
                            .align_y(Alignment::Center).wrap()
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
                            .color(theme::palette().fg_muted)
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
                            "Appearance",
                            "Switch between Dark and Light color palettes from tokens.json.",
                            segmented_switcher(vec![
                                (
                                    "Dark".into(),
                                    app.theme_mode == crate::config::AppTheme::Dark,
                                    Message::SetThemeMode(crate::config::AppTheme::Dark),
                                ),
                                (
                                    "Light".into(),
                                    app.theme_mode == crate::config::AppTheme::Light,
                                    Message::SetThemeMode(crate::config::AppTheme::Light),
                                ),
                            ]),
                        ),
                        thin_divider(),
                        setting_row(
                            "Collapse left sidebar",
                            "Hide the left navigation rail to maximize canvas width.",
                            toggle_switch(app.sidebar_collapsed, Message::ToggleSidebarDefault),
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
                    text("Keyboard Shortcuts").size(13).color(theme::palette().fg),
                    container(
                        column![
                            shortcut_row("Ctrl+B", "Toggle left sidebar"),
                            shortcut_row("Ctrl+Shift+B / Ctrl+\\", "Toggle right sidebar"),
                            shortcut_row("Ctrl+K / Ctrl+F", "Focus catalog or settings search"),
                            shortcut_row("Ctrl+S", "Save the current draft"),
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
            text("Defaults").size(20).color(theme::palette().fg),
            text("Configure default target platform, injection mode, and sync conflict behavior for projects.")
                .size(12)
                .color(theme::palette().fg_muted),
            container(
                column![
                    text("Default target platform").size(13).color(theme::palette().fg),
                    text("Used for new projects and as the fallback in Manage when global inventory is supported.")
                        .size(11)
                        .color(theme::palette().fg_muted),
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
                text("Default Injection Mode").size(13).color(theme::palette().fg),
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
                            .color(theme::palette().fg_subtle),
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
            text("Permissions & Tiers").size(20).color(theme::palette().fg),
            text("Control file-editing boundaries in the right sidebar and approval guardrails for executable components.")
                .size(12)
                .color(theme::palette().fg_muted),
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
                            .color(theme::palette().fg_subtle),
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
                text("Risk Tier Overview").size(13).color(theme::palette().fg),
                container(
                    column![
                        setting_row(
                            "Tier 0 · Declarative",
                            "Markdown skills, rules, and instructions with no executable code.",
                            pill("Auto-allowed", theme::palette().pill_local.0, theme::palette().pill_local.1, None),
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
                                theme::palette().pill_warn.0,
                                theme::palette().pill_warn.1,
                                None,
                            ),
                        ),
                        thin_divider(),
                        setting_row(
                            "Tier 2 · External Runtime",
                            "MCP servers and external tools that require explicit per-project opt-in.",
                            pill(
                                "Always Prompt",
                                theme::palette().pill_danger.0,
                                theme::palette().pill_danger.1,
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
                                .color(theme::palette().fg)
                                .width(Length::Fill),
                            pill(
                                format!(
                                    "{} / {} tok",
                                    live_budget.total_active_tokens, proj.budget_limit
                                ),
                                if live_budget.over_budget {
                                    theme::palette().pill_danger.0
                                } else {
                                    theme::palette().pill_team.0
                                },
                                if live_budget.over_budget {
                                    theme::palette().pill_danger.1
                                } else {
                                    theme::palette().pill_team.1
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
                        .color(theme::palette().fg_muted),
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
                        .color(theme::palette().fg_subtle),
                )
                .padding(14)
                .width(Length::Fill)
                .style(theme::grouped_card_style)
                .into()
            };

            column![
                text("Context Limits").size(20).color(theme::palette().fg),
                text("Tune pre-flight Estimated Context Cost thresholds and lazy-loaded reference accounting.")
                    .size(12)
                    .color(theme::palette().fg_muted),
                container(
                    column![
                        setting_row(
                            "Reference context limit",
                            crate::state::budget_hint(&app.budget_limit_input).unwrap_or("Used for pre-flight Estimated Context Cost progress bars and default new-project budget (minimum 500 tokens)."),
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
                    text("Built-in Analyzer Thresholds").size(13).color(theme::palette().fg),
                    container(
                        column![
                            setting_row(
                                "SKILL.md body split threshold",
                                "Triggers OversizedSkillBody warning recommending extraction into references/.",
                                pill(
                                    format!("{SKILL_BODY_LINE_WARN_THRESHOLD} lines"),
                                    theme::palette().pill_warn.0,
                                    theme::palette().pill_warn.1,
                                    None,
                                ),
                            ),
                            thin_divider(),
                            setting_row(
                                "Router skill consolidation threshold",
                                "Triggers RouterSkillCandidate warning when many skills are active simultaneously.",
                                pill(
                                    "8+ skills",
                                    theme::palette().pill_global.0,
                                    theme::palette().pill_global.1,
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
                    text("Live Active Project Summary").size(13).color(theme::palette().fg),
                    active_summary,
                ]
                .spacing(8),
            ]
            .spacing(16)
            .into()
        }
    };

    let mut right_panel = column![row![
        Space::new().width(Length::Fill),
        icon_btn(
            icons::CLOSE,
            16.0,
            theme::palette().fg_muted,
            Message::CloseOverlay,
            "Close settings (Esc)",
        ),
    ]];
    if active == SettingsSection::GitCache
        && let Some(message) = app.form_feedback.as_deref()
    {
        right_panel = right_panel.push(super::banners::form_feedback(message));
    }
    let right_panel = right_panel
        .push(
            scrollable(container(right_body).padding(iced::Padding::default().right(14)))
                .id("settings-body")
                .height(Length::Fill),
        )
        .spacing(6)
        .padding([20, 28]);

    let modal_w = (app.viewport_size.0 - 32.0).clamp(480.0, 920.0);
    let modal_h = (app.viewport_size.1 - 32.0).clamp(360.0, 640.0);
    let nav_w = (modal_w * 0.25).clamp(160.0, 228.0);
    container(
        row![
            container(
                scrollable(container(left_col).padding(iced::Padding::default().right(12)))
                    .id("settings-nav")
                    .height(Length::Fill)
            )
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

pub(super) fn setting_row<'a>(
    title: &'a str,
    desc: &'a str,
    control: Element<'a, Message>,
) -> Element<'a, Message> {
    container(
        row![
            column![
                text(title).size(13).color(theme::palette().fg),
                text(desc).size(11).color(theme::palette().fg_muted),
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

pub(super) fn stacked_setting<'a>(
    title: &'a str,
    desc: &'a str,
    control: Element<'a, Message>,
) -> Element<'a, Message> {
    container(
        column![
            text(title).size(13).color(theme::palette().fg),
            text(desc).size(11).color(theme::palette().fg_muted),
            control
        ]
        .spacing(6),
    )
    .padding([12, 16])
    .width(Length::Fill)
    .into()
}

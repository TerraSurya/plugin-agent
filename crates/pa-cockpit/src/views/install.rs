//! Scope selection and confirmation of plans produced by the native adapters.
use iced::widget::{Space, button, column, container, row, text, text_input};
use iced::{Alignment, Element, Font, Length};
use pa_adapters::plugins::{
    Support, capabilities,
    plan::{
        self, Status,
        lifecycle::{Operation, State},
    },
};
use pa_core::{
    InjectionMode::{LocalOverlay, TeamCommitted},
    PlatformTarget::{Antigravity, ClaudeCode, Codex},
};

use super::{catalog::plugins_header, shell::thin_divider};
use crate::{
    controls::{pill, segmented_switcher_maybe},
    state::{
        Cockpit, MainView, Message,
        install::{Action, Form, Intent, Review},
    },
    theme,
};

pub(super) fn view(app: &Cockpit) -> Element<'_, Message> {
    let form = &app.install;
    let hosts = if form.mode.is_some() {
        &[
            Codex,
            Antigravity,
            ClaudeCode,
            pa_core::PlatformTarget::OpenCode,
            pa_core::PlatformTarget::Cursor,
        ][..]
    } else {
        &[Codex, Antigravity, ClaudeCode][..]
    };
    let targets = segmented_switcher_maybe(
        hosts
            .iter()
            .map(|&host| {
                (
                    host.label().into(),
                    form.target == host,
                    (!form.busy).then_some(Message::Install(Action::Host(host))),
                )
            })
            .collect(),
    );
    let scopes = segmented_switcher_maybe(
        [
            ("Global Platform", None),
            ("Project", Some(TeamCommitted)),
            ("Local Overlay", Some(LocalOverlay)),
        ]
        .into_iter()
        .map(|(label, mode)| {
            (
                label.into(),
                form.mode == mode,
                (!form.busy).then_some(Message::Install(Action::Scope(mode))),
            )
        })
        .collect(),
    );
    let selector = row![
        column![
            text("Scope").size(12).color(theme::palette().fg_muted),
            scopes
        ]
        .spacing(6),
        column![
            text("Platform").size(12).color(theme::palette().fg_muted),
            targets
        ]
        .spacing(6)
    ]
    .spacing(24)
    .wrap();
    let mut page = column![
        plugins_header(MainView::InstallPreview),
        selector,
        thin_divider()
    ]
    .spacing(16);
    if let Some(mode) = form.mode {
        let hint = if mode == TeamCommitted {
            "Share staged components with your team through project files."
        } else {
            "Keep staged components local to this workspace with Git exclusions."
        };
        page = page.push(text(hint).size(14).color(theme::palette().fg_soft));
        let Some(project) = app.active_project() else {
            return page
                .push(text("Select a workspace in the sidebar or create a project.").size(14))
                .push(
                    button("New Project")
                        .on_press(Message::OpenCreateProject)
                        .style(theme::primary_button),
                )
                .into();
        };
        let mut body = column![
            text(&project.name).size(18),
            text(&project.primary_folder)
                .size(13)
                .color(theme::palette().fg_muted),
            text(format!(
                "{} staged  •  Current target: {}  •  {}",
                project.selected_ids.len(),
                project.target_platform.label(),
                if project.injection_mode == TeamCommitted {
                    "Project"
                } else {
                    "Local Overlay"
                }
            ))
            .size(14),
        ]
        .spacing(12);
        if let Some(key) = app.missing_selection(project) {
            body = body
                .push(
                    text(format!("Sync paused · Missing selection · {key}"))
                        .color(theme::palette().tier1_amber),
                )
                .push(
                    button("Review missing source")
                        .on_press(Message::ReviewProjectScope)
                        .style(theme::secondary_button),
                );
        } else {
            let hint = "Save the selected platform and scope in Cockpit. Review the diff before writing project files.";
            let options = row![
                button("Save & review sync")
                    .on_press(Message::ReviewProjectScope)
                    .style(theme::primary_button)
                    .padding([8, 14]),
                button("Browse catalog")
                    .on_press(Message::OpenPluginsCatalog)
                    .style(theme::secondary_button)
                    .padding([8, 14]),
            ]
            .spacing(10)
            .wrap();
            body = body
                .push(text(hint).size(13).color(theme::palette().fg_muted))
                .push(options);
        }
        return page
            .push(
                container(body)
                    .style(theme::grouped_card_style)
                    .padding(18)
                    .width(Length::Fill),
            )
            .into();
    }

    page = page.push(global_fields(form));
    if let Some(result) = &form.result {
        page = page.push(match result {
            Ok(review) => report(form, review),
            Err(reason) => problem(reason),
        });
    }
    if let Some(list) = &form.inventory {
        let mut entries =
            column![text(format!("Native registrations  ·  {}", list.installed.len())).size(16)]
                .spacing(10);
        for (i, entry) in list.installed.iter().enumerate() {
            let (bg, fg) = if entry.duplicate {
                theme::palette().pill_warn
            } else if entry.managed {
                theme::palette().pill_team
            } else {
                theme::palette().pill_local
            };
            let label = if entry.duplicate {
                "Duplicate"
            } else if entry.managed {
                "Managed"
            } else {
                "Unmanaged"
            };
            entries = entries.push(thin_divider()).push(
                row![
                    column![
                        text(&entry.plugin.id).size(14),
                        text(format!(
                            "{}  •  {}  •  {}",
                            entry.plugin.version.as_deref().unwrap_or("Unknown version"),
                            enabled(entry.enabled),
                            entry.scope.as_deref().unwrap_or("Scope not reported")
                        ))
                        .size(12)
                        .color(theme::palette().fg_muted)
                    ]
                    .spacing(4)
                    .width(Length::Fill),
                    pill(label, bg, fg, None),
                    button(text("Select").size(12))
                        .padding([6, 10])
                        .style(theme::secondary_button)
                        .on_press_maybe(
                            (!form.busy).then_some(Message::Install(Action::Select(i)))
                        )
                ]
                .spacing(12)
                .align_y(Alignment::Center),
            );
        }
        page = page.push(
            container(entries)
                .style(theme::grouped_card_style)
                .padding(16)
                .width(Length::Fill),
        );
    }
    page.into()
}

fn problem(reason: &str) -> Element<'_, Message> {
    let help = "Inspect registrations and resolve any conflicts. Preview the same operation to recover an interrupted change.";
    let body = column![
        text("Action paused")
            .size(16)
            .color(theme::palette().danger_fg),
        text(reason).size(14),
        text(help).size(13).color(theme::palette().fg_muted),
    ]
    .spacing(8);
    container(body)
        .padding(16)
        .width(Length::Fill)
        .style(theme::grouped_card_style)
        .into()
}

fn enabled(value: Option<bool>) -> &'static str {
    match value {
        Some(true) => "Enabled",
        Some(false) => "Disabled",
        None => "Unknown status",
    }
}

fn global_fields(form: &Form) -> Element<'_, Message> {
    let caps = capabilities(form.target);
    let mut intents = vec![Intent::Install, Intent::Adopt];
    for (op, support) in [
        (Operation::Enable, caps.enable),
        (Operation::Disable, caps.disable),
        (Operation::Update, caps.update),
        (Operation::Remove, caps.remove),
        (Operation::Rollback, caps.rollback),
    ] {
        if support == Support::Supported {
            intents.push(Intent::Manage(op))
        }
    }
    intents.push(Intent::Reconcile);
    let operations = row(intents.into_iter().map(|intent| {
        let selected = intent == form.intent;
        button(text(intent.label()).size(13).color(if selected {
            theme::palette().fg
        } else {
            theme::palette().fg_muted
        }))
        .style(theme::segmented_item_button(selected))
        .padding([6, 12])
        .on_press_maybe((!form.busy).then_some(Message::Install(Action::Intent(intent))))
        .into()
    }))
    .spacing(3)
    .wrap();
    let operations = container(operations)
        .padding(2)
        .style(theme::segmented_track_style);
    let mut body = column![
        row![
            text("User profile").size(18),
            Space::new().width(Length::Fill),
            button(text("List installed").size(13))
                .style(theme::secondary_button)
                .padding([7, 12])
                .on_press_maybe((!form.busy).then_some(Message::Install(Action::Refresh)))
        ]
        .align_y(Alignment::Center),
        text(match form.intent {
Intent::Adopt=>"Record ownership of one existing registration without changing its enabled state.",
Intent::Manage(Operation::Rollback)=>"Reverse the last supported change. Restoring a package requires the original source.",
Intent::Manage(_)=>"Use the recorded source for this user. Repeat the same preview to recover a pending change.",
Intent::Reconcile=>"Inspect the live profile and safely abort or clear a stuck pending/unverified receipt without running host commands.",
Intent::Install=>"Applies across projects for this user. Preview a change before confirming it.",
})
            .size(13)
            .color(theme::palette().fg_muted),
        operations,
    ]
    .spacing(12);
    let source_needed = !matches!(form.intent, Intent::Manage(_) | Intent::Reconcile);
    if form.target == ClaudeCode && form.intent == Intent::Install {
        body = body.push(segmented_switcher_maybe(vec![
            (
                "Registered marketplace".into(),
                !form.package,
                (!form.busy).then_some(Message::Install(Action::Package(false))),
            ),
            (
                "Local setup".into(),
                form.package,
                (!form.busy).then_some(Message::Install(Action::Package(true))),
            ),
        ]))
    }
    let input = |hint, value, action: fn(String) -> Action| {
        text_input(hint, value)
            .on_input_maybe((!form.busy).then_some(move |s| Message::Install(action(s))))
            .on_submit_maybe(form.ready().then_some(Message::Install(Action::Preview)))
            .size(14)
            .padding(10)
            .style(theme::plain_input)
    };
    let mut fields =
        row![input("Plugin ID", &form.plugin, Action::Plugin).width(Length::FillPortion(2))]
            .spacing(10)
            .align_y(Alignment::Center);
    if source_needed {
        let hint = if form.package {
            "Package directory"
        } else {
            "Marketplace name"
        };
        fields =
            fields.push(input(hint, &form.source, Action::Source).width(Length::FillPortion(3)));
    }
    fields = fields.push(
        button(text(if form.busy { "Working…" } else { "Preview" }).size(14))
            .padding([10, 16])
            .style(if form.ready() {
                theme::primary_button
            } else {
                theme::secondary_button
            })
            .on_press_maybe(form.ready().then_some(Message::Install(Action::Preview))),
    );
    container(body.push(fields))
        .padding(16)
        .width(Length::Fill)
        .style(theme::grouped_card_style)
        .into()
}

fn describe(state: &State) -> String {
    if state.enabled.is_none() {
        "Absent".into()
    } else {
        format!("{} · {}", state.version, enabled(state.enabled))
    }
}

fn report<'a>(form: &Form, review: &'a Review) -> Element<'a, Message> {
    let (label, profile, source, package, revision, summary, commands, notes) = match review {
        Review::Installation(p) => {
            let label = match p.action {
                plan::Action::RegisterMarketplace => "Register marketplace",
                plan::Action::AlreadyManaged => "Already managed",
                plan::Action::Recover => "Finish recovery",
                plan::Action::Install => "Install",
                plan::Action::Adopt => "Adopt",
            };
            let mut summary = p.version.clone().unwrap_or_default();
            if let Some(active) = p.previous_enabled {
                summary.push_str(&format!(" · {}", enabled(Some(active))));
            } else if form.verified && p.action == plan::Action::Install {
                summary.push_str(" · Enabled");
            }
            (
                label,
                &p.profile,
                &p.source,
                p.package.as_ref(),
                p.revision.as_deref(),
                summary,
                &p.commands,
                &p.permissions,
            )
        }
        Review::Change(p) => {
            let label = if p.pending && p.commands.is_empty() {
                "Finish recovery"
            } else {
                form.intent.label()
            };
            let summary = format!(
                "{}  →  {}",
                describe(&p.change.before),
                describe(&p.change.after)
            );
            (
                label,
                &p.profile,
                &p.source,
                Some(&p.package),
                Some(p.change.after.revision.as_str()),
                summary,
                &p.commands,
                &p.permissions,
            )
        }
        Review::Reconcile(p) => {
            let summary = format!("{:?}", p.resolution);
            (
                "Reconcile",
                &p.profile,
                &p.source,
                Some(&p.package),
                None,
                summary,
                const { &Vec::new() },
                &p.notes,
            )
        }
    };
    let blocked = matches!(review, Review::Installation(p) if p.status == Status::Blocked);
    let (badge, (bg, fg)) = if blocked {
        ("Blocked", theme::palette().pill_danger)
    } else if form.verified {
        ("Verified", theme::palette().pill_team)
    } else {
        ("Preview", theme::palette().pill_global)
    };
    let mut body = column![
        row![
            text(format!("{label} · {}", form.plugin)).size(17),
            Space::new().width(Length::Fill),
            pill(badge, bg, fg, None)
        ]
        .align_y(Alignment::Center),
        text(format!("{source}     {summary}"))
            .size(14)
            .color(theme::palette().fg_soft),
        text(format!("Profile    {}", profile.display())).size(13),
    ]
    .spacing(8);
    if let Review::Installation(p) = review {
        for reason in &p.conflicts {
            body = body.push(text(reason).size(14).color(theme::palette().danger_fg));
        }
        if form.verified && p.action == plan::Action::RegisterMarketplace {
            body = body
                .push(text("Marketplace registered. Preview installation separately.").size(14))
                .push(
                    button("Use this marketplace")
                        .on_press(Message::Install(Action::UseMarketplace))
                        .style(theme::secondary_button),
                );
        }
    }
    if let Some(path) = package {
        body = body.push(text(format!("Package    {}", path.display())).size(13));
    }
    if let Review::Change(change) = review
        && change.change.before.revision != change.change.after.revision
    {
        body = body.push(
            text(format!("Previous    {}", change.change.before.revision))
                .size(12)
                .font(Font::MONOSPACE)
                .color(theme::palette().fg_muted),
        );
    }
    if let Some(hash) = revision {
        body = body.push(
            text(hash)
                .size(12)
                .font(Font::MONOSPACE)
                .color(theme::palette().fg_muted),
        );
    }
    if !form.verified {
        for args in commands {
            body = body.push(
                container(
                    text(plan::command_line(args))
                        .font(Font::MONOSPACE)
                        .size(13),
                )
                .width(Length::Fill)
                .padding(10)
                .style(theme::code_box_style),
            );
        }
        for note in notes {
            body = body.push(text(note).size(13).color(theme::palette().fg_soft));
        }
        if let Some(token) = form.approval() {
            let confirmation = match label {
                "Finish recovery" => "Confirm recovery".to_owned(),
                "Register marketplace" => "Confirm registration".to_owned(),
                _ => format!("Confirm {}", label.to_ascii_lowercase()),
            };
            let remove = matches!(
                review,
                Review::Change(p) if p.change.after.enabled.is_none() && !p.commands.is_empty()
            );
            body = body.push(
                button(text(confirmation).size(14))
                    .padding([9, 16])
                    .style(if remove {
                        theme::danger_button
                    } else {
                        theme::primary_button
                    })
                    .on_press(Message::Install(Action::Apply(token))),
            );
        }
    }
    container(body)
        .padding(16)
        .width(Length::Fill)
        .style(theme::grouped_card_style)
        .into()
}

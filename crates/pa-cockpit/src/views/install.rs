//! Scope selection and confirmation of plans produced by the native adapters.
use crate::focus::button;
use iced::widget::{Space, column, container, row, text, text_input};
use iced::{Alignment, Element, Font, Length};
use pa_adapters::plugins::{
    Support, capabilities,
    plan::{
        self, Status,
        lifecycle::{Operation, ReconcileResolution, State},
    },
};
use pa_core::{
    InjectionMode::{LocalOverlay, TeamCommitted},
    PlatformTarget::{self, Antigravity, ClaudeCode, Codex, Cursor, OpenCode},
};

use super::{catalog::plugins_header, shell::thin_divider};
use crate::{
    controls::{pill, segmented_switcher_maybe},
    state::{
        Cockpit, MainView, Message,
        install::{Action, Form, Intent, Pending, Review},
    },
    theme,
};

fn hosts(form: &Form) -> impl Iterator<Item = PlatformTarget> {
    let project_scope = form.mode.is_some();
    [Codex, Antigravity, ClaudeCode, OpenCode, Cursor]
        .into_iter()
        .filter(move |&host| project_scope || capabilities(host).inventory == Support::Supported)
}

pub(super) fn view(app: &Cockpit) -> Element<'_, Message> {
    let form = &app.install;
    let targets = segmented_switcher_maybe(
        hosts(form)
            .map(|host| {
                (
                    host.label().into(),
                    form.target == host,
                    (form.pending.is_none()).then_some(Message::Install(Action::Host(host))),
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
                (form.pending.is_none()).then_some(Message::Install(Action::Scope(mode))),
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

    if capabilities(form.target).inventory != Support::Supported {
        return page.push(text("Global plugin inventory is unavailable for this platform. Choose Project or Local Overlay.")).into();
    }
    page = page.push(global_fields(form));
    if let Some(result) = &form.result {
        page = page.push(match result {
            Ok(review) => report(form, review),
            Err(reason) if !form.can_manage() => {
                text(reason).color(theme::palette().danger_fg).into()
            }
            Err(reason) => problem(reason),
        });
    }
    if let Some(list) = &form.inventory {
        let mut entries =
            column![text(inventory_heading(form, list.installed.len())).size(16)].spacing(10);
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
            let mut registration = row![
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
                pill(label, bg, fg, None)
            ];
            if form.can_manage() {
                registration = registration.push(
                    button(text("Select").size(12))
                        .padding([6, 10])
                        .style(theme::secondary_button)
                        .on_press_maybe(
                            (form.pending.is_none()).then_some(Message::Install(Action::Select(i))),
                        ),
                );
            }
            entries = entries
                .push(thin_divider())
                .push(registration.spacing(12).align_y(Alignment::Center));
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

fn inventory_heading(form: &Form, count: usize) -> String {
    match (form.can_manage(), count) {
        (false, 0) => "No package declarations found".into(),
        (false, _) => format!("Configured packages  ·  {count}"),
        (true, 0) => "No registered plugins found".into(),
        (true, _) => format!("Native registrations  ·  {count}"),
    }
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
    let header = row![
        text(if form.can_manage() {
            "User profile"
        } else {
            "Read-only inventory"
        })
        .size(18),
        Space::new().width(Length::Fill),
        button(
            text(if form.pending == Some(Pending::List) {
                "Listing…"
            } else {
                "List installed"
            })
            .size(13)
        )
        .style(theme::secondary_button)
        .padding([7, 12])
        .on_press_maybe(form.can_list().then_some(Message::Install(Action::Refresh)))
    ]
    .align_y(Alignment::Center);
    if !form.can_manage() {
        let hint = "Shows packages declared for the user and the launch directory. Check load status and make changes in OpenCode.";
        return container(
            column![header, text(hint).size(13).color(theme::palette().fg_soft)].spacing(12),
        )
        .padding(16)
        .width(Length::Fill)
        .style(theme::grouped_card_style)
        .into();
    }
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
        button(text(intent.label()).size(13))
            .style(theme::segmented_item_button(selected))
            .padding([6, 12])
            .on_press_maybe(
                (form.pending.is_none()).then_some(Message::Install(Action::Intent(intent))),
            )
            .into()
    }))
    .spacing(3)
    .wrap();
    let operations = container(operations)
        .padding(2)
        .style(theme::segmented_track_style);
    let mut body = column![
        header,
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
                (form.pending.is_none()).then_some(Message::Install(Action::Package(false))),
            ),
            (
                "Local setup".into(),
                form.package,
                (form.pending.is_none()).then_some(Message::Install(Action::Package(true))),
            ),
        ]))
    }
    let input = |hint, value, action: fn(String) -> Action| {
        text_input(hint, value)
            .on_input_maybe(
                (form.pending.is_none()).then_some(move |s| Message::Install(action(s))),
            )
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
        button(
            text(match form.pending {
                Some(Pending::Preview) => "Previewing…",
                Some(Pending::Apply) => "Applying…",
                _ => "Preview",
            })
            .size(14),
        )
        .padding([10, 16])
        .style(theme::primary_button)
        .on_press_maybe(form.ready().then_some(Message::Install(Action::Preview))),
    );
    body = body.push(fields);
    if form.pending.is_none() && !form.ready() {
        let hint = if form.plugin.trim().is_empty() {
            "Enter a plugin ID to preview this operation."
        } else if form.package {
            "Enter a package directory to preview this operation."
        } else {
            "Enter a marketplace name to preview this operation."
        };
        body = body.push(text(hint).size(12).color(theme::palette().fg_muted));
    }
    container(body)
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

fn resolution_label(resolution: ReconcileResolution) -> &'static str {
    match resolution {
        ReconcileResolution::AdoptObserved => "Record the observed change",
        ReconcileResolution::AbortPending => "Cancel the pending change",
        ReconcileResolution::ClearUnverified => "Remove the unverified receipt",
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
            let summary = resolution_label(p.resolution).to_owned();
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inventory_matches_the_visible_host_and_scope() {
        let mut form = Form {
            target: OpenCode,
            ..Form::new(Codex)
        };
        assert_eq!(
            hosts(&form).any(|host| host == OpenCode),
            cfg!(target_os = "linux")
        );
        assert!(!hosts(&form).any(|host| host == Cursor));
        assert_eq!(inventory_heading(&form, 0), "No package declarations found");
        assert_eq!(inventory_heading(&form, 2), "Configured packages  ·  2");
        form.mode = Some(TeamCommitted);
        assert!(hosts(&form).any(|host| host == Cursor));
        assert!(hosts(&form).any(|host| host == OpenCode));
    }

    #[test]
    fn review_describes_the_recovery_action() {
        assert_eq!(
            resolution_label(ReconcileResolution::ClearUnverified),
            "Remove the unverified receipt"
        );
        assert_eq!(
            resolution_label(ReconcileResolution::AdoptObserved),
            "Record the observed change"
        );
        assert_eq!(
            resolution_label(ReconcileResolution::AbortPending),
            "Cancel the pending change"
        );
    }
}

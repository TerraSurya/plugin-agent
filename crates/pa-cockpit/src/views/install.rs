use iced::widget::{button, column, container, row, text, text_input};
use iced::{Alignment, Element, Font, Length};
use pa_adapters::plugins::plan::{Plan, Status};
use pa_core::PlatformTarget::{Antigravity, ClaudeCode, Codex};

use super::catalog::plugins_header;
use crate::{
    controls::segmented_switcher,
    state::{
        MainView, Message,
        install::{Action, Form},
    },
    theme,
};

pub(super) fn view(form: &Form) -> Element<'_, Message> {
    let targets = segmented_switcher(
        [Codex, Antigravity, ClaudeCode]
            .into_iter()
            .map(|t| {
                (
                    t.label().to_owned(),
                    form.target == t,
                    Message::Install(Action::Host(t)),
                )
            })
            .collect(),
    );
    let mut fields = column![
        row![text("Platform").size(14), targets]
            .align_y(Alignment::Center)
            .spacing(16),
    ]
    .spacing(14);
    if form.target == ClaudeCode {
        fields = fields.push(segmented_switcher(vec![
            (
                "Registered marketplace".into(),
                !form.package,
                Message::Install(Action::Package(false)),
            ),
            (
                "Local setup".into(),
                form.package,
                Message::Install(Action::Package(true)),
            ),
        ]));
    }
    let source = if form.package {
        "Package directory"
    } else {
        "Marketplace name"
    };
    let input = |hint, value, action: fn(String) -> Action| {
        text_input(hint, value)
            .on_input_maybe((!form.busy).then_some(move |s| Message::Install(action(s))))
            .on_submit_maybe(form.ready().then_some(Message::Install(Action::Preview)))
            .size(14)
            .padding(10)
            .style(theme::plain_input)
    };
    fields = fields.push(
        row![
            input("Plugin ID", &form.plugin, Action::Plugin).width(Length::FillPortion(2)),
            input(source, &form.source, Action::Source).width(Length::FillPortion(3)),
            button(text(if form.busy { "Checking…" } else { "Preview" }).size(14))
                .padding([10, 16])
                .style(if form.ready() {
                    theme::primary_button
                } else {
                    theme::secondary_button
                })
                .on_press_maybe(form.ready().then_some(Message::Install(Action::Preview))),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    );
    let mut content = column![
        plugins_header(MainView::InstallPreview),
        column![
            text("Global Platform").size(20),
            text("Preview for your user profile across projects. No changes will be applied.")
                .size(14)
                .color(theme::FG_MUTED)
        ]
        .spacing(6),
        container(fields)
            .padding(16)
            .width(Length::Fill)
            .style(theme::grouped_card_style),
    ]
    .spacing(18);
    if let Some(result) = &form.result {
        content = match result {
            Ok(plan) => content.push(report(plan)),
            Err(reason) => content.push(text(reason).color(theme::DANGER_FG)),
        };
    }
    content.into()
}

fn report(plan: &Plan) -> Element<'_, Message> {
    let (title, color) = match plan.status {
        Status::Blocked => ("Blocked", theme::DANGER_FG),
        Status::MarketplaceApprovalRequired => {
            ("Marketplace approval required", theme::TIER1_AMBER)
        }
        Status::Preview => ("Installation preview", theme::LINK_BLUE),
    };
    let mut body = column![
        text(title).size(18).color(color),
        text(format!(
            "Plugin    {}      •      Source    {}      •      Version    {}",
            plan.id,
            plan.source,
            plan.version.as_deref().unwrap_or("unknown version")
        ))
        .size(15),
        text(format!("Profile    {}", plan.profile.display())).size(13),
    ]
    .spacing(8);
    if let Some(path) = &plan.package {
        body = body.push(text(format!("Package    {}", path.display())).size(13));
    }
    if let Some(rev) = &plan.revision {
        body = body.push(
            text(rev)
                .size(12)
                .font(Font::MONOSPACE)
                .color(theme::FG_MUTED),
        );
    }
    for reason in &plan.conflicts {
        body = body.push(text(reason).size(14).color(theme::DANGER_FG));
    }
    for line in plan.command_lines() {
        body = body.push(
            container(text(line).font(Font::MONOSPACE).size(13))
                .width(Length::Fill)
                .padding(12)
                .style(theme::code_box_style),
        );
    }
    for notice in &plan.permissions {
        body = body.push(text(notice).size(13).color(theme::FG_SOFT));
    }
    container(body)
        .padding(16)
        .width(Length::Fill)
        .style(theme::grouped_card_style)
        .into()
}

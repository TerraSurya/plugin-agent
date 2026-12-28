//! Shared dependency-recommendation and cross-source collision banners.

use crate::focus::button;
use iced::widget::{Space, column, container, row, text};
use iced::{Alignment, Element, Length};

use crate::controls::pill;
use crate::state::Message;
use crate::theme;

pub(super) fn dependency_recommendation_banner(
    rec: &crate::state::DependencyRecommendation,
) -> Element<'_, Message> {
    let dep_list = rec
        .missing_deps
        .iter()
        .map(|(_, id, tok)| format!("{id} (~{tok} tok)"))
        .collect::<Vec<_>>()
        .join(", ");
    let budget_note = if rec.over_budget {
        format!(
            "OVER BUDGET: {} / {} tok",
            rec.projected_total_tokens, rec.budget_limit
        )
    } else {
        format!(
            "Projected: {} / {} tok",
            rec.projected_total_tokens, rec.budget_limit
        )
    };
    let mut actions = row![
        button(text("Stage Dependencies").size(11))
            .padding([5, 10])
            .style(theme::primary_button)
            .on_press(Message::StageRecommendedDependencies),
        button(text("Dismiss").size(11).color(theme::palette().fg_muted))
            .padding([5, 10])
            .style(theme::ghost_button)
            .on_press(Message::DismissDependencyRecommendations),
    ]
    .spacing(8);
    if rec.over_budget {
        actions = actions.push(pill(
            "Over Budget",
            theme::palette().pill_danger.0,
            theme::palette().pill_danger.1,
            None,
        ));
    }
    container(
        column![
            row![
                text(format!("Recommended dependencies for '{}'", rec.root_id))
                    .size(13)
                    .color(theme::palette().fg),
                Space::new().width(Length::Fill),
                text(format!("+~{} tok · {budget_note}", rec.incremental_tokens))
                    .size(11)
                    .color(if rec.over_budget {
                        theme::palette().tier2_red
                    } else {
                        theme::palette().fg_muted
                    }),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            text(dep_list).size(11).color(theme::palette().fg_soft),
            actions,
        ]
        .spacing(8),
    )
    .padding([10, 14])
    .width(Length::Fill)
    .style(theme::grouped_card_style)
    .into()
}

pub(super) fn cross_source_collision_banner(
    collisions: &[pa_core::CrossSourceSlugCollision],
    namespacing_enabled: bool,
) -> Element<'static, Message> {
    let mut lines = column![].spacing(4);
    for col in collisions {
        let map_hint = col
            .namespaced_slugs
            .iter()
            .map(|(src, ns)| format!("{src} → {ns}"))
            .collect::<Vec<_>>()
            .join(", ");
        lines = lines.push(
            text(format!("• {} ({map_hint})", col.message))
                .size(11)
                .color(theme::palette().fg_soft),
        );
    }
    let btn_label = if namespacing_enabled {
        "Using Source-ID Prefix (Click to Block)"
    } else {
        "Prefix Collisions with Source ID"
    };
    container(
        column![
            row![
                pill(
                    if namespacing_enabled {
                        "NAMESPACED"
                    } else {
                        "COLLISION"
                    },
                    if namespacing_enabled {
                        theme::palette().pill_global.0
                    } else {
                        theme::palette().pill_danger.0
                    },
                    if namespacing_enabled {
                        theme::palette().pill_global.1
                    } else {
                        theme::palette().pill_danger.1
                    },
                    None,
                ),
                text(format!(
                    "{} cross-source slug collision(s)",
                    collisions.len()
                ))
                .size(13)
                .color(theme::palette().fg),
                Space::new().width(Length::Fill),
                button(text(btn_label).size(11))
                    .padding([5, 10])
                    .style(if namespacing_enabled {
                        theme::secondary_button
                    } else {
                        theme::primary_button
                    })
                    .on_press(Message::ToggleNamespaceCollidingSlugs),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            lines,
        ]
        .spacing(8),
    )
    .padding([10, 14])
    .width(Length::Fill)
    .style(theme::grouped_card_style)
    .into()
}

pub(super) fn form_feedback(message: &str) -> Element<'_, Message> {
    container(text(message).size(12).color(theme::palette().fg))
        .padding([8, 12])
        .width(Length::Fill)
        .style(theme::warn_banner_style(8.0))
        .into()
}

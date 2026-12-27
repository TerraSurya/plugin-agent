//! Reusable Antigravity-aligned v2.1 UI controls (Code Connect -> `plugin-agent.figcraft`).

use iced::widget::{Space, button, column, container, row, text, tooltip};
use iced::{Alignment, Color, Element, Length};

use crate::icons;
use crate::theme;

pub fn pill<'a, M: 'a>(
    label: impl Into<String>,
    bg: Color,
    fg: Color,
    border: Option<Color>,
) -> Element<'a, M> {
    container(text(label.into()).size(10).color(fg))
        .padding([2, 6])
        .style(theme::pill_style(bg, fg, border))
        .into()
}

pub fn source_tile<'a, M: 'a>(
    code: &'static str,
    bg: Color,
    fg: Color,
    size: f32,
) -> Element<'a, M> {
    container(text(code).size(if size >= 34.0 { 11 } else { 9 }).color(fg))
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .center_x(Length::Fixed(size))
        .center_y(Length::Fixed(size))
        .style(theme::tile_style(bg))
        .into()
}

pub fn toggle_switch<'a, M: Clone + 'a>(enabled: bool, on_toggle: M) -> Element<'a, M> {
    let track_bg = if enabled {
        theme::palette().control_active
    } else {
        theme::palette().switch_off
    };
    let thumb = container(Space::new())
        .width(Length::Fixed(14.0))
        .height(Length::Fixed(14.0))
        .style(theme::bar_seg_style(Color::WHITE, true));

    let inner = if enabled {
        row![Space::new().width(Length::Fill), thumb]
    } else {
        row![thumb, Space::new().width(Length::Fill)]
    };

    button(
        container(inner.align_y(Alignment::Center))
            .width(Length::Fixed(34.0))
            .height(Length::Fixed(20.0))
            .padding(3)
            .style(theme::bar_seg_style(track_bg, true)),
    )
    .padding(0)
    .style(theme::ghost_button)
    .on_press(on_toggle)
    .into()
}

pub fn segmented_switcher<'a, M: Clone + 'a>(items: Vec<(String, bool, M)>) -> Element<'a, M> {
    segmented_switcher_maybe(
        items
            .into_iter()
            .map(|(label, active, msg)| (label, active, Some(msg)))
            .collect(),
    )
}

pub fn segmented_switcher_maybe<'a, M: Clone + 'a>(
    items: Vec<(String, bool, Option<M>)>,
) -> Element<'a, M> {
    let mut r = row![].spacing(2).align_y(Alignment::Center);
    for (label, active, msg) in items {
        r = r.push(
            button(text(label).size(12).color(if active {
                theme::palette().fg
            } else {
                theme::palette().fg_muted
            }))
            .padding([5, 12])
            .style(theme::segmented_item_button(active))
            .on_press_maybe(msg),
        );
    }
    container(r)
        .padding(2)
        .style(theme::segmented_track_style)
        .into()
}

pub fn compact_segmented_switcher<'a, M: Clone + 'a>(
    items: Vec<(String, bool, M)>,
) -> Element<'a, M> {
    let mut r = row![].spacing(2).align_y(Alignment::Center);
    for (label, active, msg) in items {
        r = r.push(
            button(text(label).size(10).color(if active {
                theme::palette().fg
            } else {
                theme::palette().fg_muted
            }))
            .padding([4, 6])
            .style(theme::segmented_item_button(active))
            .on_press(msg),
        );
    }
    container(r)
        .padding(2)
        .style(theme::segmented_track_style)
        .into()
}

pub fn selectable_mode_card<'a, M: Clone + 'a>(
    icon_bytes: &'static [u8],
    title: &'a str,
    desc: &'a str,
    selected: bool,
    on_press: M,
) -> Element<'a, M> {
    let ic_color = if selected {
        theme::palette().control_active
    } else {
        theme::palette().fg_muted
    };
    button(
        column![
            icons::icon(icon_bytes, 16.0, ic_color),
            text(title).size(13).color(theme::palette().fg),
            text(desc).size(11).color(theme::palette().fg_muted),
        ]
        .spacing(6),
    )
    .padding(14)
    .width(Length::FillPortion(1))
    .style(theme::mode_card_button(selected))
    .on_press(on_press)
    .into()
}

pub fn progress_bar<'a, M: 'a>(ratio: f32, color: Color) -> Element<'a, M> {
    let clamped = ratio.clamp(0.0, 1.0);
    let fill_portion = (clamped * 1000.0).round() as u16;
    let rest_portion = 1000u16.saturating_sub(fill_portion);

    let mut r = row![].height(Length::Fixed(6.0));
    if fill_portion > 0 {
        r = r.push(
            container(Space::new())
                .width(Length::FillPortion(fill_portion.max(12)))
                .height(Length::Fixed(6.0))
                .style(theme::bar_seg_style(color, true)),
        );
    }
    if rest_portion > 0 {
        r = r.push(Space::new().width(Length::FillPortion(rest_portion)));
    }
    container(r)
        .width(Length::Fill)
        .height(Length::Fixed(6.0))
        .style(theme::bar_track_style)
        .into()
}

/// Multi-segment stacked bar matching Antigravity's `Other Customizations` bar
/// (`Skills` green + `MCP Tools` purple + `Hooks & Commands` amber).
pub fn stacked_progress_bar<'a, M: 'a>(segments: &[(f32, Color)]) -> Element<'a, M> {
    let mut r = row![].spacing(1).height(Length::Fixed(6.0));
    let mut used = 0u16;
    for &(ratio, color) in segments {
        if ratio <= 0.0 {
            continue;
        }
        let portion = ((ratio.clamp(0.0, 1.0)) * 1000.0).round() as u16;
        let p = portion.max(10).min(1000u16.saturating_sub(used));
        if p == 0 {
            break;
        }
        used = used.saturating_add(p);
        r = r.push(
            container(Space::new())
                .width(Length::FillPortion(p))
                .height(Length::Fixed(6.0))
                .style(theme::bar_seg_style(color, false)),
        );
    }
    let rest = 1000u16.saturating_sub(used);
    if rest > 0 {
        r = r.push(Space::new().width(Length::FillPortion(rest)));
    }
    container(r)
        .width(Length::Fill)
        .height(Length::Fixed(6.0))
        .style(theme::bar_track_style)
        .into()
}

pub fn dot_label<'a, M: 'a>(color: Color, label: impl Into<String>) -> Element<'a, M> {
    row![
        container(Space::new())
            .width(Length::Fixed(7.0))
            .height(Length::Fixed(7.0))
            .style(theme::bar_seg_style(color, true)),
        text(label.into()).size(12).color(theme::palette().fg_muted),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .into()
}

pub fn with_tooltip<'a, M: 'a>(
    content: impl Into<Element<'a, M>>,
    tip: impl Into<String>,
    position: tooltip::Position,
) -> Element<'a, M> {
    let tip_text = tip.into();
    if tip_text.is_empty() {
        return content.into();
    }
    tooltip(
        content,
        container(text(tip_text).size(11).color(theme::palette().fg_soft))
            .padding([5, 8])
            .style(theme::popover_style),
        position,
    )
    .gap(6)
    .delay(std::time::Duration::from_millis(300))
    .into()
}

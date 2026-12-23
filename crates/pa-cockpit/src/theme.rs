//! Monochrome `dwlux`-aligned design tokens synced with `docs/design/tokens.json`.

use iced::widget::{button, container, text_input};
use iced::{Background, Border, Color, Theme};

pub const BG: Color = Color::from_rgb(0.039, 0.039, 0.043); // #0A0A0B
pub const SURFACE: Color = Color::from_rgb(0.067, 0.067, 0.075); // #111113
pub const SURFACE_ELEVATED: Color = Color::from_rgb(0.094, 0.094, 0.106); // #18181B
pub const SURFACE_HOVER: Color = Color::from_rgb(0.133, 0.133, 0.149); // #222226
pub const BORDER: Color = Color::from_rgb(0.153, 0.153, 0.165); // #27272A
pub const BORDER_STRONG: Color = Color::from_rgb(0.247, 0.247, 0.275); // #3F3F46
pub const FG: Color = Color::from_rgb(0.957, 0.957, 0.961); // #F4F4F5
pub const FG_MUTED: Color = Color::from_rgb(0.631, 0.631, 0.667); // #A1A1AA
pub const FG_SUBTLE: Color = Color::from_rgb(0.443, 0.443, 0.478); // #71717A
pub const ACCENT: Color = Color::from_rgb(0.957, 0.957, 0.961); // #F4F4F5
pub const ACCENT_FG: Color = Color::from_rgb(0.039, 0.039, 0.043); // #0A0A0B

// Functional-only semantic accents (Risk Tier 1/2, Conflict, Over-Budget).
pub const TIER1_AMBER: Color = Color::from_rgb(0.961, 0.620, 0.043); // #F59E0B
pub const TIER2_RED: Color = Color::from_rgb(0.937, 0.267, 0.267); // #EF4444

pub fn app_bg(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(BG)),
        text_color: Some(FG),
        ..Default::default()
    }
}

pub fn sidebar_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(SURFACE)),
        text_color: Some(FG),
        border: Border {
            color: BORDER,
            width: 1.0,
            radius: 0.0.into(),
        },
        ..Default::default()
    }
}

pub fn card_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(SURFACE)),
        text_color: Some(FG),
        border: Border {
            color: BORDER,
            width: 1.0,
            radius: 6.0.into(),
        },
        ..Default::default()
    }
}

pub fn elevated_card_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(SURFACE_ELEVATED)),
        text_color: Some(FG),
        border: Border {
            color: BORDER_STRONG,
            width: 1.0,
            radius: 6.0.into(),
        },
        ..Default::default()
    }
}

pub fn badge_style(border_color: Color) -> impl Fn(&Theme) -> container::Style {
    move |_theme| container::Style {
        background: Some(Background::Color(SURFACE_ELEVATED)),
        text_color: Some(border_color),
        border: Border {
            color: border_color,
            width: 1.0,
            radius: 4.0.into(),
        },
        ..Default::default()
    }
}

pub fn primary_button(_theme: &Theme, status: button::Status) -> button::Style {
    let bg = match status {
        button::Status::Hovered => Color::from_rgb(0.85, 0.85, 0.87),
        button::Status::Pressed => Color::from_rgb(0.75, 0.75, 0.78),
        _ => ACCENT,
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: ACCENT_FG,
        border: Border {
            color: ACCENT,
            width: 1.0,
            radius: 6.0.into(),
        },
        ..Default::default()
    }
}

pub fn secondary_button(_theme: &Theme, status: button::Status) -> button::Style {
    let bg = match status {
        button::Status::Hovered | button::Status::Pressed => SURFACE_HOVER,
        _ => SURFACE_ELEVATED,
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: FG,
        border: Border {
            color: BORDER_STRONG,
            width: 1.0,
            radius: 6.0.into(),
        },
        ..Default::default()
    }
}

pub fn nav_button(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let bg = if active {
            SURFACE_ELEVATED
        } else if matches!(status, button::Status::Hovered | button::Status::Pressed) {
            SURFACE_HOVER
        } else {
            SURFACE
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: if active { FG } else { FG_MUTED },
            border: Border {
                color: if active {
                    BORDER_STRONG
                } else {
                    Color::TRANSPARENT
                },
                width: 1.0,
                radius: 6.0.into(),
            },
            ..Default::default()
        }
    }
}

pub fn monochrome_input(_theme: &Theme, status: text_input::Status) -> text_input::Style {
    let border_color = match status {
        text_input::Status::Focused { .. } => BORDER_STRONG,
        _ => BORDER,
    };
    text_input::Style {
        background: Background::Color(SURFACE_ELEVATED),
        border: Border {
            color: border_color,
            width: 1.0,
            radius: 6.0.into(),
        },
        icon: FG_SUBTLE,
        placeholder: FG_SUBTLE,
        value: FG,
        selection: SURFACE_HOVER,
    }
}

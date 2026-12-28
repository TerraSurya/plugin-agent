//! Dual-mode design tokens synced with `docs/design/tokens.json` (`mode1` Dark / `mode2` Light).

#[cfg(not(test))]
use std::sync::atomic::{AtomicBool, Ordering};

use iced::widget::{button, container, text_editor, text_input};
use iced::{Background, Border, Color, Theme};

use crate::config::AppTheme;

#[cfg(not(test))]
static LIGHT_MODE: AtomicBool = AtomicBool::new(false);

// Parallel tests boot independent Cockpit sessions with different preferences.
#[cfg(test)]
thread_local! {
    static LIGHT_MODE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub fn set_theme(mode: AppTheme) {
    #[cfg(not(test))]
    LIGHT_MODE.store(mode == AppTheme::Light, Ordering::Relaxed);
    #[cfg(test)]
    LIGHT_MODE.set(mode == AppTheme::Light);
}

pub fn is_light_mode() -> bool {
    #[cfg(not(test))]
    {
        LIGHT_MODE.load(Ordering::Relaxed)
    }
    #[cfg(test)]
    LIGHT_MODE.get()
}

#[derive(Debug, Clone, Copy)]
pub struct Palette {
    // Core surfaces
    pub chrome: Color,
    pub canvas: Color,
    pub drawer: Color,
    pub card: Color,
    pub code_bg: Color,
    pub elevated: Color,
    pub popover_bg: Color,
    pub active: Color,
    pub footer_btn: Color,
    pub modal_add_btn: Color,
    pub modal_add_hover: Color,
    pub modal_add_border: Color,
    pub outlined_cta_border: Color,
    pub segmented_hover: Color,
    pub track_bg: Color,
    pub switch_off: Color,
    pub switch_thumb: Color,

    // Borders
    pub border_subtle: Color,
    pub border: Color,
    pub border_strong: Color,
    pub popover_border: Color,

    // Text
    pub fg: Color,
    pub fg_soft: Color,
    pub fg_muted: Color,
    pub fg_subtle: Color,
    pub disabled_text: Color,

    // Interactive accents
    pub accent_primary: Color,
    pub accent_primary_fg: Color,
    pub accent_primary_hover: Color,
    pub accent_primary_press: Color,
    pub control_active: Color,
    pub mode_selected_bg: Color,
    pub link_blue: Color,

    // Category accents
    pub cat_rules: Color,
    pub cat_skills: Color,
    pub cat_mcp: Color,
    pub cat_hooks: Color,

    // Safety & diff accents
    pub tier1_amber: Color,
    pub tier2_red: Color,
    pub danger_fg: Color,
    pub danger_bg: Color,
    pub danger_hover: Color,
    pub warn_bg: Color,

    // Tinted pill pairs (bg, fg)
    pub pill_global: (Color, Color),
    pub pill_plugin: (Color, Color),
    pub pill_team: (Color, Color),
    pub pill_local: (Color, Color),
    pub pill_warn: (Color, Color),
    pub pill_danger: (Color, Color),

    pub backdrop: Color,
}

pub const DARK: Palette = Palette {
    chrome: Color::from_rgb(0.067, 0.071, 0.078),  // #111214
    canvas: Color::from_rgb(0.0, 0.0, 0.0),        // #000000
    drawer: Color::from_rgb(0.039, 0.043, 0.055),  // #0A0B0E
    card: Color::from_rgb(0.031, 0.035, 0.043),    // #08090B
    code_bg: Color::from_rgb(0.020, 0.024, 0.031), // #050608
    elevated: Color::from_rgb(0.078, 0.082, 0.098), // #141519
    popover_bg: Color::from_rgb(0.094, 0.098, 0.110), // #18191C
    active: Color::from_rgb(0.141, 0.149, 0.165),  // #24262A
    footer_btn: Color::from_rgb(0.106, 0.114, 0.129), // #1B1D21
    modal_add_btn: Color::from_rgb(0.157, 0.165, 0.184), // #282A2F
    modal_add_hover: Color::from_rgb(0.20, 0.21, 0.24),
    modal_add_border: Color::from_rgb(0.204, 0.216, 0.243), // #34373E
    outlined_cta_border: Color::from_rgb(0.165, 0.173, 0.188), // #2A2C30
    segmented_hover: Color::from_rgb(0.10, 0.11, 0.125),
    track_bg: Color::from_rgb(0.118, 0.125, 0.145), // #1E2025
    switch_off: Color::from_rgb(0.165, 0.173, 0.196), // #2A2C32
    switch_thumb: Color::WHITE,

    border_subtle: Color::from_rgb(0.110, 0.118, 0.133), // #1C1E22
    border: Color::from_rgb(0.149, 0.157, 0.180),        // #26282E
    border_strong: Color::from_rgb(0.227, 0.239, 0.271), // #3A3D45
    popover_border: Color::from_rgb(0.180, 0.188, 0.212), // #2E3036

    fg: Color::from_rgb(0.957, 0.957, 0.961),      // #F4F4F5
    fg_soft: Color::from_rgb(0.831, 0.831, 0.847), // #D4D4D8
    fg_muted: Color::from_rgb(0.612, 0.639, 0.686), // #9CA3AF
    fg_subtle: Color::from_rgb8(164, 173, 188),    // #A4ADBC
    disabled_text: Color::from_rgb8(156, 163, 175), // #9CA3AF

    accent_primary: Color::from_rgb(0.957, 0.957, 0.961), // #F4F4F5
    accent_primary_fg: Color::from_rgb(0.0, 0.0, 0.0),    // #000000
    accent_primary_hover: Color::from_rgb(0.86, 0.86, 0.88),
    accent_primary_press: Color::from_rgb(0.76, 0.76, 0.79),
    control_active: Color::from_rgb(0.231, 0.510, 0.965), // #3B82F6
    mode_selected_bg: Color::from_rgb(0.039, 0.071, 0.125), // #0A1220
    link_blue: Color::from_rgb(0.475, 0.722, 1.0),        // #79B8FF

    cat_rules: Color::from_rgb(0.306, 0.549, 1.0), // #4E8CFF
    cat_skills: Color::from_rgb(0.247, 0.725, 0.314), // #3FB950
    cat_mcp: Color::from_rgb(0.639, 0.443, 0.969), // #A371F7
    cat_hooks: Color::from_rgb(0.961, 0.620, 0.043), // #F59E0B

    tier1_amber: Color::from_rgb(0.961, 0.620, 0.043), // #F59E0B
    tier2_red: Color::from_rgb(0.937, 0.267, 0.267),   // #EF4444
    danger_fg: Color::from_rgb(0.988, 0.647, 0.647),   // #FCA5A5
    danger_bg: Color::from_rgb(0.165, 0.071, 0.082),   // #2A1215
    danger_hover: Color::from_rgb(0.25, 0.09, 0.10),
    warn_bg: Color::from_rgb(0.118, 0.086, 0.043), // #1E160B

    pill_global: (
        Color::from_rgb(0.090, 0.129, 0.188),
        Color::from_rgb(0.475, 0.722, 1.0),
    ),
    pill_plugin: (
        Color::from_rgb(0.141, 0.098, 0.204),
        Color::from_rgb(0.769, 0.631, 1.0),
    ),
    pill_team: (
        Color::from_rgb(0.082, 0.141, 0.098),
        Color::from_rgb(0.431, 0.906, 0.627),
    ),
    pill_local: (
        Color::from_rgb(0.118, 0.125, 0.145),
        Color::from_rgb(0.831, 0.831, 0.847),
    ),
    pill_warn: (
        Color::from_rgb(0.165, 0.122, 0.071),
        Color::from_rgb(0.961, 0.620, 0.043),
    ),
    pill_danger: (
        Color::from_rgb(0.165, 0.071, 0.082),
        Color::from_rgb(0.988, 0.647, 0.647),
    ),

    backdrop: Color {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 0.72,
    },
};

pub const LIGHT: Palette = Palette {
    chrome: Color::from_rgb(0.953, 0.957, 0.965),  // #F3F4F6
    canvas: Color::from_rgb(1.0, 1.0, 1.0),        // #FFFFFF
    drawer: Color::from_rgb(0.976, 0.980, 0.984),  // #F9FAFB
    card: Color::from_rgb(0.980, 0.980, 0.984),    // #FAFAFB
    code_bg: Color::from_rgb(0.953, 0.957, 0.965), // #F3F4F6
    elevated: Color::from_rgb(0.957, 0.957, 0.961), // #F4F4F5
    popover_bg: Color::from_rgb(1.0, 1.0, 1.0),    // #FFFFFF
    active: Color::from_rgb(0.894, 0.894, 0.906),  // #E4E4E7
    footer_btn: Color::from_rgb(0.933, 0.937, 0.945), // #EEEFF1
    modal_add_btn: Color::from_rgb(0.945, 0.949, 0.957), // #F1F2F4
    modal_add_hover: Color::from_rgb(0.894, 0.898, 0.910),
    modal_add_border: Color::from_rgb(0.796, 0.808, 0.827), // #CBCED3
    outlined_cta_border: Color::from_rgb(0.831, 0.831, 0.847), // #D4D4D8
    segmented_hover: Color::from_rgb(0.918, 0.922, 0.933),
    track_bg: Color::from_rgb(0.898, 0.906, 0.922), // #E5E7EB
    switch_off: Color::from_rgb(0.820, 0.835, 0.859), // #D1D5DB
    switch_thumb: Color::from_rgb8(9, 13, 23),      // #090D17

    border_subtle: Color::from_rgb(0.898, 0.906, 0.922), // #E5E7EB
    border: Color::from_rgb(0.831, 0.831, 0.847),        // #D4D4D8
    border_strong: Color::from_rgb(0.631, 0.631, 0.667), // #A1A1AA
    popover_border: Color::from_rgb(0.831, 0.831, 0.847), // #D4D4D8

    fg: Color::from_rgb(0.067, 0.071, 0.078), // #111214
    fg_soft: Color::from_rgb(0.216, 0.255, 81.0 / 255.0), // #374151
    fg_muted: Color::from_rgb(0.322, 0.322, 0.357), // #52525B
    fg_subtle: Color::from_rgb8(71, 85, 105), // #475569
    disabled_text: Color::from_rgb8(82, 82, 91), // #52525B

    accent_primary: Color::from_rgb(0.067, 0.071, 0.078), // #111214
    accent_primary_fg: Color::from_rgb(1.0, 1.0, 1.0),    // #FFFFFF
    accent_primary_hover: Color::from_rgb(0.18, 0.19, 0.21),
    accent_primary_press: Color::from_rgb(0.26, 0.27, 0.30),
    control_active: Color::from_rgb(0.145, 0.388, 0.922), // #2563EB
    mode_selected_bg: Color::from_rgb(0.937, 0.965, 1.0), // #EFF6FF
    link_blue: Color::from_rgb(0.114, 0.306, 0.847),      // #1D4ED8

    cat_rules: Color::from_rgb(0.145, 0.388, 0.922), // #2563EB
    cat_skills: Color::from_rgb(0.086, 0.639, 0.290), // #16A34A
    cat_mcp: Color::from_rgb(0.486, 0.227, 0.929),   // #7C3AED
    cat_hooks: Color::from_rgb(0.851, 0.467, 0.024), // #D97706

    tier1_amber: Color::from_rgb(0.706, 0.325, 0.035), // #B45309
    tier2_red: Color::from_rgb(0.725, 0.110, 0.110),   // #B91C1C
    danger_fg: Color::from_rgb(0.600, 0.106, 0.106),   // #991B1B
    danger_bg: Color::from_rgb(0.996, 0.949, 0.949),   // #FEF2F2
    danger_hover: Color::from_rgb(0.996, 0.886, 0.886),
    warn_bg: Color::from_rgb(1.0, 0.984, 0.922), // #FFFBEB

    pill_global: (
        Color::from_rgb(0.859, 0.918, 0.996),
        Color::from_rgb(0.114, 0.306, 0.847),
    ),
    pill_plugin: (
        Color::from_rgb(0.929, 0.914, 0.996),
        Color::from_rgb(0.427, 0.157, 0.851),
    ),
    pill_team: (
        Color::from_rgb(0.863, 0.988, 0.906),
        Color::from_rgb(0.082, 0.502, 0.239),
    ),
    pill_local: (
        Color::from_rgb(0.953, 0.957, 0.965),
        Color::from_rgb(0.216, 0.255, 81.0 / 255.0),
    ),
    pill_warn: (
        Color::from_rgb(0.996, 0.953, 0.780),
        Color::from_rgb(0.706, 0.325, 0.035),
    ),
    pill_danger: (
        Color::from_rgb(0.996, 0.949, 0.949),
        Color::from_rgb(0.600, 0.106, 0.106),
    ),

    backdrop: Color {
        r: 0.067,
        g: 0.071,
        b: 0.078,
        a: 0.36,
    },
};

#[inline]
pub fn palette() -> &'static Palette {
    if is_light_mode() { &LIGHT } else { &DARK }
}

pub fn chrome_bg(_theme: &Theme) -> container::Style {
    let p = palette();
    container::Style {
        background: Some(Background::Color(p.chrome)),
        text_color: Some(p.fg),
        ..Default::default()
    }
}

pub fn inset_canvas_style(_theme: &Theme) -> container::Style {
    let p = palette();
    container::Style {
        background: Some(Background::Color(p.canvas)),
        text_color: Some(p.fg),
        border: Border {
            color: p.border_subtle,
            width: 1.0,
            radius: 14.0.into(),
        },
        ..Default::default()
    }
}

pub fn drawer_style(_theme: &Theme) -> container::Style {
    let p = palette();
    container::Style {
        background: Some(Background::Color(p.drawer)),
        text_color: Some(p.fg),
        border: Border {
            color: p.border_subtle,
            width: 1.0,
            radius: 14.0.into(),
        },
        ..Default::default()
    }
}

pub fn grouped_card_style(_theme: &Theme) -> container::Style {
    let p = palette();
    container::Style {
        background: Some(Background::Color(p.card)),
        text_color: Some(p.fg),
        border: Border {
            color: p.border,
            width: 1.0,
            radius: 10.0.into(),
        },
        ..Default::default()
    }
}

pub fn code_box_style(_theme: &Theme) -> container::Style {
    let p = palette();
    container::Style {
        background: Some(Background::Color(p.code_bg)),
        text_color: Some(p.fg_soft),
        border: Border {
            color: p.border_subtle,
            width: 1.0,
            radius: 8.0.into(),
        },
        ..Default::default()
    }
}

pub fn popover_style(_theme: &Theme) -> container::Style {
    let p = palette();
    container::Style {
        background: Some(Background::Color(p.popover_bg)),
        shadow: iced::Shadow {
            color: Color::BLACK.scale_alpha(0.18),
            offset: iced::Vector::new(0.0, 4.0),
            blur_radius: 14.0,
        },
        text_color: Some(p.fg),
        border: Border {
            color: p.popover_border,
            width: 1.0,
            radius: 10.0.into(),
        },
        ..Default::default()
    }
}

pub fn modal_style(border_color: Color) -> impl Fn(&Theme) -> container::Style {
    move |_theme| {
        let p = palette();
        container::Style {
            background: Some(Background::Color(p.elevated)),
            text_color: Some(p.fg),
            border: Border {
                color: border_color,
                width: 1.0,
                radius: 14.0.into(),
            },
            ..Default::default()
        }
    }
}

pub fn warn_banner_style(radius: f32) -> impl Fn(&Theme) -> container::Style {
    move |_theme| {
        let p = palette();
        container::Style {
            background: Some(Background::Color(p.warn_bg)),
            border: Border {
                color: p.tier1_amber,
                width: 1.0,
                radius: radius.into(),
            },
            ..Default::default()
        }
    }
}

pub fn settings_shell_style(_theme: &Theme) -> container::Style {
    let p = palette();
    container::Style {
        background: Some(Background::Color(p.canvas)),
        text_color: Some(p.fg),
        border: Border {
            color: p.border_strong,
            width: 1.0,
            radius: 14.0.into(),
        },
        ..Default::default()
    }
}

pub fn settings_left_nav_style(_theme: &Theme) -> container::Style {
    let p = palette();
    container::Style {
        background: Some(Background::Color(p.chrome)),
        text_color: Some(p.fg),
        border: Border {
            color: p.border_subtle,
            width: 1.0,
            radius: iced::border::left(14),
        },
        ..Default::default()
    }
}

pub fn backdrop_style(_theme: &Theme) -> container::Style {
    let p = palette();
    container::Style {
        background: Some(Background::Color(p.backdrop)),
        ..Default::default()
    }
}

pub fn pill_style(
    bg: Color,
    fg: Color,
    border: Option<Color>,
) -> impl Fn(&Theme) -> container::Style {
    move |_theme| container::Style {
        background: Some(Background::Color(bg)),
        text_color: Some(fg),
        border: Border {
            color: border.unwrap_or(Color::TRANSPARENT),
            width: if border.is_some() { 1.0 } else { 0.0 },
            radius: 4.0.into(),
        },
        ..Default::default()
    }
}

pub fn tile_style(bg: Color) -> impl Fn(&Theme) -> container::Style {
    move |_theme| container::Style {
        background: Some(Background::Color(bg)),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 8.0.into(),
        },
        ..Default::default()
    }
}

pub fn segmented_track_style(_theme: &Theme) -> container::Style {
    let p = palette();
    container::Style {
        background: Some(Background::Color(p.elevated)),
        border: Border {
            color: p.border,
            width: 1.0,
            radius: 999.0.into(),
        },
        ..Default::default()
    }
}

pub fn bar_track_style(_theme: &Theme) -> container::Style {
    let p = palette();
    container::Style {
        background: Some(Background::Color(p.track_bg)),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 999.0.into(),
        },
        ..Default::default()
    }
}

pub fn bar_seg_style(color: Color, rounded: bool) -> impl Fn(&Theme) -> container::Style {
    move |_theme| container::Style {
        background: Some(Background::Color(color)),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: if rounded { 999.0.into() } else { 2.0.into() },
        },
        ..Default::default()
    }
}

fn disabled_button(radius: f32) -> button::Style {
    let p = palette();
    button::Style {
        background: Some(Background::Color(p.track_bg)),
        text_color: p.disabled_text,
        border: Border {
            color: p.border,
            width: 1.0,
            radius: radius.into(),
        },
        ..Default::default()
    }
}

pub fn primary_button(_theme: &Theme, status: button::Status) -> button::Style {
    let p = palette();
    let bg = match status {
        button::Status::Disabled => return disabled_button(6.0),
        button::Status::Hovered => p.accent_primary_hover,
        button::Status::Pressed => p.accent_primary_press,
        _ => p.accent_primary,
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: p.accent_primary_fg,
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 6.0.into(),
        },
        ..Default::default()
    }
}

pub fn secondary_button(_theme: &Theme, status: button::Status) -> button::Style {
    let p = palette();
    let (bg, text_color, border_color) = match status {
        button::Status::Disabled => return disabled_button(6.0),
        button::Status::Hovered | button::Status::Pressed => (p.active, p.fg, p.border),
        _ => (p.footer_btn, p.fg, p.border),
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color,
        border: Border {
            color: border_color,
            width: 1.0,
            radius: 6.0.into(),
        },
        ..Default::default()
    }
}

pub fn outlined_cta_button(_theme: &Theme, status: button::Status) -> button::Style {
    let p = palette();
    let bg = match status {
        button::Status::Hovered | button::Status::Pressed => p.active,
        _ => Color::TRANSPARENT,
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: p.fg_soft,
        border: Border {
            color: p.outlined_cta_border,
            width: 1.0,
            radius: 8.0.into(),
        },
        ..Default::default()
    }
}

pub fn full_add_folder_button(_theme: &Theme, status: button::Status) -> button::Style {
    let p = palette();
    let bg = match status {
        button::Status::Hovered | button::Status::Pressed => p.active,
        _ => p.footer_btn,
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: p.fg,
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: iced::border::bottom(10),
        },
        ..Default::default()
    }
}

pub fn modal_add_folder_button(_theme: &Theme, status: button::Status) -> button::Style {
    let p = palette();
    let bg = match status {
        button::Status::Hovered | button::Status::Pressed => p.modal_add_hover,
        _ => p.modal_add_btn,
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: p.fg,
        border: Border {
            color: p.modal_add_border,
            width: 1.0,
            radius: 10.0.into(),
        },
        ..Default::default()
    }
}

pub fn danger_button(_theme: &Theme, status: button::Status) -> button::Style {
    let p = palette();
    let bg = match status {
        button::Status::Disabled => return disabled_button(6.0),
        button::Status::Hovered | button::Status::Pressed => p.danger_hover,
        _ => p.danger_bg,
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: p.danger_fg,
        border: Border {
            color: p.tier2_red,
            width: 1.0,
            radius: 6.0.into(),
        },
        ..Default::default()
    }
}

pub fn ghost_button(_theme: &Theme, status: button::Status) -> button::Style {
    let p = palette();
    let (bg, text_color) = match status {
        button::Status::Hovered | button::Status::Pressed => (p.active, p.fg_muted),
        button::Status::Disabled => (Color::TRANSPARENT, p.border_strong),
        _ => (Color::TRANSPARENT, p.fg_muted),
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color,
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 6.0.into(),
        },
        ..Default::default()
    }
}

pub fn ghost_danger_button(_theme: &Theme, status: button::Status) -> button::Style {
    let p = palette();
    let bg = match status {
        button::Status::Hovered | button::Status::Pressed => p.danger_bg,
        _ => Color::TRANSPARENT,
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: p.danger_fg,
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 6.0.into(),
        },
        ..Default::default()
    }
}

pub fn nav_item_button(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let p = palette();
        let bg = if active {
            p.active
        } else if matches!(status, button::Status::Hovered | button::Status::Pressed) {
            p.elevated
        } else {
            Color::TRANSPARENT
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: if active { p.fg } else { p.fg_muted },
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: 8.0.into(),
            },
            ..Default::default()
        }
    }
}

pub fn segmented_item_button(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        if matches!(status, button::Status::Disabled) {
            return disabled_button(999.0);
        }
        let p = palette();
        let bg = if active {
            p.active
        } else if matches!(status, button::Status::Hovered) {
            p.segmented_hover
        } else {
            Color::TRANSPARENT
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: if active { p.fg } else { p.fg_muted },
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: 999.0.into(),
            },
            ..Default::default()
        }
    }
}

pub fn mode_card_button(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let p = palette();
        let bg = if selected {
            p.mode_selected_bg
        } else if matches!(status, button::Status::Hovered) {
            p.elevated
        } else {
            p.card
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: p.fg,
            border: Border {
                color: if selected { p.control_active } else { p.border },
                width: if selected { 1.5 } else { 1.0 },
                radius: 10.0.into(),
            },
            ..Default::default()
        }
    }
}

pub fn borderless_row_button(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let p = palette();
        let bg = if selected {
            p.elevated
        } else if matches!(status, button::Status::Hovered) {
            p.card
        } else {
            Color::TRANSPARENT
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: p.fg,
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: 8.0.into(),
            },
            ..Default::default()
        }
    }
}

pub fn search_input(_theme: &Theme, status: text_input::Status) -> text_input::Style {
    let p = palette();
    let border_color = match status {
        text_input::Status::Focused { .. } => p.border_strong,
        _ => p.border,
    };
    text_input::Style {
        background: Background::Color(p.elevated),
        border: Border {
            color: border_color,
            width: 1.0,
            radius: 999.0.into(),
        },
        icon: p.fg_subtle,
        placeholder: p.fg_subtle,
        value: p.fg,
        selection: p.active,
    }
}

pub fn plain_input(_theme: &Theme, status: text_input::Status) -> text_input::Style {
    let p = palette();
    let border_color = match status {
        text_input::Status::Disabled => {
            return text_input::Style {
                background: Background::Color(p.track_bg),
                border: Border {
                    color: p.border,
                    width: 1.0,
                    radius: 8.0.into(),
                },
                icon: p.disabled_text,
                placeholder: p.disabled_text,
                value: p.disabled_text,
                selection: p.active,
            };
        }
        text_input::Status::Focused { .. } => p.border_strong,
        _ => p.border,
    };
    text_input::Style {
        background: Background::Color(p.code_bg),
        border: Border {
            color: border_color,
            width: 1.0,
            radius: 8.0.into(),
        },
        icon: p.fg_subtle,
        placeholder: p.fg_subtle,
        value: p.fg,
        selection: p.active,
    }
}

pub fn text_editor_style(_theme: &Theme, status: text_editor::Status) -> text_editor::Style {
    let p = palette();
    let border_color = match status {
        text_editor::Status::Focused { .. } => p.border_strong,
        _ => p.border_subtle,
    };
    text_editor::Style {
        background: Background::Color(p.code_bg),
        border: Border {
            color: border_color,
            width: 1.0,
            radius: 8.0.into(),
        },
        placeholder: p.fg_subtle,
        value: p.fg_soft,
        selection: p.active,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contrast(a: Color, b: Color) -> f32 {
        let luminance = |c: Color| {
            let [r, g, b, alpha] = c.into_linear();
            assert_eq!(alpha, 1.0);
            0.2126 * r + 0.7152 * g + 0.0722 * b
        };
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn subtle_text_contrast_on_cockpit_surfaces() {
        for p in [DARK, LIGHT] {
            for surface in [
                p.chrome,
                p.canvas,
                p.drawer,
                p.card,
                p.code_bg,
                p.elevated,
                p.popover_bg,
                p.active,
                p.track_bg,
                p.segmented_hover,
                p.mode_selected_bg,
            ] {
                assert!(contrast(p.disabled_text, surface) >= 4.5);
                let ratio = contrast(p.fg_subtle, surface);
                assert!(ratio >= 4.5, "{ratio} on {surface:?}");
            }
        }
    }

    #[test]
    fn toggle_and_disabled_control_contrast() {
        for (mode, theme) in [
            (AppTheme::Light, Theme::Light),
            (AppTheme::Dark, Theme::Dark),
        ] {
            set_theme(mode);
            let p = palette();
            for track in [p.switch_off, p.control_active] {
                assert!(contrast(p.switch_thumb, track) >= 3.0);
            }
            for style in [
                primary_button(&theme, button::Status::Disabled),
                danger_button(&theme, button::Status::Disabled),
                segmented_item_button(true)(&theme, button::Status::Disabled),
                segmented_item_button(false)(&theme, button::Status::Disabled),
            ] {
                assert_eq!(style.text_color, p.disabled_text);
                assert_eq!(style.background, Some(Background::Color(p.track_bg)));
            }
            let input = plain_input(&theme, text_input::Status::Disabled);
            assert_eq!(input.value, p.disabled_text);
            assert_eq!(input.placeholder, p.disabled_text);
            assert_eq!(input.background, Background::Color(p.track_bg));
        }
    }
}

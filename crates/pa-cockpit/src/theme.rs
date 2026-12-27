//! Antigravity-aligned v2.1 design tokens (Option A) synced with `docs/design/tokens.json`.

use iced::widget::{button, container, text_editor, text_input};
use iced::{Background, Border, Color, Theme};

// 4-Level Monochrome Surface Hierarchy
pub const CHROME: Color = Color::from_rgb(0.067, 0.071, 0.078); // #111214
pub const CANVAS: Color = Color::from_rgb(0.0, 0.0, 0.0); // #000000
pub const CARD: Color = Color::from_rgb(0.031, 0.035, 0.043); // #08090B
pub const CODE_BG: Color = Color::from_rgb(0.020, 0.024, 0.031); // #050608
pub const ELEVATED: Color = Color::from_rgb(0.078, 0.082, 0.098); // #141519
pub const POPOVER_BG: Color = Color::from_rgb(0.094, 0.098, 0.110); // #18191C
pub const ACTIVE: Color = Color::from_rgb(0.141, 0.149, 0.165); // #24262A
pub const FOOTER_BTN: Color = Color::from_rgb(0.106, 0.114, 0.129); // #1B1D21
pub const MODAL_ADD_BTN: Color = Color::from_rgb(0.157, 0.165, 0.184); // #282A2F
pub const TRACK_BG: Color = Color::from_rgb(0.118, 0.125, 0.145); // #1E2025
pub const SWITCH_OFF: Color = Color::from_rgb(0.165, 0.173, 0.196); // #2A2C32

// Hairline Borders
pub const BORDER_SUBTLE: Color = Color::from_rgb(0.110, 0.118, 0.133); // #1C1E22
pub const BORDER: Color = Color::from_rgb(0.149, 0.157, 0.180); // #26282E
pub const BORDER_STRONG: Color = Color::from_rgb(0.227, 0.239, 0.271); // #3A3D45
pub const POPOVER_BORDER: Color = Color::from_rgb(0.180, 0.188, 0.212); // #2E3036

// Ink Hierarchy
pub const FG: Color = Color::from_rgb(0.957, 0.957, 0.961); // #F4F4F5
pub const FG_SOFT: Color = Color::from_rgb(0.831, 0.831, 0.847); // #D4D4D8
pub const FG_MUTED: Color = Color::from_rgb(0.612, 0.639, 0.686); // #9CA3AF
pub const FG_SUBTLE: Color = Color::from_rgb(0.545, 0.569, 0.620); // #8B919E

// Primary Monochrome Action + Subtle Functional Semantic Accents (Option A)
pub const ACCENT_PRIMARY: Color = Color::from_rgb(0.957, 0.957, 0.961); // #F4F4F5
pub const ACCENT_PRIMARY_FG: Color = Color::from_rgb(0.0, 0.0, 0.0); // #000000
pub const CONTROL_ACTIVE: Color = Color::from_rgb(0.231, 0.510, 0.965); // #3B82F6
pub const MODE_SELECTED_BG: Color = Color::from_rgb(0.039, 0.071, 0.125); // #0A1220
pub const LINK_BLUE: Color = Color::from_rgb(0.475, 0.722, 1.0); // #79B8FF

// Category Progress Bars & Legend Dots
pub const CAT_RULES: Color = Color::from_rgb(0.306, 0.549, 1.0); // #4E8CFF
pub const CAT_SKILLS: Color = Color::from_rgb(0.247, 0.725, 0.314); // #3FB950
pub const CAT_MCP: Color = Color::from_rgb(0.639, 0.443, 0.969); // #A371F7
pub const CAT_HOOKS: Color = Color::from_rgb(0.961, 0.620, 0.043); // #F59E0B

// Safety & Diff Accents
pub const TIER1_AMBER: Color = Color::from_rgb(0.961, 0.620, 0.043); // #F59E0B
pub const TIER2_RED: Color = Color::from_rgb(0.937, 0.267, 0.267); // #EF4444
pub const DANGER_FG: Color = Color::from_rgb(0.988, 0.647, 0.647); // #FCA5A5
pub const DANGER_BG: Color = Color::from_rgb(0.165, 0.071, 0.082); // #2A1215
pub const WARN_BG: Color = Color::from_rgb(0.118, 0.086, 0.043); // #1E160B

// Tinted Pill Pairs (bg, fg)
pub const PILL_GLOBAL: (Color, Color) = (
    Color::from_rgb(0.090, 0.129, 0.188),
    Color::from_rgb(0.475, 0.722, 1.0),
);
pub const PILL_PLUGIN: (Color, Color) = (
    Color::from_rgb(0.141, 0.098, 0.204),
    Color::from_rgb(0.769, 0.631, 1.0),
);
pub const PILL_TEAM: (Color, Color) = (
    Color::from_rgb(0.082, 0.141, 0.098),
    Color::from_rgb(0.431, 0.906, 0.627),
);
pub const PILL_LOCAL: (Color, Color) = (
    Color::from_rgb(0.118, 0.125, 0.145),
    Color::from_rgb(0.831, 0.831, 0.847),
);
pub const PILL_WARN: (Color, Color) = (Color::from_rgb(0.165, 0.122, 0.071), TIER1_AMBER);
pub const PILL_DANGER: (Color, Color) = (DANGER_BG, DANGER_FG);

pub const BACKDROP: Color = Color {
    r: 0.0,
    g: 0.0,
    b: 0.0,
    a: 0.72,
};

pub fn chrome_bg(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(CHROME)),
        text_color: Some(FG),
        ..Default::default()
    }
}

pub fn inset_canvas_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(CANVAS)),
        text_color: Some(FG),
        border: Border {
            color: BORDER_SUBTLE,
            width: 1.0,
            radius: 14.0.into(),
        },
        ..Default::default()
    }
}

pub fn drawer_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(Color::from_rgb(0.039, 0.043, 0.055))),
        text_color: Some(FG),
        border: Border {
            color: BORDER_SUBTLE,
            width: 1.0,
            radius: 14.0.into(),
        },
        ..Default::default()
    }
}

pub fn grouped_card_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(CARD)),
        text_color: Some(FG),
        border: Border {
            color: BORDER,
            width: 1.0,
            radius: 10.0.into(),
        },
        ..Default::default()
    }
}

pub fn code_box_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(CODE_BG)),
        text_color: Some(FG_SOFT),
        border: Border {
            color: BORDER_SUBTLE,
            width: 1.0,
            radius: 8.0.into(),
        },
        ..Default::default()
    }
}

pub fn popover_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(POPOVER_BG)),
        text_color: Some(FG),
        border: Border {
            color: POPOVER_BORDER,
            width: 1.0,
            radius: 10.0.into(),
        },
        ..Default::default()
    }
}

pub fn modal_style(border_color: Color) -> impl Fn(&Theme) -> container::Style {
    move |_theme| container::Style {
        background: Some(Background::Color(ELEVATED)),
        text_color: Some(FG),
        border: Border {
            color: border_color,
            width: 1.0,
            radius: 14.0.into(),
        },
        ..Default::default()
    }
}

pub fn warn_banner_style(radius: f32) -> impl Fn(&Theme) -> container::Style {
    move |_theme| container::Style {
        background: Some(Background::Color(WARN_BG)),
        border: Border {
            color: TIER1_AMBER,
            width: 1.0,
            radius: radius.into(),
        },
        ..Default::default()
    }
}

pub fn settings_shell_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(CANVAS)),
        text_color: Some(FG),
        border: Border {
            color: BORDER_STRONG,
            width: 1.0,
            radius: 14.0.into(),
        },
        ..Default::default()
    }
}

pub fn settings_left_nav_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(CHROME)),
        text_color: Some(FG),
        border: Border {
            color: BORDER_SUBTLE,
            width: 1.0,
            radius: 14.0.into(),
        },
        ..Default::default()
    }
}

pub fn backdrop_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(BACKDROP)),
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
    container::Style {
        background: Some(Background::Color(ELEVATED)),
        border: Border {
            color: BORDER,
            width: 1.0,
            radius: 999.0.into(),
        },
        ..Default::default()
    }
}

pub fn bar_track_style(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(TRACK_BG)),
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

pub fn primary_button(_theme: &Theme, status: button::Status) -> button::Style {
    let bg = match status {
        button::Status::Hovered => Color::from_rgb(0.86, 0.86, 0.88),
        button::Status::Pressed => Color::from_rgb(0.76, 0.76, 0.79),
        _ => ACCENT_PRIMARY,
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: ACCENT_PRIMARY_FG,
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 6.0.into(),
        },
        ..Default::default()
    }
}

pub fn secondary_button(_theme: &Theme, status: button::Status) -> button::Style {
    let (bg, text_color, border_color) = match status {
        button::Status::Hovered | button::Status::Pressed => (ACTIVE, FG, BORDER),
        button::Status::Disabled => (CARD, FG_SUBTLE, BORDER_SUBTLE),
        _ => (FOOTER_BTN, FG, BORDER),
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
    let bg = match status {
        button::Status::Hovered | button::Status::Pressed => ACTIVE,
        _ => Color::TRANSPARENT,
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: FG_SOFT,
        border: Border {
            color: Color::from_rgb(0.165, 0.173, 0.188), // #2A2C30
            width: 1.0,
            radius: 8.0.into(),
        },
        ..Default::default()
    }
}

pub fn full_add_folder_button(_theme: &Theme, status: button::Status) -> button::Style {
    let bg = match status {
        button::Status::Hovered | button::Status::Pressed => ACTIVE,
        _ => FOOTER_BTN,
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: FG,
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 0.0.into(),
        },
        ..Default::default()
    }
}

pub fn modal_add_folder_button(_theme: &Theme, status: button::Status) -> button::Style {
    let bg = match status {
        button::Status::Hovered | button::Status::Pressed => Color::from_rgb(0.20, 0.21, 0.24),
        _ => MODAL_ADD_BTN,
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: FG,
        border: Border {
            color: Color::from_rgb(0.204, 0.216, 0.243), // #34373E
            width: 1.0,
            radius: 10.0.into(),
        },
        ..Default::default()
    }
}

pub fn danger_button(_theme: &Theme, status: button::Status) -> button::Style {
    let bg = match status {
        button::Status::Hovered | button::Status::Pressed => Color::from_rgb(0.25, 0.09, 0.10),
        _ => DANGER_BG,
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: DANGER_FG,
        border: Border {
            color: TIER2_RED,
            width: 1.0,
            radius: 6.0.into(),
        },
        ..Default::default()
    }
}

pub fn ghost_button(_theme: &Theme, status: button::Status) -> button::Style {
    let (bg, text_color) = match status {
        button::Status::Hovered | button::Status::Pressed => (ACTIVE, FG_MUTED),
        button::Status::Disabled => (Color::TRANSPARENT, BORDER_STRONG),
        _ => (Color::TRANSPARENT, FG_MUTED),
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
    let bg = match status {
        button::Status::Hovered | button::Status::Pressed => DANGER_BG,
        _ => Color::TRANSPARENT,
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: DANGER_FG,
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
        let bg = if active {
            ACTIVE
        } else if matches!(status, button::Status::Hovered | button::Status::Pressed) {
            ELEVATED
        } else {
            Color::TRANSPARENT
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: if active { FG } else { FG_MUTED },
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
        let bg = if active {
            ACTIVE
        } else if matches!(status, button::Status::Hovered) {
            Color::from_rgb(0.10, 0.11, 0.125)
        } else {
            Color::TRANSPARENT
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: if active { FG } else { FG_MUTED },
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
        let bg = if selected {
            MODE_SELECTED_BG
        } else if matches!(status, button::Status::Hovered) {
            ELEVATED
        } else {
            CARD
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: FG,
            border: Border {
                color: if selected { CONTROL_ACTIVE } else { BORDER },
                width: if selected { 1.5 } else { 1.0 },
                radius: 10.0.into(),
            },
            ..Default::default()
        }
    }
}

pub fn borderless_row_button(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let bg = if selected {
            ELEVATED
        } else if matches!(status, button::Status::Hovered) {
            CARD
        } else {
            Color::TRANSPARENT
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: FG,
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
    let border_color = match status {
        text_input::Status::Focused { .. } => BORDER_STRONG,
        _ => BORDER,
    };
    text_input::Style {
        background: Background::Color(ELEVATED),
        border: Border {
            color: border_color,
            width: 1.0,
            radius: 999.0.into(),
        },
        icon: FG_SUBTLE,
        placeholder: FG_SUBTLE,
        value: FG,
        selection: ACTIVE,
    }
}

pub fn plain_input(_theme: &Theme, status: text_input::Status) -> text_input::Style {
    let border_color = match status {
        text_input::Status::Focused { .. } => BORDER_STRONG,
        _ => BORDER,
    };
    text_input::Style {
        background: Background::Color(CODE_BG),
        border: Border {
            color: border_color,
            width: 1.0,
            radius: 8.0.into(),
        },
        icon: FG_SUBTLE,
        placeholder: FG_SUBTLE,
        value: FG,
        selection: ACTIVE,
    }
}

pub fn text_editor_style(_theme: &Theme, status: text_editor::Status) -> text_editor::Style {
    let border_color = match status {
        text_editor::Status::Focused { .. } => BORDER_STRONG,
        _ => BORDER_SUBTLE,
    };
    text_editor::Style {
        background: Background::Color(CODE_BG),
        border: Border {
            color: border_color,
            width: 1.0,
            radius: 8.0.into(),
        },
        placeholder: FG_SUBTLE,
        value: FG_SOFT,
        selection: ACTIVE,
    }
}

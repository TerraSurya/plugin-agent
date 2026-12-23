//! Embedded in-app vector icons exported from `docs/design/plugin-agent.figcraft`
//! (`docs/design/assets/icons/*.svg`). Strictly for `pa-cockpit` UI, NOT `dwlux` DE icons.

use iced::widget::svg;
use iced::{Color, Element, Length};

pub const APP_ICON: &[u8] = include_bytes!("../../../docs/design/assets/icons/app-icon.svg");
pub const SIDEBAR_TOGGLE: &[u8] =
    include_bytes!("../../../docs/design/assets/icons/sidebar-toggle.svg");
pub const ARROW_LEFT: &[u8] = include_bytes!("../../../docs/design/assets/icons/arrow-left.svg");
pub const ARROW_RIGHT: &[u8] = include_bytes!("../../../docs/design/assets/icons/arrow-right.svg");
pub const SEARCH: &[u8] = include_bytes!("../../../docs/design/assets/icons/search.svg");
pub const SETTINGS: &[u8] = include_bytes!("../../../docs/design/assets/icons/settings.svg");
pub const PIN: &[u8] = include_bytes!("../../../docs/design/assets/icons/pin.svg");
pub const PIN_OFF: &[u8] = include_bytes!("../../../docs/design/assets/icons/pin-off.svg");
pub const FILTER: &[u8] = include_bytes!("../../../docs/design/assets/icons/filter.svg");
pub const CHEVRON_DOWN: &[u8] =
    include_bytes!("../../../docs/design/assets/icons/chevron-down.svg");
pub const PLUS: &[u8] = include_bytes!("../../../docs/design/assets/icons/plus.svg");
pub const CLOSE: &[u8] = include_bytes!("../../../docs/design/assets/icons/close.svg");
pub const MORE_VERTICAL: &[u8] =
    include_bytes!("../../../docs/design/assets/icons/more-vertical.svg");
pub const EDIT_PENCIL: &[u8] = include_bytes!("../../../docs/design/assets/icons/edit-pencil.svg");
pub const COPY: &[u8] = include_bytes!("../../../docs/design/assets/icons/copy.svg");
pub const REFRESH_SHA: &[u8] = include_bytes!("../../../docs/design/assets/icons/refresh-sha.svg");
pub const PLUGINS_GRID: &[u8] =
    include_bytes!("../../../docs/design/assets/icons/plugins-grid.svg");
pub const FOLDER: &[u8] = include_bytes!("../../../docs/design/assets/icons/folder.svg");
pub const FOLDER_PRIMARY: &[u8] =
    include_bytes!("../../../docs/design/assets/icons/folder-primary.svg");
pub const DIFF_SPLIT: &[u8] = include_bytes!("../../../docs/design/assets/icons/diff-split.svg");
pub const RULE_SHIELD: &[u8] = include_bytes!("../../../docs/design/assets/icons/rule-shield.svg");
pub const HOOK_BOLT: &[u8] = include_bytes!("../../../docs/design/assets/icons/hook-bolt.svg");
pub const TRASH: &[u8] = include_bytes!("../../../docs/design/assets/icons/trash.svg");
pub const MONITOR: &[u8] = include_bytes!("../../../docs/design/assets/icons/monitor.svg");
pub const CLOUD: &[u8] = include_bytes!("../../../docs/design/assets/icons/cloud.svg");
pub const WARNING_TRIANGLE: &[u8] =
    include_bytes!("../../../docs/design/assets/icons/warning-triangle.svg");

pub fn icon<'a, M: 'a>(bytes: &'static [u8], size: f32, color: Color) -> Element<'a, M> {
    let hex = color_to_hex(color);
    let tinted = String::from_utf8_lossy(bytes).replace("currentColor", &hex);
    svg(svg::Handle::from_memory(tinted.into_bytes()))
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .into()
}

pub fn app_mark<'a, M: 'a>(size: f32) -> Element<'a, M> {
    svg(svg::Handle::from_memory(APP_ICON.to_vec()))
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .into()
}

fn color_to_hex(color: Color) -> String {
    let r = (color.r.clamp(0.0, 1.0) * 255.0).round() as u8;
    let g = (color.g.clamp(0.0, 1.0) * 255.0).round() as u8;
    let b = (color.b.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{r:02X}{g:02X}{b:02X}")
}

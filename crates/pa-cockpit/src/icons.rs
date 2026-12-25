//! Embedded in-app vector icons exported from `docs/design/plugin-agent.figcraft`
//! (`docs/design/assets/icons/*.svg`). Strictly for `pa-cockpit` UI, NOT `dwlux` DE icons.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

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
pub const SKILL_DOC: &[u8] = include_bytes!("../../../docs/design/assets/icons/skill-doc.svg");
pub const MCP_PLUG: &[u8] = include_bytes!("../../../docs/design/assets/icons/mcp-plug.svg");
pub const AGENT_SPARK: &[u8] = include_bytes!("../../../docs/design/assets/icons/agent-spark.svg");
pub const UPLOAD_SYNC: &[u8] = include_bytes!("../../../docs/design/assets/icons/upload-sync.svg");
pub const ROLLBACK: &[u8] = include_bytes!("../../../docs/design/assets/icons/rollback.svg");
pub const RULE_SHIELD: &[u8] = include_bytes!("../../../docs/design/assets/icons/rule-shield.svg");
pub const HOOK_BOLT: &[u8] = include_bytes!("../../../docs/design/assets/icons/hook-bolt.svg");
pub const TRASH: &[u8] = include_bytes!("../../../docs/design/assets/icons/trash.svg");
pub const MONITOR: &[u8] = include_bytes!("../../../docs/design/assets/icons/monitor.svg");
pub const CLOUD: &[u8] = include_bytes!("../../../docs/design/assets/icons/cloud.svg");
pub const WARNING_TRIANGLE: &[u8] =
    include_bytes!("../../../docs/design/assets/icons/warning-triangle.svg");

static ICON_CACHE: OnceLock<Mutex<HashMap<(usize, String), svg::Handle>>> = OnceLock::new();
static APP_ICON_HANDLE: OnceLock<svg::Handle> = OnceLock::new();

fn cached_svg_handle(bytes: &'static [u8], hex: String) -> svg::Handle {
    let cache = ICON_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let key = (bytes.as_ptr() as usize, hex);
    if let Ok(guard) = cache.lock()
        && let Some(handle) = guard.get(&key)
    {
        return handle.clone();
    }
    let tinted = String::from_utf8_lossy(bytes).replace("currentColor", &key.1);
    let handle = svg::Handle::from_memory(tinted.into_bytes());
    if let Ok(mut guard) = cache.lock() {
        guard.insert(key, handle.clone());
    }
    handle
}

pub fn icon<'a, M: 'a>(bytes: &'static [u8], size: f32, color: Color) -> Element<'a, M> {
    let handle = cached_svg_handle(bytes, color_to_hex(color));
    svg(handle)
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .into()
}

pub fn app_mark<'a, M: 'a>(size: f32) -> Element<'a, M> {
    let handle = APP_ICON_HANDLE
        .get_or_init(|| svg::Handle::from_memory(APP_ICON.to_vec()))
        .clone();
    svg(handle)
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .into()
}

#[cfg(test)]
pub fn cache_len_for_test() -> usize {
    ICON_CACHE
        .get()
        .and_then(|m| m.lock().ok())
        .map(|g| g.len())
        .unwrap_or(0)
}

fn color_to_hex(color: Color) -> String {
    let r = (color.r.clamp(0.0, 1.0) * 255.0).round() as u8;
    let g = (color.g.clamp(0.0, 1.0) * 255.0).round() as u8;
    let b = (color.b.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{r:02X}{g:02X}{b:02X}")
}

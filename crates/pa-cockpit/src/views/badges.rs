//! Canonical badge, pill, tile, and label helpers shared across Cockpit views.

use iced::widget::{button, text};
use iced::{Color, Element};
use pa_core::{ComponentKind, ComponentOwnership, InjectionMode, PlatformTarget, RiskTier};

use crate::controls::pill;
use crate::state::{ComponentSyncState, Message};
use crate::theme;

pub(super) fn injection_mode_pill<'a>(
    mode: InjectionMode,
    long_team: bool,
) -> Element<'a, Message> {
    let (lbl, (bg, fg)) = match mode {
        InjectionMode::TeamCommitted => (
            if long_team { "Team-Committed" } else { "Team" },
            theme::PILL_TEAM,
        ),
        InjectionMode::LocalOverlay => ("Local Overlay", theme::PILL_LOCAL),
    };
    pill(lbl, bg, fg, None)
}

pub(super) fn ownership_pill<'a>(
    ownership: ComponentOwnership,
    long_native: bool,
) -> Element<'a, Message> {
    let (lbl, (bg, fg)) = match ownership {
        ComponentOwnership::ManagedTeam => ("Team", theme::PILL_TEAM),
        ComponentOwnership::ManagedLocalOverlay => ("Local Overlay", theme::PILL_LOCAL),
        ComponentOwnership::NativeUnmanaged => (
            if long_native {
                "Native · Unmanaged"
            } else {
                "Native"
            },
            (theme::TRACK_BG, theme::FG_SOFT),
        ),
    };
    pill(lbl, bg, fg, None)
}

pub(super) fn unsupported_pill<'a>() -> Element<'a, Message> {
    pill("Unsupported", theme::PILL_WARN.0, theme::PILL_WARN.1, None)
}

pub(super) fn sync_state_pill<'a>(state: ComponentSyncState) -> Option<Element<'a, Message>> {
    match state {
        ComponentSyncState::NotSelected => None,
        ComponentSyncState::Staged => Some(pill(
            "Staged",
            theme::PILL_GLOBAL.0,
            theme::PILL_GLOBAL.1,
            None,
        )),
        ComponentSyncState::Synced => {
            Some(pill("Synced", theme::PILL_TEAM.0, theme::PILL_TEAM.1, None))
        }
        ComponentSyncState::Conflict => Some(pill(
            "Conflict",
            theme::PILL_DANGER.0,
            theme::PILL_DANGER.1,
            None,
        )),
    }
}

pub(super) fn risk_tier_pill<'a>(risk_tier: RiskTier) -> Element<'a, Message> {
    match risk_tier {
        RiskTier::Tier0Declarative => pill("Tier 0 · Text", theme::TRACK_BG, theme::FG_MUTED, None),
        RiskTier::Tier1Executable => pill(
            "Tier 1 · Script",
            theme::PILL_WARN.0,
            theme::TIER1_AMBER,
            Some(theme::TIER1_AMBER),
        ),
        RiskTier::Tier2Runtime => pill(
            "Tier 2 · Runtime",
            theme::PILL_DANGER.0,
            theme::TIER2_RED,
            Some(theme::TIER2_RED),
        ),
    }
}

pub(super) fn platform_label(platform: Option<PlatformTarget>) -> &'static str {
    match platform {
        Some(p) => p.as_str(),
        None => "Shared",
    }
}

pub(super) fn component_kind_label(kind: ComponentKind) -> &'static str {
    match kind {
        ComponentKind::Skill => "Skill",
        ComponentKind::Rule => "Rule",
        ComponentKind::Agent => "Agent",
        ComponentKind::Command => "Command",
        ComponentKind::Hook => "Hook",
        ComponentKind::McpServer => "MCP",
    }
}

pub(super) fn filter_chip<'a>(
    label: impl Into<String>,
    active: bool,
    msg: Message,
) -> Element<'a, Message> {
    button(
        text(label.into())
            .size(11)
            .color(if active { theme::FG } else { theme::FG_MUTED }),
    )
    .padding([4, 9])
    .style(theme::segmented_item_button(active))
    .on_press(msg)
    .into()
}

pub(super) fn component_tile_spec(kind: ComponentKind) -> (&'static str, Color, Color) {
    match kind {
        ComponentKind::Skill => ("SKL", theme::PILL_TEAM.0, theme::PILL_TEAM.1),
        ComponentKind::Rule => ("RUL", theme::PILL_GLOBAL.0, theme::PILL_GLOBAL.1),
        ComponentKind::Agent => ("AGT", theme::PILL_GLOBAL.0, theme::PILL_GLOBAL.1),
        ComponentKind::McpServer => ("MCP", theme::PILL_PLUGIN.0, theme::PILL_PLUGIN.1),
        ComponentKind::Hook | ComponentKind::Command => {
            ("HK", theme::PILL_WARN.0, theme::PILL_WARN.1)
        }
    }
}

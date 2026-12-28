//! Canonical badge, pill, tile, and label helpers shared across Cockpit views.

use crate::focus::button;
use iced::widget::text;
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
            theme::palette().pill_team,
        ),
        InjectionMode::LocalOverlay => ("Local Overlay", theme::palette().pill_local),
    };
    pill(lbl, bg, fg, None)
}

pub(super) fn ownership_pill<'a>(
    ownership: ComponentOwnership,
    long_native: bool,
) -> Element<'a, Message> {
    let (lbl, (bg, fg)) = match ownership {
        ComponentOwnership::ManagedTeam => ("Team", theme::palette().pill_team),
        ComponentOwnership::ManagedLocalOverlay => ("Local Overlay", theme::palette().pill_local),
        ComponentOwnership::NativeUnmanaged => (
            if long_native {
                "Native · Unmanaged"
            } else {
                "Native"
            },
            (theme::palette().track_bg, theme::palette().fg_soft),
        ),
    };
    pill(lbl, bg, fg, None)
}

pub(super) fn unsupported_pill<'a>() -> Element<'a, Message> {
    pill(
        "Unsupported",
        theme::palette().pill_warn.0,
        theme::palette().pill_warn.1,
        None,
    )
}

pub(super) fn sync_state_pill<'a>(state: ComponentSyncState) -> Option<Element<'a, Message>> {
    match state {
        ComponentSyncState::NotSelected => None,
        ComponentSyncState::Staged => Some(pill(
            "Staged",
            theme::palette().pill_global.0,
            theme::palette().pill_global.1,
            None,
        )),
        ComponentSyncState::Synced => Some(pill(
            "Synced",
            theme::palette().pill_team.0,
            theme::palette().pill_team.1,
            None,
        )),
        ComponentSyncState::Conflict => Some(pill(
            "Conflict",
            theme::palette().pill_danger.0,
            theme::palette().pill_danger.1,
            None,
        )),
    }
}

pub(super) fn risk_tier_pill<'a>(risk_tier: RiskTier) -> Element<'a, Message> {
    match risk_tier {
        RiskTier::Tier0Declarative => pill(
            "Tier 0 · Text",
            theme::palette().track_bg,
            theme::palette().fg_muted,
            None,
        ),
        RiskTier::Tier1Executable => pill(
            "Tier 1 · Script",
            theme::palette().pill_warn.0,
            theme::palette().tier1_amber,
            Some(theme::palette().tier1_amber),
        ),
        RiskTier::Tier2Runtime => pill(
            "Tier 2 · Runtime",
            theme::palette().pill_danger.0,
            theme::palette().tier2_red,
            Some(theme::palette().tier2_red),
        ),
    }
}

pub(super) fn platform_label(platform: Option<PlatformTarget>) -> &'static str {
    match platform {
        Some(p) => p.label(),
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
    button(text(label.into()).size(11).color(if active {
        theme::palette().fg
    } else {
        theme::palette().fg_muted
    }))
    .padding([4, 9])
    .style(theme::segmented_item_button(active))
    .on_press(msg)
    .into()
}

pub(super) fn component_tile_spec(kind: ComponentKind) -> (&'static str, Color, Color) {
    match kind {
        ComponentKind::Skill => (
            "SKL",
            theme::palette().pill_team.0,
            theme::palette().pill_team.1,
        ),
        ComponentKind::Rule => (
            "RUL",
            theme::palette().pill_global.0,
            theme::palette().pill_global.1,
        ),
        ComponentKind::Agent => (
            "AGT",
            theme::palette().pill_global.0,
            theme::palette().pill_global.1,
        ),
        ComponentKind::McpServer => (
            "MCP",
            theme::palette().pill_plugin.0,
            theme::palette().pill_plugin.1,
        ),
        ComponentKind::Hook | ComponentKind::Command => (
            "HK",
            theme::palette().pill_warn.0,
            theme::palette().pill_warn.1,
        ),
    }
}

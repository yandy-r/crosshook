//! The capability coverage panel (Classic `CapabilityTilesSection` and
//! `CapabilityTile`): tiles ordered unavailable, degraded, available, each
//! with its coverage lines, rationale, and Copy install hint / Open docs.
//!
//! Controls are named `host-tools.capability.<index>.<control>`, where
//! `index` is the tile's position in the snapshot. Labels and rationales can
//! come from a user override file, so they are flattened by the sanitizer;
//! the hint command is copied only when it is shown unchanged.

use crosshook_view_model::host_tools::{
    capability_count_line, sorted_capabilities, CapabilityState, CapabilityTile,
};
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::text::one_line;
use crosshook_widgets::theme::styles::{self, ButtonVariant, SurfaceKind, TextRole};
use crosshook_widgets::theme::{ColorToken, LengthToken, Theme};
use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, App, Entity, IntoElement as _,
    ParentElement as _, Styled as _, Window,
};

use super::hero::panel;
use super::HostToolsScreen;
use crate::screens::discover::controls::button;

/// Toast once a capability's install hint is on the clipboard.
pub const HINT_COPIED: &str = "Install command copied";
/// Longest label or rationale line.
const MAX_LINE: usize = 240;
/// Longest hint command offered for copying.
const MAX_COMMAND: usize = 2000;

fn colors(state: CapabilityState) -> (ColorToken, ColorToken, ColorToken) {
    match state {
        CapabilityState::Available => (
            ColorToken::CapabilityAvailable,
            ColorToken::CapabilityAvailableBg,
            ColorToken::CapabilityAvailableBorder,
        ),
        CapabilityState::Degraded => (
            ColorToken::CapabilityDegraded,
            ColorToken::CapabilityDegradedBg,
            ColorToken::CapabilityDegradedBorder,
        ),
        CapabilityState::Unavailable => (
            ColorToken::CapabilityUnavailable,
            ColorToken::CapabilityUnavailableBg,
            ColorToken::CapabilityUnavailableBorder,
        ),
    }
}

/// The panel, or `None` when there is nothing to show (Classic hides it
/// without capabilities unless the first load is running).
pub(super) fn build(
    screen: &Entity<HostToolsScreen>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let (show, tiles) = {
        let model = &screen.read(cx).model;
        let tiles: Vec<CapabilityTile> = model
            .snapshot()
            .map(|snapshot| snapshot.capabilities.clone())
            .unwrap_or_default();
        (model.show_capabilities(), tiles)
    };
    if !show {
        return None;
    }
    let body: Vec<AnyElement> = if tiles.is_empty() {
        (0..4).map(|_| skeleton(theme)).collect()
    } else {
        sorted_capabilities(&tiles)
            .into_iter()
            .map(|tile| {
                let index = tiles
                    .iter()
                    .position(|other| std::ptr::eq(other, tile))
                    .unwrap_or_default();
                tile_view(screen, theme, index, tile, focus, window, cx)
            })
            .collect()
    };
    let grid = div()
        .flex()
        .flex_col()
        .gap(theme.spacing(8.0))
        .child(
            styles::text(theme, TextRole::Eyebrow)
                .apply(div())
                .child("Capabilities"),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(theme.spacing(12.0))
                .children(body),
        )
        .into_any_element();
    Some(panel(
        theme,
        "Capability coverage",
        "Optional integrations",
        "These capability probes summarize what extra launch and tooling features are currently available on the host.",
        vec![grid],
    ))
}

fn frame(theme: &Theme) -> gpui::Div {
    styles::surface(theme, SurfaceKind::Card)
        .apply(div())
        .flex_1()
        .min_w(theme.scaled(240.0))
        .flex()
        .flex_col()
        .gap(theme.spacing(6.0))
        .p(theme.spacing(12.0))
        .rounded(theme.length(LengthToken::RadiusMd))
}

fn skeleton(theme: &Theme) -> AnyElement {
    let bar = |width: f32| {
        div()
            .h(theme.scaled(12.0))
            .w(gpui::relative(width))
            .rounded(theme.length(LengthToken::RadiusMd))
            .bg(theme.color(ColorToken::Surface1))
    };
    frame(theme)
        .child(bar(0.5))
        .child(bar(0.3))
        .child(bar(0.8))
        .into_any_element()
}

fn tile_view(
    screen: &Entity<HostToolsScreen>,
    theme: &Theme,
    index: usize,
    tile: &CapabilityTile,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (accent, bg, border) = colors(tile.state);
    let id = |control: &str| format!("host-tools.capability.{index}.{control}");
    let mut lines = vec![capability_count_line(
        tile.required_missing,
        tile.required_total,
        "required",
    )];
    if tile.optional_total > 0 {
        lines.push(capability_count_line(
            tile.optional_missing,
            tile.optional_total,
            "optional",
        ));
    }
    let mut actions = Vec::new();
    if let Some(hint) = tile
        .install_hint
        .as_ref()
        .filter(|hint| one_line(&hint.command, MAX_COMMAND) == hint.command)
    {
        let target = screen.clone();
        let command = hint.command.clone();
        actions.push(
            button(
                theme,
                id("copy"),
                "Copy install hint",
                ButtonVariant::Ghost,
                false,
            )
            .description(
                format!(
                    "Copy install command for {}",
                    one_line(&hint.distro_family, MAX_LINE)
                )
                .into(),
            )
            .on_activate(move |_, cx| {
                HostToolsScreen::copy(&target, &command, HINT_COPIED, cx);
            })
            .build(focus, window, cx),
        );
    }
    if let Some(url) = tile.docs_url.clone() {
        let target = screen.clone();
        actions.push(
            button(theme, id("docs"), "Open docs", ButtonVariant::Ghost, false)
                .on_activate(move |_, cx| HostToolsScreen::open_docs(&target, &url, cx))
                .build(focus, window, cx),
        );
    }
    frame(theme)
        .bg(theme.color(bg))
        .border(theme.scaled(1.0))
        .border_l(theme.scaled(4.0))
        .border_color(theme.color(border))
        .child(
            div()
                .flex()
                .items_center()
                .gap(theme.spacing(8.0))
                .child(
                    div()
                        .size(theme.scaled(10.0))
                        .rounded_full()
                        .bg(theme.color(accent)),
                )
                .child(
                    styles::text(theme, TextRole::Heading)
                        .apply(div())
                        .child(one_line(&tile.label, MAX_LINE)),
                ),
        )
        .child(
            styles::text(theme, TextRole::Caption)
                .apply(div())
                .text_color(theme.color(accent))
                .child(tile.state.label().to_uppercase()),
        )
        .children(lines.into_iter().map(|line| {
            styles::text(theme, TextRole::Muted)
                .apply(div())
                .child(line)
        }))
        .when_some(tile.rationale.as_deref(), |el, rationale| {
            el.child(
                styles::text(theme, TextRole::Subtle)
                    .apply(div())
                    .italic()
                    .child(one_line(rationale, MAX_LINE)),
            )
        })
        .when(!actions.is_empty(), |el| {
            el.child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(theme.spacing(8.0))
                    .children(actions),
            )
        })
        .into_any_element()
}

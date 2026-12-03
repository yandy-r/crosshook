//! The inventory panel (Classic `HostToolInventory`): the toolbar, then the
//! loading, empty and no-match states, or the Required and Optional groups.

use crosshook_view_model::host_tools::{GroupTone, Intent};
use crosshook_view_model::onboarding::HostToolRow;
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::text::one_line;
use crosshook_widgets::theme::styles::{self, ButtonVariant, SurfaceKind, TextRole};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    div, AnyElement, App, Entity, IntoElement as _, ParentElement as _, Styled as _, Window,
};

use super::hero::panel;
use super::{card, toolbar, HostToolsScreen};
use crate::screens::discover::controls::button;

/// Longest error line shown.
const MAX_ERROR: usize = 400;

/// A centered empty state: heading, text, optional action.
fn empty_state(
    theme: &Theme,
    title: &'static str,
    text: String,
    action: Option<AnyElement>,
) -> AnyElement {
    styles::surface(theme, SurfaceKind::Inset)
        .apply(div())
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(theme.spacing(8.0))
        .min_h(theme.scaled(220.0))
        .p(theme.spacing(16.0))
        .border(theme.scaled(1.0))
        .border_dashed()
        .border_color(theme.color(ColorToken::BorderMuted))
        .child(
            styles::text(theme, TextRole::Heading)
                .apply(div())
                .child(title),
        )
        .child(
            styles::text(theme, TextRole::Muted)
                .apply(div())
                .child(text),
        )
        .children(action)
        .into_any_element()
}

/// The inventory panel.
pub(super) fn build(
    screen: &Entity<HostToolsScreen>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let mut body = Vec::new();
    let initial_error = screen
        .read(cx)
        .model
        .initial_error()
        .map(|error| one_line(&error.message, MAX_ERROR));
    if let Some(message) = initial_error {
        let target = screen.clone();
        let retry = button(
            theme,
            "host-tools.try-again",
            "Try again",
            ButtonVariant::Secondary,
            false,
        )
        .on_activate(move |_, cx| target.update(cx, |s, cx| s.send(Intent::Refresh, cx)))
        .build(focus, window, cx);
        body.push(empty_state(
            theme,
            "Unable to load host readiness",
            message,
            Some(retry),
        ));
    } else {
        body.push(toolbar::build(screen, theme, focus, window, cx));
        let (loading, total, shown) = {
            let model = &screen.read(cx).model;
            (
                model.initial_loading(),
                model.tools().len(),
                model.filtered().len(),
            )
        };
        if loading {
            body.push(empty_state(
                theme,
                "Checking host tools\u{2026}",
                "CrossHook is probing the host system for required and optional tool availability."
                    .to_owned(),
                None,
            ));
        } else if total == 0 {
            body.push(empty_state(
                theme,
                "No host tool data available",
                "CrossHook did not return any host tool checks for this snapshot yet. Try refreshing.".to_owned(),
                None,
            ));
        } else if shown == 0 {
            body.push(empty_state(
                theme,
                "No tools match these filters",
                "Clear or broaden the category, availability, or search filters to see more host tools.".to_owned(),
                None,
            ));
        } else {
            body.extend(groups(screen, theme, focus, window, cx));
        }
    }
    panel(
        theme,
        "Tool inventory",
        "Required and optional host tools",
        "Refresh detection, filter the current snapshot, and inspect individual tools without changing the underlying readiness flow.",
        body,
    )
}

/// The Required then Optional group, each drawn even when empty.
fn groups(
    screen: &Entity<HostToolsScreen>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> Vec<AnyElement> {
    // Each card is named by its row's position in the snapshot (found by
    // identity, so duplicate tool ids from an override still get distinct
    // controls).
    let (required, optional, required_tone, optional_tone) = {
        let model = &screen.read(cx).model;
        let all = model.tools();
        let groups = model.groups();
        let owned = |rows: &[&HostToolRow]| {
            rows.iter()
                .map(|row| {
                    let index = all
                        .iter()
                        .position(|other| std::ptr::eq(other, *row))
                        .unwrap_or_default();
                    (index, (*row).clone())
                })
                .collect::<Vec<_>>()
        };
        (
            owned(&groups.required),
            owned(&groups.optional),
            groups.required_tone(),
            groups.optional_tone(),
        )
    };
    let mut sections = Vec::new();
    for (title, summary, empty, tools, tone) in [
        (
            "Required tools",
            "These host tools gate core launch and runtime workflows.",
            "No required tools match the active filters.",
            required,
            required_tone,
        ),
        (
            "Optional tools",
            "These integrations improve capability coverage but do not block baseline launches.",
            "No optional tools match the active filters.",
            optional,
            optional_tone,
        ),
    ] {
        let cards: Vec<AnyElement> = tools
            .iter()
            .map(|(index, tool)| card::build(screen, theme, *index, tool, focus, window, cx))
            .collect();
        sections.push(group(theme, title, summary, empty, cards, tone));
    }
    sections
}

fn group(
    theme: &Theme,
    title: &'static str,
    summary: &'static str,
    empty: &'static str,
    cards: Vec<AnyElement>,
    tone: GroupTone,
) -> AnyElement {
    let border = match tone {
        GroupTone::Muted => ColorToken::BorderMuted,
        GroupTone::Available => ColorToken::CapabilityAvailableBorder,
        GroupTone::Degraded => ColorToken::CapabilityDegradedBorder,
        GroupTone::Unavailable => ColorToken::CapabilityUnavailableBorder,
    };
    let count = cards.len();
    let body = if cards.is_empty() {
        styles::text(theme, TextRole::Muted)
            .apply(div())
            .child(empty)
            .into_any_element()
    } else {
        div()
            .flex()
            .flex_wrap()
            .items_start()
            .gap(theme.spacing(12.0))
            .children(cards)
            .into_any_element()
    };
    styles::surface(theme, SurfaceKind::Card)
        .apply(div())
        .flex()
        .flex_col()
        .gap(theme.spacing(8.0))
        .p(theme.spacing(12.0))
        .border(theme.scaled(1.0))
        .border_color(theme.color(border))
        .child(
            div()
                .flex()
                .items_center()
                .gap(theme.spacing(8.0))
                .child(
                    styles::text(theme, TextRole::Heading)
                        .apply(div())
                        .child(title),
                )
                .child(div().flex_1())
                .child(
                    styles::text(theme, TextRole::Muted)
                        .apply(div())
                        .child(format!("{count} shown")),
                ),
        )
        .child(
            styles::text(theme, TextRole::Muted)
                .apply(div())
                .child(summary),
        )
        .child(body)
        .into_any_element()
}

//! The refresh-failed alert, the hero panel (Classic
//! `HostDelegationBanner` and `HostToolMetricsHero`) and the shared panel
//! frame and tone colors of the page.

use crosshook_view_model::host_tools::{AvailabilityTone, Intent};
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::text::one_line;
use crosshook_widgets::theme::styles::{self, ButtonVariant, SurfaceKind, TextRole, Tone};
use crosshook_widgets::theme::{ColorToken, LengthToken, Theme};
use gpui::{
    div, AnyElement, App, Entity, IntoElement as _, ParentElement as _, Styled as _, Window,
};

use super::HostToolsScreen;
use crate::screens::discover::controls::{banner, button};

/// Longest error line shown.
const MAX_ERROR: usize = 400;

/// The theme color of a metric or status tone.
pub(super) fn tone_color(theme: &Theme, tone: AvailabilityTone) -> gpui::Hsla {
    theme.color(match tone {
        AvailabilityTone::Accent => ColorToken::Accent,
        AvailabilityTone::Success => ColorToken::Success,
        AvailabilityTone::Warning => ColorToken::Warning,
        AvailabilityTone::Danger => ColorToken::Danger,
        AvailabilityTone::Subtle => ColorToken::TextSubtle,
    })
}

/// A dashboard panel (Classic `DashboardPanelSection`): eyebrow, title,
/// summary, then `body`.
pub(super) fn panel(
    theme: &Theme,
    eyebrow: &'static str,
    title: &'static str,
    summary: &'static str,
    body: Vec<AnyElement>,
) -> AnyElement {
    styles::surface(theme, SurfaceKind::Panel)
        .apply(div())
        .flex()
        .flex_col()
        .gap(theme.spacing(12.0))
        .p(theme.spacing(16.0))
        .child(
            styles::text(theme, TextRole::Eyebrow)
                .apply(div())
                .child(eyebrow),
        )
        .child(
            styles::text(theme, TextRole::Heading)
                .apply(div())
                .child(title),
        )
        .child(
            styles::text(theme, TextRole::Muted)
                .apply(div())
                .child(summary),
        )
        .children(body)
        .into_any_element()
}

/// "Host readiness refresh failed: …" with Retry, while a snapshot shows.
pub(super) fn refresh_alert(
    screen: &Entity<HostToolsScreen>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let message = screen.read(cx).model.refresh_error()?.message.clone();
    let target = screen.clone();
    let retry = button(
        theme,
        "host-tools.retry",
        "Retry",
        ButtonVariant::Secondary,
        false,
    )
    .on_activate(move |_, cx| target.update(cx, |s, cx| s.send(Intent::Refresh, cx)))
    .build(focus, window, cx);
    Some(banner(
        theme,
        Tone::Danger,
        format!(
            "Host readiness refresh failed: {}",
            one_line(&message, MAX_ERROR)
        ),
        vec![retry],
    ))
}

/// The hero panel: the host delegation note above the four metric cards.
pub(super) fn build(screen: &Entity<HostToolsScreen>, theme: &Theme, cx: &App) -> AnyElement {
    let model = &screen.read(cx).model;
    let metrics = model.metrics();
    let skeleton = model.initial_loading() && metrics.total == 0;
    let loading = model.initial_loading();
    let cards: Vec<AnyElement> = [
        (
            metrics.total,
            "Total tools".to_owned(),
            AvailabilityTone::Accent,
        ),
        (
            metrics.required_ready,
            metrics.required_label(),
            metrics.required_tone(),
        ),
        (
            metrics.capabilities_available,
            metrics.capabilities_label(),
            metrics.capabilities_tone(),
        ),
        (
            metrics.missing_required(),
            "Missing required".to_owned(),
            metrics.missing_tone(),
        ),
    ]
    .into_iter()
    .map(|(count, label, tone)| {
        metric_card(theme, (!loading).then_some(count), label, tone, skeleton)
    })
    .collect();
    let grid = div()
        .flex()
        .flex_wrap()
        .gap(theme.spacing(12.0))
        .children(cards)
        .into_any_element();
    panel(
        theme,
        "Host readiness",
        "Check runtime coverage before you launch",
        "CrossHook inspects required tools and optional capabilities on the host so you can spot missing launch dependencies early.",
        vec![delegation_note(theme), grid],
    )
}

/// Classic `HostDelegationBanner`, shown in native and Flatpak alike.
fn delegation_note(theme: &Theme) -> AnyElement {
    styles::tone(theme, Tone::Info)
        .apply(div())
        .px(theme.spacing(12.0))
        .py(theme.spacing(8.0))
        .rounded(theme.length(LengthToken::RadiusMd))
        .border(theme.scaled(1.0))
        .child(
            div()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child("Host tools are always detected on the host system."),
        )
        .child(
            "CrossHook checks the host install in both native and Flatpak environments. If you are using the Flatpak build, required tools still need to be installed on the host rather than bundled inside the sandbox.",
        )
        .into_any_element()
}

/// One metric card: the count (an em dash while loading) over its label,
/// with a left accent bar; or a skeleton without text.
fn metric_card(
    theme: &Theme,
    count: Option<usize>,
    label: String,
    tone: AvailabilityTone,
    skeleton: bool,
) -> AnyElement {
    let card = styles::surface(theme, SurfaceKind::Card)
        .apply(div())
        .flex_1()
        .min_w(theme.scaled(180.0))
        .flex()
        .flex_col()
        .gap(theme.spacing(4.0))
        .p(theme.spacing(12.0))
        .border_l(theme.scaled(4.0))
        .border_color(tone_color(theme, tone));
    if skeleton {
        let bar = |width: f32| {
            div()
                .h(theme.scaled(14.0))
                .w(gpui::relative(width))
                .rounded(theme.length(LengthToken::RadiusMd))
                .bg(theme.color(ColorToken::Surface1))
        };
        return card.child(bar(0.6)).child(bar(0.8)).into_any_element();
    }
    let count_color = if count.is_some() {
        tone_color(theme, tone)
    } else {
        theme.color(ColorToken::TextMuted)
    };
    card.child(
        div()
            .text_size(theme.scaled(30.0))
            .font_weight(gpui::FontWeight::BOLD)
            .text_color(count_color)
            .child(count.map_or_else(|| "\u{2014}".to_owned(), |count| count.to_string())),
    )
    .child(
        styles::text(theme, TextRole::Muted)
            .apply(div())
            .child(label),
    )
    .into_any_element()
}

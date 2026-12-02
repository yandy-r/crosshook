//! The Offline sub-tab's body (see `super`): the readiness section with its
//! badge, the checks, the blocking reasons, the launch-path warnings and
//! their actions, drawn from the view-model's state.
//!
//! Parity oracle: React `OfflineTabContent.tsx`, `OfflineReadinessPanel.tsx`
//! and `OfflineStatusBadge.tsx`. Classic's text glyphs (✓, !, ✕, ◌) come
//! from the icon set here.

use crosshook_view_model::launch::options::{
    OfflineBadgeKind, OfflineCheck, OfflineSeverity, OfflineTabState,
    TRAINER_HASH_COMMUNITY_MISMATCH, TRAINER_HASH_MISMATCH,
};
use crosshook_view_model::launch::preview::Severity;
use crosshook_view_model::launch::warnings::LaunchWarning;
use crosshook_widgets::focus::{A11y, FocusId, FocusLayer, Focusable, Role, Zone};
use crosshook_widgets::icons::Icon;
use crosshook_widgets::text::one_line;
use crosshook_widgets::theme::styles::{self, ButtonSize, ButtonVariant, IconSize, TextRole, Tone};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, App, Entity, InteractiveElement as _,
    IntoElement, ParentElement as _, StatefulInteractiveElement as _, Styled as _, Window,
};

use super::OfflineTab;
use crate::screens::launch::subtabs::section::{
    list, list_item, observed, status_line, text_line, Section,
};

/// Focus id prefix of the Offline tab's controls; the section is
/// `launch.options.offline.section`, the badge `launch.options.offline.badge`.
pub const PREFIX: &str = "launch.options.offline";

/// Longest message or help line drawn (Classic's lines wrap; one line here).
const LINE_MAX: usize = 240;

fn id(suffix: impl AsRef<str>) -> FocusId {
    let suffix = suffix.as_ref();
    FocusId::new(format!("{PREFIX}.{suffix}"))
}

/// The Offline tab's section, with `chip` in the header's actions slot.
pub(crate) fn build(
    tab: &Entity<OfflineTab>,
    chip: Option<AnyElement>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let state = tab.read(cx).state();
    let report = state.report();
    let loading = state.is_loading();
    let error = state.error();
    let mut section = Section::new(
        "launch.options.offline.section",
        "Offline",
        "Offline Readiness",
    )
    .heading_after(heading_after(theme, state))
    .actions(chip);
    if let Some(error) = error {
        section = section.body(status_line(
            theme,
            "launch.options.offline.error",
            &one_line(&error.message, LINE_MAX),
        ));
    }
    if loading && report.is_none() {
        section = section.body(status_line(
            theme,
            "launch.options.offline.loading",
            "Loading offline readiness…",
        ));
    }
    if let Some(report) = report {
        if !report.blocking_reasons.is_empty() {
            section = section
                .body(text_line(theme, TextRole::Body, "Blocking reasons"))
                .body(list(
                    theme,
                    "launch.options.offline.blocking",
                    "Blocking reasons",
                    report
                        .blocking_reasons
                        .iter()
                        .enumerate()
                        .map(|(index, reason)| {
                            list_item(
                                theme,
                                format!("{PREFIX}.blocking.{index}"),
                                vec![text_line(
                                    theme,
                                    TextRole::Muted,
                                    &one_line(reason, LINE_MAX),
                                )
                                .into_any_element()],
                            )
                        })
                        .collect(),
                ));
        }
        if !report.checks.is_empty() {
            section = section.body(list(
                theme,
                "launch.options.offline.checks",
                "Offline readiness checks",
                report
                    .checks
                    .iter()
                    .enumerate()
                    .map(|(index, check)| check_item(theme, index, check))
                    .collect(),
            ));
        }
        if !loading {
            section = section.body(text_line(
                theme,
                TextRole::Muted,
                &format!("Checked {}", report.checked_at),
            ));
        }
    }
    let warnings = state.warnings().to_vec();
    if !warnings.is_empty() {
        let weak = tab.downgrade();
        section = section.body(list(
            theme,
            "launch.options.offline.warnings",
            "Launch path warnings",
            warnings
                .iter()
                .enumerate()
                .map(|(index, warning)| {
                    warning_item(theme, index, warning, &weak, focus, window, cx)
                })
                .collect(),
        ));
    }
    section.build(theme)
}

/// The readiness badge and, once a report is on screen and no check runs, the
/// readiness state (Classic `headingAfter`).
fn heading_after(theme: &Theme, state: &OfflineTabState) -> AnyElement {
    let mut row = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(theme.spacing(10.0));
    row = row.child(readiness_badge(theme, state));
    if let Some(report) = state.report().filter(|_| !state.is_loading()) {
        row = row.child(text_line(
            theme,
            TextRole::Muted,
            &crosshook_view_model::launch::options::readiness_state_text(&report.readiness_state),
        ));
    }
    row.into_any_element()
}

/// Classic's border and background of the badge kind.
fn badge_colours(kind: OfflineBadgeKind) -> (ColorToken, f32) {
    match kind {
        OfflineBadgeKind::Computing => (ColorToken::Accent, 0.18),
        OfflineBadgeKind::Ready => (ColorToken::OfflineReady, 0.22),
        OfflineBadgeKind::Partial => (ColorToken::OfflinePartial, 0.22),
        OfflineBadgeKind::NotReady => (ColorToken::OfflineNotReady, 0.22),
        OfflineBadgeKind::Unknown => (ColorToken::OfflineUnknown, 0.18),
    }
}

/// The readiness badge (`OfflineStatusBadge`): label, score, the token colour
/// of its kind as border over a faint fill, named by its accessible text.
fn readiness_badge(theme: &Theme, state: &OfflineTabState) -> AnyElement {
    let badge = state.badge();
    let computing = badge.kind() == OfflineBadgeKind::Computing;
    let (token, fill) = badge_colours(badge.kind());
    let rgba = theme.rgba(token);
    let background: gpui::Hsla = gpui::Rgba { a: fill, ..rgba }.into();
    let label = styles::text(theme, TextRole::Caption)
        .apply(div())
        .font_weight(gpui::FontWeight::BOLD)
        .child(badge.label().to_owned());
    let badge = div()
        .id(format!("{PREFIX}.badge"))
        .role(gpui::Role::Status)
        .aria_label(badge.a11y_label())
        .debug_selector(|| format!("{PREFIX}.badge"))
        .flex()
        .items_center()
        .gap(theme.spacing(8.0))
        .min_h(theme.scaled(32.0))
        .px(theme.spacing(12.0))
        .rounded(theme.scaled(999.0))
        .border(theme.scaled(1.0))
        .border_color(theme.color(token))
        .bg(background)
        // A static mark while computing: no infinite animation.
        .when(computing, |el| {
            el.child(styles::icon(theme, Icon::RefreshCw, IconSize::Sm, token))
        })
        .child(label)
        .children(badge.score().map(|score| {
            styles::text(theme, TextRole::Muted)
                .apply(div())
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(score.to_string())
        }));
    observed(badge).into_any_element()
}

/// The check mark of a severity, from the icon set (Classic ✓, !, ✕).
fn check_icon(severity: OfflineSeverity) -> (Icon, Tone) {
    match severity {
        OfflineSeverity::Error => (Icon::CircleX, Tone::Danger),
        OfflineSeverity::Warning => (Icon::TriangleAlert, Tone::Warning),
        OfflineSeverity::Info => (Icon::Info, Tone::Info),
    }
}

fn severity_badge(theme: &Theme, id_suffix: &str, label: &str, tone: Tone) -> AnyElement {
    let pill = styles::tone(theme, tone)
        .apply(div())
        .debug_selector(move || format!("badge:{label}"))
        .min_h(theme.scaled(24.0))
        .px(theme.spacing(10.0))
        .rounded(theme.scaled(999.0))
        .child(
            styles::text(theme, TextRole::Caption)
                .apply(div())
                .font_weight(gpui::FontWeight::BOLD)
                .child(label.to_owned()),
        );
    observed(
        div()
            .id(format!("{PREFIX}.{id_suffix}"))
            .role(gpui::Role::Status)
            .aria_label(label.to_owned())
            .child(pill),
    )
    .into_any_element()
}

/// One readiness check: the mark, the severity label, `{field}: {message}`,
/// then its path and remediation lines.
fn check_item(theme: &Theme, index: usize, check: &OfflineCheck) -> AnyElement {
    let (icon, tone) = check_icon(check.severity);
    let mut lines = div().flex().flex_col().gap(theme.spacing(2.0)).child(
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(theme.spacing(8.0))
            .child(severity_badge(
                theme,
                &format!("check.{index}.badge"),
                check.severity.label(),
                tone,
            ))
            .child(text_line(
                theme,
                TextRole::Body,
                &one_line(&format!("{}: {}", check.field, check.message), LINE_MAX),
            )),
    );
    if let Some(path) = &check.path {
        lines = lines.child(text_line(theme, TextRole::Muted, &one_line(path, LINE_MAX)));
    }
    if let Some(remediation) = &check.remediation {
        lines = lines.child(text_line(
            theme,
            TextRole::Muted,
            &one_line(remediation, LINE_MAX),
        ));
    }
    list_item(
        theme,
        format!("{PREFIX}.check.{index}"),
        vec![div()
            .flex()
            .items_start()
            .gap(theme.spacing(10.0))
            .child(styles::icon(theme, icon, IconSize::Sm, tone_color(tone)))
            .child(lines)
            .into_any_element()],
    )
}

fn tone_color(tone: Tone) -> ColorToken {
    match tone {
        Tone::Danger => ColorToken::Danger,
        Tone::Warning => ColorToken::Warning,
        Tone::Success => ColorToken::Success,
        Tone::Accent | Tone::Info => ColorToken::Info,
        Tone::Neutral => ColorToken::TextMuted,
    }
}

/// Classic shows the severity as it is written on the wire.
fn severity_label(severity: Severity) -> &'static str {
    match severity {
        Severity::Fatal => "fatal",
        Severity::Warning => "warning",
        Severity::Info => "info",
    }
}

fn severity_tone(severity: Severity) -> Tone {
    match severity {
        Severity::Fatal => Tone::Danger,
        Severity::Warning => Tone::Warning,
        Severity::Info => Tone::Info,
    }
}

/// One launch-path warning: the severity badge, the message, the help and,
/// for the trainer-hash warnings, their action.
fn warning_item(
    theme: &Theme,
    index: usize,
    warning: &LaunchWarning,
    weak: &gpui::WeakEntity<OfflineTab>,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let mut item = div().flex().flex_col().gap(theme.spacing(2.0)).child(
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(theme.spacing(8.0))
            .child(severity_badge(
                theme,
                &format!("warning.{index}.badge"),
                severity_label(warning.severity),
                severity_tone(warning.severity),
            ))
            .child(text_line(
                theme,
                TextRole::Body,
                &one_line(&warning.message, LINE_MAX),
            )),
    );
    if !warning.help.trim().is_empty() {
        item = item.child(text_line(
            theme,
            TextRole::Muted,
            &one_line(&warning.help, LINE_MAX),
        ));
    }
    let code = warning.code.as_deref();
    let busy = weak
        .upgrade()
        .is_some_and(|tab| tab.read(cx).state().is_hash_busy());
    match code {
        Some(TRAINER_HASH_MISMATCH) => {
            let weak = weak.clone();
            item = item.child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(theme.spacing(8.0))
                    .child(button(
                        theme,
                        id(format!("warning.{index}.update")),
                        if busy {
                            "Updating…"
                        } else {
                            "Update stored hash"
                        },
                        !busy,
                        move |_, cx| {
                            weak.update(cx, super::OfflineTab::update_stored_hash).ok();
                        },
                        focus,
                        window,
                        cx,
                    )),
            );
        }
        Some(TRAINER_HASH_COMMUNITY_MISMATCH) => {
            let weak = weak.clone();
            item = item.child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(theme.spacing(8.0))
                    .child(button(
                        theme,
                        id(format!("warning.{index}.dismiss")),
                        "Dismiss",
                        true,
                        move |_, cx| {
                            weak.update(cx, super::OfflineTab::dismiss_community_warning)
                                .ok();
                        },
                        focus,
                        window,
                        cx,
                    )),
            );
        }
        _ => {}
    }
    list_item(
        theme,
        format!("{PREFIX}.warning.{index}"),
        vec![item.into_any_element()],
    )
}

/// A secondary compact button registered with the focus layer.
fn button(
    theme: &Theme,
    id: FocusId,
    label: &str,
    enabled: bool,
    on_activate: impl Fn(&mut Window, &mut App) + 'static,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let face = styles::button(theme, ButtonVariant::Secondary, ButtonSize::Compact)
        .apply(div())
        .flex()
        .items_center()
        .when(!enabled, |face| face.opacity(0.5))
        .child(label.to_owned());
    Focusable::new(
        id,
        Zone::Content,
        A11y::new(Role::Button, label.to_owned()),
        face,
    )
    .disabled(!enabled)
    .on_activate(on_activate)
    .build(focus, window, cx)
}

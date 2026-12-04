//! Offline readiness in the selected profile's details (Classic `OfflineReadinessPanel`):
//! the badge, which opens the offline trainer dialog, then the blocking reasons and the
//! individual checks.

use crosshook_view_model::health::offline::{badge_aria, badge_text, OfflineReport, UNCACHED_NOTE};
use crosshook_view_model::health::Severity;
use crosshook_widgets::focus::{A11y, FocusLayer, Role};
use crosshook_widgets::text::sanitize;
use crosshook_widgets::theme::styles::{self, TextRole};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    div, AnyElement, App, Div, Entity, InteractiveElement as _, IntoElement as _,
    ParentElement as _, StatefulInteractiveElement as _, Styled as _, Window,
};

use super::view::{action, muted};
use super::HealthScreen;

/// Focus id of the offline badge in the details.
pub const BADGE_ID: &str = "health.offline.badge";

/// Longest check or reason text drawn.
const TEXT_CHARS: usize = 300;

/// Draws `report`'s offline readiness for profile `name`.
pub(super) fn build(
    screen: &Entity<HealthScreen>,
    theme: &Theme,
    name: &str,
    report: &OfflineReport,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let trainer = screen
        .read(cx)
        .vm
        .trainer_type(&report.trainer_type)
        .map(|entry| entry.display_name.clone());
    let profile = name.to_owned();
    let badge = action(
        theme,
        screen,
        BADGE_ID,
        badge_text(Some(report), false).into(),
        A11y::new(
            Role::Button,
            format!("{}. Show offline trainer info", badge_aria(Some(report))),
        ),
        false,
        move |s, _, cx| s.open_trainer_info(profile.clone(), cx),
    )
    .build(focus, window, cx);
    let trainer = trainer.unwrap_or_else(|| sanitize(&report.trainer_type, 40, "unknown"));
    let mut facts = vec![format!(
        "Trainer type: {}",
        sanitize(&trainer, 60, "unknown")
    )];
    if !report.readiness_state.is_empty() {
        facts.push(format!(
            "State: {}",
            sanitize(&report.readiness_state, 40, "")
        ));
    }
    if !report.checked_at.is_empty() {
        facts.push(format!("Checked: {}", sanitize(&report.checked_at, 40, "")));
    }
    let reasons = (!report.blocking_reasons.is_empty()).then(|| {
        div()
            .flex()
            .flex_col()
            .child(
                styles::text(theme, TextRole::Body)
                    .apply(div())
                    .child("Blocking"),
            )
            .children(
                report
                    .blocking_reasons
                    .iter()
                    .map(|reason| muted(theme, format!("• {}", sanitize(reason, TEXT_CHARS, "")))),
            )
    });
    div()
        .id("health.offline")
        .debug_selector(|| "health.offline".to_owned())
        .role(gpui::Role::Group)
        .aria_label("Offline readiness")
        .flex()
        .flex_col()
        .gap(theme.spacing(6.0))
        .child(
            styles::text(theme, TextRole::Body)
                .apply(div())
                .child("Offline readiness"),
        )
        .child(div().flex().child(badge))
        .child(muted(theme, facts.join(" · ")))
        .children(report.uncached.then(|| muted(theme, UNCACHED_NOTE)))
        .children(reasons)
        .children(report.checks.iter().map(|check| check_line(theme, check)))
        .into_any_element()
}

fn check_line(theme: &Theme, check: &crosshook_view_model::health::Issue) -> Div {
    let tone = match check.severity {
        Severity::Error => ColorToken::Danger,
        Severity::Warning => ColorToken::Warning,
        Severity::Info => ColorToken::TextMuted,
    };
    let mut text = sanitize(&check.message, TEXT_CHARS, "");
    if !check.remediation.is_empty() {
        text = format!("{text} {}", sanitize(&check.remediation, TEXT_CHARS, ""));
    }
    div()
        .pl(theme.spacing(8.0))
        .border_l_2()
        .border_color(theme.color(tone))
        .child(text)
}

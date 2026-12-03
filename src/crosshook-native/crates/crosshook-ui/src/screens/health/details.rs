//! The selected profile's details under the table: launch facts, every issue with its
//! remediation, and a per-profile re-check.

use crosshook_view_model::health::{HealthIntent, Report, Severity, Status};
use crosshook_widgets::focus::{A11y, FocusLayer, Role};
use crosshook_widgets::text::sanitize;
use crosshook_widgets::theme::styles::{self, TextRole};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, App, Div, Entity, InteractiveElement as _,
    IntoElement as _, ParentElement as _, StatefulInteractiveElement as _, Styled as _, Window,
};

use super::view::{action, muted};
use super::HealthScreen;
use crate::format::format_relative_time;

/// Draws `report`'s details.
pub(super) fn build(
    screen: &Entity<HealthScreen>,
    theme: &Theme,
    report: &Report,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (rechecking, readiness) = {
        let vm = &screen.read(cx).vm;
        (
            vm.is_rechecking(&report.name),
            crosshook_view_model::health::offline::merged(report, vm.offline_for(&report.name)),
        )
    };
    // Classic shows offline readiness first, when the profile has one.
    let offline = readiness
        .map(|r| super::offline::build(screen, theme, &report.name, &r, focus, window, cx));
    let name = report.name.clone();
    let label: gpui::SharedString = if rechecking {
        "Checking…"
    } else {
        "Re-check"
    }
    .into();
    let recheck = action(
        theme,
        screen,
        "health.recheck",
        label,
        A11y::new(
            Role::Button,
            format!("Re-check {}", sanitize(&name, 80, "profile")),
        ),
        rechecking,
        move |s, _, cx| s.send(HealthIntent::Recheck(name.clone()), cx),
    )
    .build(focus, window, cx);
    let fix = (report.status != Status::Healthy).then(|| {
        let name = report.name.clone();
        action(
            theme,
            screen,
            "health.fix",
            "Fix".into(),
            A11y::new(
                Role::Button,
                format!("Fix {}", sanitize(&name, 80, "profile")),
            ),
            false,
            move |s, window, cx| s.fix(name.clone(), window, cx),
        )
        .build(focus, window, cx)
    });
    let mut meta = vec![format!(
        "Launch Method: {}",
        sanitize(&report.launch_method, 40, "")
    )];
    if let Some(m) = &report.metadata {
        if let Some(last) = &m.last_success {
            meta.push(format!(
                "Last Success: {}",
                format_relative_time(last, chrono::Local::now().fixed_offset())
            ));
        }
        if m.failure_count_30d > 0 {
            meta.push(format!("Failures (30d): {}", m.failure_count_30d));
        }
        if m.is_favorite {
            meta.push("★ Favorite".to_owned());
        }
        if m.is_community_import {
            meta.push("Community".to_owned());
        }
    }
    let issues: Vec<Div> = if report.issues.is_empty() {
        vec![muted(theme, "No issues found.")]
    } else {
        report
            .issues
            .iter()
            .map(|issue| {
                let tone = match issue.severity {
                    Severity::Error => ColorToken::Danger,
                    Severity::Warning => ColorToken::Warning,
                    Severity::Info => ColorToken::TextMuted,
                };
                div()
                    .flex()
                    .flex_col()
                    .pl(theme.spacing(8.0))
                    .border_l_2()
                    .border_color(theme.color(tone))
                    .child(
                        styles::text(theme, TextRole::Body)
                            .apply(div())
                            .child(sanitize(&issue.field, 120, "")),
                    )
                    .when(!issue.path.is_empty(), |el| {
                        el.child(
                            styles::text(theme, TextRole::Mono)
                                .apply(div())
                                .child(sanitize(&issue.path, 240, "")),
                        )
                    })
                    .child(div().child(sanitize(&issue.message, 400, "")))
                    .when(!issue.remediation.is_empty(), |el| {
                        el.child(muted(theme, sanitize(&issue.remediation, 400, "")))
                    })
            })
            .collect()
    };
    div()
        .id("health.details")
        .debug_selector(|| "health.details".to_owned())
        .role(gpui::Role::Region)
        .aria_label(format!("{} details", sanitize(&report.name, 80, "Profile")))
        .flex()
        .flex_col()
        .gap(theme.spacing(8.0))
        .p(theme.spacing(12.0))
        .rounded(theme.spacing(8.0))
        .border_1()
        .border_color(theme.color(ColorToken::BorderMuted))
        .child(
            styles::text(theme, TextRole::Heading)
                .apply(div())
                .child(sanitize(&report.name, 80, "Unnamed profile")),
        )
        .child(muted(theme, meta.join(" · ")))
        .children(offline)
        .children(issues)
        .child(
            div()
                .flex()
                .gap(theme.spacing(8.0))
                .child(recheck)
                .children(fix),
        )
        .into_any_element()
}

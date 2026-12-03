//! The supporting signals under the table (Classic `IssueBreakdownPanel`,
//! `RecentFailuresPanel`, `LauncherDriftPanel`, `CommunityImportHealthPanel`), each a
//! collapsible section.

use std::rc::Rc;
use std::sync::Arc;

use crosshook_view_model::health::signals::{
    community_follow_up, issue_breakdown, launcher_drift, missing_proton_count, recent_failures,
    Category, RecentFailure,
};
use crosshook_view_model::health::{Report, Summary};
use crosshook_widgets::collapsible::CollapsibleSection;
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::text::sanitize;
use crosshook_widgets::theme::styles::{self, TextRole, Tone};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    div, px, relative, AnyElement, App, Div, Entity, IntoElement as _, ParentElement as _,
    Styled as _, Window,
};

use super::table::status_text;
use super::view::muted;
use super::HealthScreen;
use crate::format::format_relative_time;

/// The panels, in page order.
pub const COUNT: usize = 4;
/// Classic opens only the issue breakdown.
pub const OPEN_BY_DEFAULT: [bool; COUNT] = [true, false, false, false];
const IDS: [&str; COUNT] = [
    "health.panel.issues",
    "health.panel.failures",
    "health.panel.drift",
    "health.panel.community",
];
const TITLES: [&str; COUNT] = [
    "Issue breakdown",
    "Recent failures",
    "Launcher drift",
    "Community import health",
];

/// The rollups behind the panels and Fix Proton Paths, computed when the rows change
/// rather than on every frame.
#[derive(Debug, Default)]
pub struct Rollups {
    categories: Vec<Category>,
    total_issues: usize,
    failures: Vec<RecentFailure>,
    drift: Vec<(String, String)>,
    community: Vec<Arc<Report>>,
    /// Profiles with a stale Proton path.
    pub missing_proton: usize,
}

impl Rollups {
    /// The rollups of `summary` (the failures panel includes the unknown-profile
    /// sentinel, like Classic) and of the table `rows`.
    pub fn of(summary: Option<&Summary>, rows: &[Arc<Report>]) -> Self {
        let (categories, total_issues) = issue_breakdown(rows);
        Self {
            categories,
            total_issues,
            failures: summary.map(recent_failures).unwrap_or_default(),
            drift: launcher_drift(rows),
            community: community_follow_up(rows),
            missing_proton: missing_proton_count(rows),
        }
    }
}

/// Draws both "Supporting signals" groups.
pub fn build(
    screen: &Entity<HealthScreen>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let view = screen.read(cx);
    let open = view.panels_open;
    let rollups: Rc<Rollups> = view.rollups.clone();
    let mut sections: Vec<AnyElement> = Vec::with_capacity(COUNT);
    for index in 0..COUNT {
        let weak = screen.downgrade();
        let (rollups, body_theme) = (rollups.clone(), theme.clone());
        sections.push(
            CollapsibleSection::new(IDS[index], TITLES[index])
                .expanded(open[index])
                .on_toggle(move |next, _, cx| {
                    _ = weak.update(cx, |screen, cx| {
                        screen.panels_open[index] = next;
                        cx.notify();
                    });
                })
                // Built only while open.
                .body(move |_, _, _| {
                    let theme = &body_theme;
                    match index {
                        0 => issues_body(theme, &rollups),
                        1 => failures_body(theme, &rollups),
                        2 => drift_body(theme, &rollups),
                        _ => community_body(theme, &rollups),
                    }
                    .into_any_element()
                })
                .build(focus, window, cx),
        );
    }
    let mut sections = sections.into_iter();
    let group = |eyebrow: &str, title: &'static str, description: &'static str| {
        super::view::heading(theme, eyebrow, title, description)
    };
    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(10.0))
        .child(group(
            "Supporting signals",
            "Issue categories and recent failures",
            "Use these rollups to prioritize broad profile issues before drilling into \
             individual rows.",
        ))
        .children(sections.by_ref().take(2))
        .child(group(
            "Supporting signals",
            "Launcher drift and imported profile follow-up",
            "Track exported launcher drift and community-imported profiles that still need \
             system-specific cleanup.",
        ))
        .children(sections)
        .into_any_element()
}

fn list(theme: &Theme) -> Div {
    div().flex().flex_col().gap(theme.spacing(6.0))
}

fn line(theme: &Theme, name: &str, detail: impl Into<gpui::SharedString>) -> Div {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(theme.spacing(8.0))
        .child(
            styles::text(theme, TextRole::Body)
                .apply(div())
                .child(sanitize(name, 80, "Unnamed profile")),
        )
        .child(
            styles::tone(theme, Tone::Neutral)
                .apply(div())
                .px(theme.spacing(8.0))
                .rounded_full()
                .child(detail.into()),
        )
}

fn issues_body(theme: &Theme, rollups: &Rollups) -> Div {
    let (categories, total) = (&rollups.categories, rollups.total_issues);
    if categories.is_empty() {
        return list(theme).child(muted(
            theme,
            if total == 0 {
                "No issues found across all profiles."
            } else {
                "No actionable issues in this summary. Informational checks (including offline \
                 readiness notes) are excluded here — expand a profile row to see full details."
            },
        ));
    }
    let max = categories.first().map_or(1, |c| c.count.max(1));
    list(theme).children(categories.iter().map(|category| {
        let share = category.count as f32 / max as f32;
        div()
            .flex()
            .flex_col()
            .gap(theme.spacing(2.0))
            .child(line(theme, category.label, category.count.to_string()))
            .child(
                div()
                    .h(px(4.))
                    .w_full()
                    .rounded_full()
                    .bg(theme.color(ColorToken::BorderMuted))
                    .child(
                        div()
                            .h_full()
                            .w(relative(share))
                            .rounded_full()
                            .bg(theme.color(ColorToken::Accent)),
                    ),
            )
    }))
}

fn failures_body(theme: &Theme, rollups: &Rollups) -> Div {
    let rows = &rollups.failures;
    if rows.is_empty() {
        return list(theme).child(muted(theme, "No profiles with recent launch failures."));
    }
    let now = chrono::Local::now().fixed_offset();
    list(theme).children(rows.iter().map(|row| {
        let plural = if row.failures == 1 { "" } else { "s" };
        let last = match &row.last_success {
            Some(value) => format!("Last success {}", format_relative_time(value, now)),
            None => "No successful launches recorded".to_owned(),
        };
        div()
            .flex()
            .flex_col()
            .child(line(
                theme,
                &row.name,
                format!("{} failure{plural} (30d)", row.failures),
            ))
            .child(muted(theme, last))
    }))
}

fn drift_body(theme: &Theme, rollups: &Rollups) -> Div {
    let drift = &rollups.drift;
    if drift.is_empty() {
        return list(theme).child(muted(theme, "All exported launchers are current."));
    }
    list(theme).children(
        drift
            .iter()
            .map(|(name, message)| line(theme, name, sanitize(message, 80, ""))),
    )
}

fn community_body(theme: &Theme, rollups: &Rollups) -> Div {
    let follow_up = &rollups.community;
    if follow_up.is_empty() {
        return list(theme).child(muted(theme, "All community-imported profiles are healthy."));
    }
    list(theme)
        .child(muted(
            theme,
            "Imported profiles often need path adjustments for your system.",
        ))
        .children(follow_up.iter().map(|report| {
            let count = report.issues.len();
            let plural = if count == 1 { "" } else { "s" };
            line(theme, &report.name, status_text(report.status))
                .child(muted(theme, format!("{count} issue{plural}")))
        }))
}

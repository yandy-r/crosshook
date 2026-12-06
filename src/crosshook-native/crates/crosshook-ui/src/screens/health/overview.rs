//! The overview: summary cards (with Classic's trends against the cached snapshots)
//! and the status pills.

use crosshook_view_model::health::signals::{card_trend, Trend};
use crosshook_view_model::health::Status;
use crosshook_widgets::skeleton::Skeleton;
use crosshook_widgets::theme::styles::{self, TextRole, Tone};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    div, AnyElement, App, InteractiveElement as _, IntoElement as _, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _,
};

use super::view::muted;
use super::HealthScreen;
use crate::format::format_relative_time;

pub(super) fn cards(theme: &Theme, view: &HealthScreen, cx: &App) -> AnyElement {
    let vm = &view.vm;
    let row = div()
        .id("health.cards")
        .debug_selector(|| "health.cards".to_owned())
        .flex()
        .flex_wrap()
        .gap(theme.spacing(12.0));
    if vm.loading() && vm.summary().is_none() {
        // Static under reduced motion (the skeleton checks it).
        return row
            .children((0..4).map(|i| {
                Skeleton::card(gpui::ElementId::NamedInteger(
                    "health.card.skeleton".into(),
                    i,
                ))
                .size(theme.scaled(160.), theme.scaled(72.))
                .lines(2)
                .build(theme, cx)
            }))
            .into_any_element();
    }
    let summary = vm.summary();
    let value = |pick: fn(&crosshook_view_model::health::Summary) -> usize| {
        summary.map_or_else(|| "—".to_owned(), |s| pick(s).to_string())
    };
    let cards = [
        ("Total", value(|s| s.total), ColorToken::Accent, None),
        (
            "Healthy",
            value(|s| s.healthy),
            ColorToken::Success,
            Some(Status::Healthy),
        ),
        (
            "Stale",
            value(|s| s.stale),
            ColorToken::Warning,
            Some(Status::Stale),
        ),
        (
            "Broken",
            value(|s| s.broken),
            ColorToken::Danger,
            Some(Status::Broken),
        ),
    ];
    row.children(cards.into_iter().map(|(label, value, accent, status)| {
        // Classic `cardTrends`: more healthy (or fewer stale/broken) is good news.
        let trend = status.zip(summary).and_then(|(status, summary)| {
            let trend = card_trend(summary, vm.cached(), status)?;
            let good = (trend == Trend::Up) == (status == Status::Healthy);
            Some((trend, good))
        });
        let id = format!("health.card.{}", label.to_lowercase());
        div()
            .id(gpui::SharedString::from(id.clone()))
            .debug_selector(move || id.clone())
            .role(gpui::Role::Group)
            .aria_label(match trend {
                Some((Trend::Up, _)) => format!("{label}: {value}, trending up"),
                Some((Trend::Down, _)) => format!("{label}: {value}, trending down"),
                None => format!("{label}: {value}"),
            })
            .min_w(theme.scaled(140.))
            .flex()
            .flex_col()
            .px(theme.spacing(12.0))
            .py(theme.spacing(8.0))
            .rounded(theme.spacing(8.0))
            .border_1()
            .border_color(theme.color(ColorToken::BorderMuted))
            .bg(theme.color(ColorToken::Surface))
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap(theme.spacing(4.0))
                    .child(
                        styles::text(theme, TextRole::Title)
                            .apply(div())
                            .text_color(theme.color(accent))
                            .child(value),
                    )
                    .children(trend.map(|(trend, good)| {
                        div()
                            .text_color(theme.color(if good {
                                ColorToken::Success
                            } else {
                                ColorToken::Danger
                            }))
                            .child(if trend == Trend::Up { "↑" } else { "↓" })
                    })),
            )
            .child(muted(theme, label))
    }))
    .into_any_element()
}

pub(super) fn status_pills(theme: &Theme, view: &HealthScreen, cx: &App) -> AnyElement {
    let vm = &view.vm;
    let mut pills: Vec<String> = Vec::new();
    if vm.loading() {
        pills.push("Checking profile health…".to_owned());
    }
    match vm.summary() {
        Some(summary) => {
            if !summary.validated_at.is_empty() {
                pills.push(format!(
                    "Last checked {}",
                    format_relative_time(
                        &summary.validated_at,
                        chrono::Local::now().fixed_offset()
                    )
                ));
            }
            if summary.broken == 0 && summary.stale == 0 && summary.total > 0 {
                pills.push("All profiles are currently healthy".to_owned());
            }
        }
        None if !vm.cached().is_empty() => {
            pills.push("Showing cached results while refreshing".to_owned());
        }
        None => {}
    }
    if pills.is_empty() {
        return div().into_any_element();
    }
    const ID: &str = "health.pills";
    let row = div()
        .id(ID)
        .role(gpui::Role::Status)
        .aria_label(pills.join(". "))
        .flex()
        .flex_wrap()
        .gap(theme.spacing(6.0))
        .children(pills.into_iter().map(|text| {
            styles::tone(theme, Tone::Neutral)
                .apply(div())
                .px(theme.spacing(8.0))
                .rounded_full()
                .child(text)
        }));
    #[cfg(any(test, feature = "test-support"))]
    crosshook_widgets::a11y::snapshot::record_element(ID.to_owned(), None, &row, false, cx);
    #[cfg(not(any(test, feature = "test-support")))]
    let _ = cx;
    row.into_any_element()
}

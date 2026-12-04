//! Ultrawide context rail. The seven bars are ordinary styled quads.

use crosshook_view_model::library::activity::ActivityDay;
use crosshook_view_model::library::LibraryIntent;
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    div, AnyElement, App, Div, Entity, InteractiveElement as _, IntoElement as _,
    ParentElement as _, StatefulInteractiveElement as _, Styled as _, Window,
};

use super::inspector::{action_button, frame, launch_row, muted, section};
use super::LibraryScreen;

pub(crate) fn build(
    screen: &Entity<LibraryScreen>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let view = screen.read(cx);
    let scroll = view.rails.context_scroll.clone();
    focus.track_scroll(&scroll, |id| id.as_str().starts_with("library.pin."));
    let mut readiness = section(theme, "Host readiness");
    readiness = match &view.rails.selection.readiness {
        Some(Ok(status)) => readiness.child(muted(
            theme,
            format!(
                "Checks {} · Critical failures {} · Warnings {}",
                status.total, status.critical_failures, status.warnings
            ),
        )),
        Some(Err(error)) => readiness.child(muted(theme, error.message.clone())),
        None => readiness.child(muted(theme, "Checking host readiness…")),
    };
    let pins: Vec<_> = view.vm.favorites().map(|card| card.name.clone()).collect();
    let (activity, sessions) = history_sections(view, theme, cx);
    let mut pinned = section(theme, "Pinned profiles");
    if pins.is_empty() {
        pinned = pinned.child(muted(
            theme,
            "Favorite games from the Library to show them here.",
        ));
    }
    for name in pins {
        let target = screen.clone();
        pinned = pinned.child(
            action_button(theme, format!("library.pin.{name}"), name.clone(), true)
                .on_activate(move |_, cx| {
                    target.update(cx, |view, cx| {
                        view.send(LibraryIntent::Select(Some(name.clone())), cx);
                        if let Some(index) = view.vm.selected_index() {
                            view.list_state().scroll_to(index);
                        }
                    });
                })
                .build(focus, window, cx),
        );
    }
    frame(theme, "library.context-rail", "Library context")
        .track_scroll(&scroll)
        .child(section(theme, "Context"))
        .child(readiness)
        .child(pinned)
        .child(activity)
        .child(sessions)
        .into_any_element()
}

fn history_sections(view: &LibraryScreen, theme: &Theme, cx: &App) -> (Div, Div) {
    let activity = section(theme, "7-day activity");
    let sessions = section(theme, "Recent successful sessions");
    let Some(card) = view.vm.selected() else {
        return (
            activity.child(muted(theme, "Select a profile to see launch activity.")),
            sessions.child(muted(
                theme,
                "Select a profile to see recent successful sessions.",
            )),
        );
    };
    let data = &view.rails.selection;
    match data
        .history
        .as_ref()
        .filter(|_| data.name() == Some(&card.name))
    {
        Some(Ok(history)) => {
            let first = history.days[0].date;
            let last = history.days[6].date;
            let rows: Vec<_> = history
                .rows
                .iter()
                .filter(|row| {
                    row.status == "succeeded"
                        && row
                            .local_date
                            .is_some_and(|date| (first..=last).contains(&date))
                })
                .take(5)
                .collect();
            let sessions = if rows.is_empty() {
                sessions.child(muted(theme, "No successful launches in the last 7 days."))
            } else {
                sessions.children(rows.into_iter().map(|row| launch_row(theme, row)))
            };
            (activity.child(chart(theme, &history.days, cx)), sessions)
        }
        Some(Err(error)) => (
            activity.child(muted(theme, error.message.clone())),
            sessions.child(muted(theme, error.message.clone())),
        ),
        None => (
            activity.child(muted(theme, "Loading activity…")),
            sessions.child(muted(theme, "Loading sessions…")),
        ),
    }
}

fn chart(theme: &Theme, days: &[ActivityDay; 7], cx: &App) -> AnyElement {
    let scale = days
        .iter()
        .map(|day| day.launches)
        .max()
        .unwrap_or(0)
        .max(1) as f32;
    let summary = days
        .iter()
        .map(|day| {
            format!(
                "{} {} {}",
                day.weekday(),
                day.launches,
                if day.launches == 1 {
                    "launch"
                } else {
                    "launches"
                }
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    let bars = days.iter().map(|day| {
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .items_center()
            .justify_end()
            .gap(theme.spacing(4.0))
            .child(
                div()
                    .w_full()
                    .h(theme.scaled(64.0) * (day.launches as f32 / scale))
                    .rounded(theme.scaled(2.0))
                    .bg(theme.color(ColorToken::AccentStrong)),
            )
            .child(muted(theme, day.weekday()))
    });
    let element = div()
        .id("library.activity-chart")
        .role(gpui::Role::Image)
        .aria_label(summary)
        .h(theme.scaled(88.0))
        .flex()
        .gap(theme.spacing(4.0))
        .children(bars);
    #[cfg(not(any(test, feature = "test-support")))]
    let _ = cx;
    // A plain div is invisible to the recorder: record the chart so tests see its role and name.
    #[cfg(any(test, feature = "test-support"))]
    crosshook_widgets::a11y::snapshot::record_element(
        "library.activity-chart".to_owned(),
        None,
        &element,
        false,
        cx,
    );
    element.into_any_element()
}

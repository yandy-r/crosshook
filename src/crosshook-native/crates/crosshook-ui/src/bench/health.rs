//! Bench probe for the production Health page (G4 `health_scroll`).
//!
//! On the first frame after READY the probe opens the Health route, then waits (up to
//! [`HEALTH_WAIT`]) for the live table to hold [`HEALTH_MIN_ROWS`] rows: the cached table
//! does not count. Then it focuses the table's rows once a frame has
//! drawn them, scrolls them into view, and sends `health_ready` and `BENCH_BEGIN`; the runner
//! waits for the page to go idle and scrolls. Too few rows at the deadline send
//! `health_rows_too_few` and no begin. The probe only observes the page and emits markers; it
//! never injects input.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use crosshook_widgets::focus::FocusId;
use gpui::{App, Entity, Window};

use super::library::after_ready;
use crate::bridge::bench::{self, HEALTH_SCROLL};
use crate::screens::health::{HealthScreen, TABLE_ID};
use crate::shell::{Route, Shell};

/// The live rows the probe waits for, mirrored in `bench_events.py`.
pub(crate) const HEALTH_MIN_ROWS: usize = 300;
/// How long the probe waits for the live rows.
pub(crate) const HEALTH_WAIT: Duration = Duration::from_secs(60);

/// What the probe does next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    /// Focus the rows, send `health_ready`, then `BENCH_BEGIN`.
    Ready,
    /// Send `health_rows_too_few`.
    TooFew,
}

/// The probe's decisions, free of gpui so they can be tested directly.
#[derive(Debug, Default)]
struct Probe {
    done: bool,
}

impl Probe {
    /// `live_rows`: the live table's row count, `None` while only the cached table (or
    /// nothing) shows.
    fn observe(&mut self, live_rows: Option<usize>) -> Option<Action> {
        if self.done || live_rows.is_none_or(|rows| rows < HEALTH_MIN_ROWS) {
            return None;
        }
        self.done = true;
        Some(Action::Ready)
    }

    fn deadline(&mut self) -> Option<Action> {
        (!std::mem::replace(&mut self.done, true)).then_some(Action::TooFew)
    }
}

fn live_rows(screen: &Entity<HealthScreen>, cx: &App) -> Option<usize> {
    let vm = screen.read(cx).model();
    vm.summary().map(|_| vm.rows().len())
}

fn act(action: Action, shell: &gpui::WeakEntity<Shell>, window: &mut Window) {
    match action {
        Action::TooFew => bench::scenario_mark(HEALTH_SCROLL, 0, "health_rows_too_few"),
        Action::Ready => {
            let rows = FocusId::from(format!("{TABLE_ID}.rows"));
            let failed = rows.clone();
            focus_when_drawn(
                shell.clone(),
                rows,
                FOCUS_ATTEMPTS,
                window,
                Box::new(move |focused| {
                    if focused {
                        bench::scenario_mark(HEALTH_SCROLL, 0, "health_ready");
                        bench::begin();
                    } else {
                        // No begin: the run fails with its begin timeout instead of scrolling
                        // a table that is not in view.
                        eprintln!("BENCH_ERROR: could not focus {failed}");
                    }
                }),
            );
        }
    }
}

/// Frames the probe waits for a control to be drawn before it gives up.
const FOCUS_ATTEMPTS: u32 = 60;

/// Focuses `id` and reveals it in the page once a drawn frame holds it, trying once per frame
/// for up to `attempts` frames, then calls `done` with the outcome. A control built for the
/// first time is registered by the frame that draws it, and a next-frame callback runs before
/// that frame, so one attempt is not enough after a route switch.
pub(crate) fn focus_when_drawn(
    shell: gpui::WeakEntity<Shell>,
    id: FocusId,
    attempts: u32,
    window: &mut Window,
    done: Box<dyn FnOnce(bool)>,
) {
    window.on_next_frame(move |window, cx| {
        let focused = shell
            .update(cx, |shell, cx| shell.reveal_control(&id, window, cx))
            .unwrap_or(false);
        if focused || attempts <= 1 {
            done(focused);
        } else {
            window.refresh();
            focus_when_drawn(shell, id, attempts - 1, window, done);
        }
    });
}

/// Opens Health on the shell after READY and reports when its live table is ready.
pub(crate) fn attach(shell: &Entity<Shell>, window: &mut Window, _cx: &mut App) {
    let probe = Rc::new(RefCell::new(Probe::default()));
    let weak = shell.downgrade();
    let shell = shell.clone();
    after_ready(
        window,
        Box::new(move |window, cx| {
            shell.update(cx, |shell, cx| shell.navigate(Route::Health, window, cx));
            let deadline = {
                let (probe, weak) = (probe.clone(), weak.clone());
                let timer = cx.background_executor().timer(HEALTH_WAIT);
                let handle = window.window_handle();
                cx.spawn(async move |cx| {
                    timer.await;
                    _ = handle.update(cx, |_, window, _| {
                        if let Some(action) = probe.borrow_mut().deadline() {
                            act(action, &weak, window);
                        }
                    });
                })
            };
            deadline.detach();
            // The page is built on the route's first render: watch the shell until it is.
            let watching = Rc::new(RefCell::new(false));
            window
                .observe(&shell, cx, move |shell, window, cx| {
                    if *watching.borrow() {
                        return;
                    }
                    let Some(screen) = shell.read(cx).health_page().cloned() else {
                        return;
                    };
                    *watching.borrow_mut() = true;
                    let (probe, weak) = (probe.clone(), weak.clone());
                    let check =
                        move |screen: Entity<HealthScreen>, window: &mut Window, cx: &mut App| {
                            let action = probe.borrow_mut().observe(live_rows(&screen, cx));
                            if let Some(action) = action {
                                act(action, &weak, window);
                            }
                        };
                    check(screen.clone(), window, cx);
                    window.observe(&screen, cx, check).detach();
                })
                .detach();
        }),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ready_waits_for_enough_live_rows_once() {
        let mut probe = Probe::default();
        assert_eq!(probe.observe(None), None, "cached table only");
        assert_eq!(probe.observe(Some(HEALTH_MIN_ROWS - 1)), None);
        assert_eq!(probe.observe(Some(HEALTH_MIN_ROWS)), Some(Action::Ready));
        assert_eq!(probe.observe(Some(500)), None);
        assert_eq!(probe.deadline(), None, "no late too-few mark");
    }

    #[test]
    fn the_deadline_reports_too_few_rows_once() {
        let mut probe = Probe::default();
        assert_eq!(probe.observe(Some(10)), None);
        assert_eq!(probe.deadline(), Some(Action::TooFew));
        assert_eq!(probe.deadline(), None);
        assert_eq!(probe.observe(Some(500)), None, "nothing after giving up");
    }
}

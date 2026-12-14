//! A termination signal skips the window close guard (YAN-3339): the window's
//! exit flush writes pending edits before the loop quits, and a close asked
//! during a configuration history write runs again once the write ends.

use crate::bridge::fixture::{fixture_app, fixture_session};
use crate::bridge::run_termination_flushes;

use super::close_guard::{depth, window_open, with_pending_edit};
use super::history_tab::open_history;
use super::launch_options::options;
use super::*;
use crate::screens::launch::subtabs::tests as subtab_tests;

/// Runs the termination flushes as the signal handler does; the cell turns
/// `true` once every flush ended.
fn run_flushes(cx: &mut VisualTestContext) -> Rc<Cell<bool>> {
    let done = Rc::new(Cell::new(false));
    let flag = done.clone();
    cx.update(|_, cx| {
        let flushed = run_termination_flushes(cx);
        cx.spawn(async move |_| {
            flushed.await;
            flag.set(true);
        })
        .detach();
    });
    settle(cx);
    done
}

#[gpui::test]
fn a_termination_signal_writes_a_debounced_launch_option_edit(cx: &mut TestAppContext) {
    let (_view, cx, fake) = with_pending_edit(cx);
    assert!(fake.0.borrow().saves.is_empty(), "the edit is still queued");
    let done = run_flushes(cx);
    assert!(done.get(), "the flush ended once the write landed");
    assert_eq!(
        fake.0.borrow().saves.last().cloned(),
        Some(("alpha".to_owned(), subtab_tests::record(&[("A", "1")]))),
        "the queued edit was written before the quit"
    );
    assert!(window_open(cx), "the flush itself never closes the window");
}

#[gpui::test]
fn a_conflict_at_exit_ends_the_flush_without_a_prompt(cx: &mut TestAppContext) {
    let (view, cx, fake) = with_pending_edit(cx);
    fake.0.borrow_mut().changed = true;
    let done = run_flushes(cx);
    assert!(done.get(), "a conflict never holds the quit");
    assert!(
        fake.0.borrow().saves.is_empty(),
        "nothing overwrote the newer file"
    );
    let conflict = options(&view, cx).read_with(cx, |o, cx| o.environment().read(cx).conflict());
    assert!(conflict);
    assert_eq!(
        depth(&view, cx),
        1,
        "only the tab's conflict dialog, no close prompt"
    );
}

#[gpui::test]
fn the_flush_ends_at_once_without_pending_edits(cx: &mut TestAppContext) {
    let (view, cx, _) = open(cx);
    enter_alpha(&view, cx);
    let done = run_flushes(cx);
    assert!(done.get());
}

#[gpui::test]
fn a_close_during_a_history_write_runs_again_once_it_ends(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let fixture = fixture_app().unwrap();
    let session = fixture_session(&fixture).with_synchronous_worker_results();
    let (mut host, _harness) = shell_host();
    host.hero.as_mut().unwrap().history = crate::bridge::hero_host(&session).history;
    let (view, cx) = open_with_host(cx, host);
    enter_alpha(&view, cx);
    open_history(&view, cx);
    let panel = hero(&view, cx)
        .read_with(cx, HeroScreen::history_panel)
        .expect("the History tab is mounted");
    panel.update(cx, |panel, cx| panel.set_writing_for_test(true, cx));

    assert!(
        !cx.simulate_close(),
        "the close waits for the history write"
    );
    settle(cx);
    assert!(!cx.simulate_close(), "a second request adds no second wait");
    settle(cx);
    assert!(window_open(cx));

    panel.update(cx, |panel, cx| panel.set_writing_for_test(false, cx));
    // The window is gone afterwards: no render pass.
    cx.run_until_parked();
    assert!(!window_open(cx), "the kept close ran once the write ended");
}

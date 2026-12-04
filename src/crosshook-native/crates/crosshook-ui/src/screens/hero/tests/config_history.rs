//! The production Config History action, writer and editor event subscription.

use super::*;
use crate::bridge::fixture::{fixture_app, fixture_session};
use crate::bridge::profile_history::tests::{fixture_history, wait_for_editor_name};
use crosshook_widgets::overlay::CONFIRM_ARM_DELAY;

const BEFORE: &str = "Before restore";
const AFTER: &str = "Current profile";

fn activate(shell: &Entity<Shell>, cx: &mut VisualTestContext, id: &str) {
    focus(shell, cx, id.to_owned());
    cx.simulate_keystrokes("enter");
    settle(cx);
}

#[gpui::test]
fn config_history_restore_refreshes_the_open_editor(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let fixture = fixture_app().unwrap();
    fixture_history(&fixture, BEFORE, AFTER);
    let session = fixture_session(&fixture).with_synchronous_worker_results();

    let (mut host, harness) = shell_host();
    harness.backend.borrow_mut().profile_cards = Some(cards());
    host.library.as_mut().unwrap().crud = crate::bridge::library_host(&session).crud;
    let (shell, cx) = open_with_host(cx, host);
    enter_alpha(&shell, cx);
    activate(&shell, cx, EDIT_ID);
    let editor = hero(&shell, cx).read_with(cx, |hero, cx| {
        hero.profile_workspace().unwrap().read(cx).editor().clone()
    });
    wait_for_editor_name(cx, &fixture, &editor, AFTER);
    settle(cx);

    activate(&shell, cx, "profile-workspace.config-history");
    focus(&shell, cx, "config-history.timeline");
    cx.simulate_keystrokes("down enter");
    settle(cx);
    activate(&shell, cx, "config-history.restore");
    let cancel = focused(&shell, cx).unwrap();
    let modal = cancel
        .strip_suffix(".cancel")
        .expect("Cancel is initially focused");
    cx.executor()
        .advance_clock(CONFIRM_ARM_DELAY + Duration::from_millis(1));
    settle(cx);
    activate(&shell, cx, &format!("{modal}.confirm"));
    wait_for_editor_name(cx, &fixture, &editor, BEFORE);
}

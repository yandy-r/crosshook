//! The first-run wizard and a startup notice (the crash notice): the notice never waits for the
//! first-run read, and the wizard never opens under it. A late first-run answer after an entry
//! point opened the wizard is ignored.
//!
//! The notice here is a real alert modal opened through `Shell::show_startup_notice`, the same
//! way `app.rs` opens the crash notice.

use std::rc::Rc;

use crosshook_view_model::profile::editor::ProfileField;
use gpui::TestAppContext;

use super::rig::{no_profiles, open, Gate, Options, Rig, DEFAULT};

const NOTICE: &str = "Crash notice";

fn gated(gate: &Rc<Gate>) -> Options {
    Options {
        gate: Some(gate.clone()),
        ..DEFAULT
    }
}

/// The notice is open and on top, with no wizard anywhere.
fn assert_only_the_notice(rig: &Rig, cx: &mut TestAppContext, what: &str) {
    assert!(rig.notice_drawn(cx, NOTICE), "{what}: the notice is drawn");
    assert!(!rig.wizard_open(cx), "{what}: no wizard");
    assert!(!rig.wizard_drawn(cx), "{what}: no wizard modal");
    assert_eq!(rig.depth(cx), 1, "{what}: only the notice");
}

#[gpui::test]
fn setup_not_due_leaves_the_notice_alone(cx: &mut TestAppContext) {
    let gate = Rc::new(Gate::default());
    // The fixture's two profiles: setup is not due.
    let rig = open(cx, gated(&gate), |_| {});
    let closed = rig.show_notice(cx, NOTICE);
    // At once: the read is still held, and the notice does not wait for it.
    rig.idle(cx);
    assert_eq!(rig.answered.get(), 0, "the read is still out");
    assert_only_the_notice(&rig, cx, "before the answer");

    gate.release();
    rig.answered_and_idle(cx);
    assert_only_the_notice(&rig, cx, "after the answer");
    assert_eq!(closed.get(), 0);
    assert!(!rig.completed(), "nothing dismissed onboarding");
}

#[gpui::test]
fn a_failed_read_leaves_the_notice_alone(cx: &mut TestAppContext) {
    let gate = Rc::new(Gate::default());
    // A fresh install, but the read failed: the host answers "not due" (it logs the failure).
    let rig = open(
        cx,
        Options {
            answer: Some(false),
            ..gated(&gate)
        },
        no_profiles,
    );
    let _closed = rig.show_notice(cx, NOTICE);
    rig.idle(cx);
    assert_only_the_notice(&rig, cx, "before the answer");

    gate.release();
    rig.answered_and_idle(cx);
    assert_only_the_notice(&rig, cx, "after the failed read");
    assert!(!rig.completed());
}

#[gpui::test]
fn a_due_setup_waits_for_the_notice_to_be_dismissed(cx: &mut TestAppContext) {
    let gate = Rc::new(Gate::default());
    let rig = open(cx, gated(&gate), no_profiles);
    let closed = rig.show_notice(cx, NOTICE);
    rig.idle(cx);
    assert_only_the_notice(&rig, cx, "before the answer");

    gate.release();
    rig.answered_and_idle(cx);
    assert_only_the_notice(
        &rig,
        cx,
        "setup is due, the notice still holds the wizard back",
    );
    assert_eq!(closed.get(), 0);

    // Dismissing the notice (Escape goes to the top modal, which is the notice) opens the wizard.
    rig.sim.tap_key(cx, "escape");
    rig.settle(cx, "the wizard opens after the notice", Rig::wizard_open);
    assert_eq!(closed.get(), 1);
    assert!(!rig.notice_drawn(cx, NOTICE), "the notice is gone");
    assert!(rig.wizard_drawn(cx), "the wizard is the modal on screen");
    assert_eq!(rig.depth(cx), 1, "one modal");
    rig.idle(cx);
    assert_eq!((rig.reads.get(), rig.answered.get()), (1, 1), "read once");
}

#[gpui::test]
fn a_due_setup_waits_for_every_open_notice(cx: &mut TestAppContext) {
    let gate = Rc::new(Gate::default());
    let rig = open(cx, gated(&gate), no_profiles);
    let first = rig.show_notice(cx, "First notice");
    let second = rig.show_notice(cx, "Second notice");
    gate.release();
    rig.answered_and_idle(cx);
    assert_eq!(rig.depth(cx), 2, "both notices, no wizard");
    assert!(!rig.wizard_open(cx));

    rig.sim.tap_key(cx, "escape");
    rig.idle(cx);
    assert_eq!((first.get(), second.get()), (0, 1), "the top notice closed");
    assert!(!rig.wizard_open(cx), "one notice is still open");
    assert!(rig.notice_drawn(cx, "First notice"));

    rig.sim.tap_key(cx, "escape");
    rig.settle(
        cx,
        "the wizard opens after the last notice",
        Rig::wizard_open,
    );
    assert_eq!((first.get(), second.get()), (1, 1));
    assert_eq!(rig.depth(cx), 1);
}

#[gpui::test]
fn a_notice_opened_after_the_answer_is_counted_too(cx: &mut TestAppContext) {
    let rig = open(cx, DEFAULT, no_profiles);
    rig.settle(cx, "the wizard opens", Rig::wizard_open);
    // The wizard already opened, so the notice opens above it at once (depth 2) and its close
    // changes nothing.
    let closed = rig.show_notice(cx, NOTICE);
    rig.idle(cx);
    assert_eq!(rig.depth(cx), 2);
    assert!(rig.notice_drawn(cx, NOTICE));
    rig.sim.tap_key(cx, "escape");
    rig.idle(cx);
    assert_eq!((closed.get(), rig.depth(cx)), (1, 1));
    assert!(rig.wizard_open(cx), "the wizard is still the one open");
}

#[gpui::test]
fn add_game_before_the_answer_arrives_keeps_one_wizard_and_its_draft(cx: &mut TestAppContext) {
    let gate = Rc::new(Gate::default());
    let rig = open(cx, gated(&gate), no_profiles);
    rig.settle(cx, "the empty library shows", |rig, cx| {
        rig.library_loaded(cx) && rig.sim.try_find(cx, "library.empty.add-game").is_some()
    });
    assert_eq!(rig.answered.get(), 0, "the read is still out");
    rig.sim.click(cx, "library.empty.add-game");
    rig.settle(cx, "the wizard opens", Rig::wizard_open);
    rig.form_drawn(cx);
    rig.type_field(cx, ProfileField::ProfileName, "Typed Early");
    assert_eq!(
        rig.field_value(cx, "Profile Name").as_deref(),
        Some("Typed Early")
    );

    // Setup is due, and the answer arrives late.
    gate.release();
    rig.answered_and_idle(cx);
    assert_eq!(rig.depth(cx), 1, "one modal, not two");
    assert!(rig.wizard_open(cx));
    assert_eq!(
        rig.field_value(cx, "Profile Name").as_deref(),
        Some("Typed Early"),
        "the draft was not reset"
    );
    assert!(!rig.completed(), "nothing was dismissed");
}

#[gpui::test]
fn add_game_while_setup_is_open_says_so_and_opens_nothing_more(cx: &mut TestAppContext) {
    let rig = open(
        cx,
        Options {
            no_first_run: true,
            ..DEFAULT
        },
        no_profiles,
    );
    rig.settle(cx, "the empty library shows", |rig, cx| {
        rig.library_loaded(cx) && rig.sim.try_find(cx, "library.empty.add-game").is_some()
    });
    rig.sim.click(cx, "library.empty.add-game");
    rig.settle(cx, "the wizard opens", Rig::wizard_open);
    assert!(!rig.toast_shown(cx), "no toast yet");

    // Pressed again while it is open.
    rig.request_wizard(cx);
    rig.idle(cx);
    assert!(
        rig.toast_shown(cx),
        "{}",
        crosshook_ui::shell::SETUP_ALREADY_RUNNING
    );
    assert_eq!(rig.depth(cx), 1, "still one wizard");
}

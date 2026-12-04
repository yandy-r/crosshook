//! A launch waits for the launch options' pending writes (M3-08).

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use crosshook_view_model::launch::LaunchAction;
use gpui::App;

use super::{open, PROFILE};

type Continuation = Rc<dyn Fn(bool, &mut App)>;

#[gpui::test]
fn a_launch_starts_only_after_pending_option_writes_settle(cx: &mut gpui::TestAppContext) {
    let mut o = open(cx);
    let waiting: Rc<RefCell<Vec<Continuation>>> = Rc::default();
    let sink = waiting.clone();
    o.flow.update(o.cx, |flow, _| {
        flow.set_before_launch(Rc::new(move |then, _| sink.borrow_mut().push(then)));
    });
    let before = o.fake.calls().len();
    o.launch(LaunchAction::Game);
    assert_eq!(
        o.fake.calls().len(),
        before,
        "nothing runs while writes are pending"
    );

    // A failed write launches nothing.
    let failed = waiting.borrow_mut().pop().expect("the launch waits");
    o.cx.update(|_, cx| failed(false, cx));
    o.cx.run_until_parked();
    assert_eq!(o.fake.calls().len(), before);

    o.launch(LaunchAction::Game);
    let settled = waiting.borrow_mut().pop().expect("the launch waits");
    o.cx.update(|_, cx| settled(true, cx));
    o.cx.run_until_parked();
    assert!(o.fake.calls().contains(&format!("start {PROFILE} Game")));
}

#[gpui::test]
fn a_profile_switch_while_writes_settle_drops_the_launch(cx: &mut gpui::TestAppContext) {
    let mut o = open(cx);
    let waiting: Rc<RefCell<Vec<Continuation>>> = Rc::default();
    let sink = waiting.clone();
    o.flow.update(o.cx, |flow, _| {
        flow.set_before_launch(Rc::new(move |then, _| sink.borrow_mut().push(then)));
    });
    o.launch(LaunchAction::Game);
    o.flow
        .update(o.cx, |flow, cx| flow.set_profile(Some("other"), cx));
    o.cx.run_until_parked();
    let settled = waiting.borrow_mut().pop().expect("the launch waits");
    o.cx.update(|_, cx| settled(true, cx));
    o.cx.run_until_parked();
    assert!(
        !o.fake.calls().iter().any(|call| call.starts_with("start ")),
        "nothing launches for the other profile: {:?}",
        o.fake.calls()
    );
}

#[gpui::test]
fn a_confirmed_reset_while_writes_settle_drops_the_launch(cx: &mut gpui::TestAppContext) {
    let mut o = open(cx);
    let waiting: Rc<RefCell<Vec<Continuation>>> = Rc::default();
    let sink = waiting.clone();
    o.flow.update(o.cx, |flow, _| {
        flow.set_before_launch(Rc::new(move |then, _| sink.borrow_mut().push(then)));
    });
    o.launch(LaunchAction::Game);

    // Reset, confirmed after the arming delay, while the write is in flight.
    o.flow.update(o.cx, super::super::LaunchFlow::request_reset);
    o.cx.run_until_parked();
    o.cx.executor().advance_clock(Duration::from_secs(1));
    o.cx.simulate_keystrokes("tab enter");
    o.cx.run_until_parked();
    assert!(
        o.fake.calls().contains(&format!("reset {PROFILE}")),
        "the reset ran: {:?}",
        o.fake.calls()
    );

    let settled = waiting.borrow_mut().pop().expect("the launch waits");
    o.cx.update(|_, cx| settled(true, cx));
    o.cx.run_until_parked();
    assert!(
        !o.fake.calls().iter().any(|call| call.starts_with("start ")),
        "the reset launch never starts: {:?}",
        o.fake.calls()
    );

    // A launch requested after the reset still starts.
    o.launch(LaunchAction::Game);
    let settled = waiting.borrow_mut().pop().expect("the launch waits");
    o.cx.update(|_, cx| settled(true, cx));
    o.cx.run_until_parked();
    assert!(o.fake.calls().contains(&format!("start {PROFILE} Game")));
}

#[gpui::test]
fn the_reload_a_settled_write_fires_does_not_drop_the_launch(cx: &mut gpui::TestAppContext) {
    let mut o = open(cx);
    let waiting: Rc<RefCell<Vec<Continuation>>> = Rc::default();
    let sink = waiting.clone();
    o.flow.update(o.cx, |flow, _| {
        flow.set_before_launch(Rc::new(move |then, _| sink.borrow_mut().push(then)));
    });
    o.launch(LaunchAction::Game);
    // The write lands: `profiles-changed` reloads the target before the settle answers.
    o.flow.update(o.cx, |flow, cx| {
        flow.on_ui_event(
            &crate::bridge::UiEvent::ProfilesChanged {
                names: vec![PROFILE.to_owned()],
                favorite_only: false,
            },
            cx,
        );
    });
    o.cx.run_until_parked();
    let settled = waiting.borrow_mut().pop().expect("the launch waits");
    o.cx.update(|_, cx| settled(true, cx));
    o.cx.run_until_parked();
    assert!(o.fake.calls().contains(&format!("start {PROFILE} Game")));
}

#[gpui::test]
fn a_launch_after_a_failed_reload_is_not_queued_for_a_later_one(cx: &mut gpui::TestAppContext) {
    let mut o = open(cx);
    let reload = |o: &mut super::Opened<'_>| {
        o.flow.update(o.cx, |flow, cx| {
            flow.on_ui_event(&crate::bridge::UiEvent::Resync, cx);
        });
        o.cx.run_until_parked();
    };
    o.fake.0.borrow_mut().fail_target = true;
    reload(&mut o);
    o.launch(LaunchAction::Game);
    o.fake.0.borrow_mut().fail_target = false;
    reload(&mut o);
    assert!(
        !o.fake.calls().iter().any(|call| call.starts_with("start ")),
        "a later reload starts nothing: {:?}",
        o.fake.calls()
    );
}

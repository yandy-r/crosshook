//! The real [`Gamepad`] entity under `#[gpui::test]`s, fed over a synthetic channel and
//! driven on gpui's fake clock. No test reads a device or starts gilrs.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use crosshook_widgets::focus::Dir;
use gpui::{AppContext as _, Entity, Subscription, TestAppContext};
use tokio::sync::mpsc;

use super::tests::{moves, pressed, released, stick_x, OTHER, PAD};
use super::{Gamepad, GamepadIntent};
use crate::bridge::gamepad::{PadControl, PadEvent, CHANNEL_CAPACITY};

/// A `Gamepad` over a synthetic channel, recording every intent it emits.
struct Harness {
    gamepad: Entity<Gamepad>,
    sent: Rc<RefCell<Vec<GamepadIntent>>>,
    tx: mpsc::Sender<PadEvent>,
    _subscription: Subscription,
}

fn open(cx: &mut TestAppContext) -> Harness {
    let (tx, rx) = mpsc::channel(CHANNEL_CAPACITY);
    let sent = Rc::new(RefCell::new(Vec::new()));
    let gamepad = cx.new(|cx| Gamepad::from_receiver(rx, cx));
    let log = sent.clone();
    let subscription =
        cx.update(|cx| cx.subscribe(&gamepad, move |_, intent, _| log.borrow_mut().push(*intent)));
    Harness {
        gamepad,
        sent,
        tx,
        _subscription: subscription,
    }
}

impl Harness {
    /// Delivers one event as the reader would, then lets the entity act on it.
    fn send(&self, event: PadEvent, cx: &mut TestAppContext) {
        self.tx
            .blocking_send(event)
            .expect("the entity is listening");
        cx.run_until_parked();
    }

    fn sent(&self) -> Vec<GamepadIntent> {
        self.sent.borrow().clone()
    }

    fn held(&self, cx: &TestAppContext) -> Option<Dir> {
        cx.read(|cx| self.gamepad.read(cx).held())
    }

    fn repeating(&self, cx: &TestAppContext) -> bool {
        cx.read(|cx| self.gamepad.read(cx).repeating())
    }

    fn window_active(&self, cx: &TestAppContext) -> bool {
        cx.read(|cx| self.gamepad.read(cx).window_active())
    }

    fn set_window_active(&self, active: bool, cx: &mut TestAppContext) {
        self.gamepad
            .update(cx, |gamepad, _| gamepad.set_window_active(active));
    }
}

/// Moves the fake clock forward and runs everything that became due.
fn advance(cx: &mut TestAppContext, ms: u64) {
    cx.executor().advance_clock(Duration::from_millis(ms));
    cx.run_until_parked();
}

#[gpui::test]
fn held_input_repeats_at_once_then_after_400_ms_and_every_120_ms(cx: &mut TestAppContext) {
    let h = open(cx);
    h.send(pressed(PadControl::DPadRight, PAD), cx);
    assert_eq!(h.sent(), moves(1, Dir::Right));
    assert!(h.repeating(cx));
    advance(cx, 399);
    assert_eq!(h.sent(), moves(1, Dir::Right));
    advance(cx, 1);
    assert_eq!(h.sent(), moves(2, Dir::Right));
    advance(cx, 119);
    assert_eq!(h.sent(), moves(2, Dir::Right));
    advance(cx, 1);
    assert_eq!(h.sent(), moves(3, Dir::Right));
    advance(cx, 120);
    assert_eq!(h.sent(), moves(4, Dir::Right));
    h.send(released(PadControl::DPadRight, PAD), cx);
    assert_eq!(h.sent(), moves(4, Dir::Right), "a release emits nothing");
    assert_eq!(h.held(cx), None);
    assert!(!h.repeating(cx));
}

#[gpui::test]
fn a_release_before_the_first_repeat_cancels_the_schedule(cx: &mut TestAppContext) {
    let h = open(cx);
    h.send(pressed(PadControl::DPadDown, PAD), cx);
    advance(cx, 200);
    h.send(released(PadControl::DPadDown, PAD), cx);
    assert!(!h.repeating(cx), "no timer survives a release");
    advance(cx, 10_000);
    assert_eq!(h.sent(), moves(1, Dir::Down));
}

#[gpui::test]
fn idle_input_schedules_no_deadline(cx: &mut TestAppContext) {
    let h = open(cx);
    assert!(!h.repeating(cx));
    h.send(stick_x(0.3), cx);
    h.send(pressed(PadControl::South, PAD), cx);
    assert_eq!(h.sent(), [GamepadIntent::Confirm]);
    assert!(!h.repeating(cx), "a press edge arms nothing");
    advance(cx, 60_000);
    assert_eq!(h.sent(), [GamepadIntent::Confirm]);
}

#[gpui::test]
fn a_direction_change_resets_the_initial_delay(cx: &mut TestAppContext) {
    let h = open(cx);
    let (right, down) = (
        GamepadIntent::Move(Dir::Right),
        GamepadIntent::Move(Dir::Down),
    );
    h.send(pressed(PadControl::DPadRight, PAD), cx);
    advance(cx, 300);
    h.send(pressed(PadControl::DPadDown, PAD), cx);
    assert_eq!(h.sent(), [right, down], "the new direction moves at once");
    advance(cx, 100);
    assert_eq!(
        h.sent(),
        [right, down],
        "the first schedule no longer fires"
    );
    advance(cx, 300);
    assert_eq!(
        h.sent(),
        [right, down, down],
        "the new one fires 400 ms later"
    );
}

#[gpui::test]
fn a_long_hold_repeats_exactly_on_cadence_without_drift(cx: &mut TestAppContext) {
    // The fake clock runs every timer it passes, so this is ordinary time flow: one move at
    // 400 ms and then one every 120 ms, however long the hold. A wake that is late because
    // the UI was blocked is covered by the reducer tests.
    let h = open(cx);
    h.send(pressed(PadControl::DPadRight, PAD), cx);
    advance(cx, 5_000);
    assert_eq!(h.sent(), moves(40, Dir::Right), "400, 520, …, 4960 ms");
    advance(cx, 79);
    assert_eq!(h.sent(), moves(40, Dir::Right));
    advance(cx, 1);
    assert_eq!(h.sent(), moves(41, Dir::Right), "5080 ms");
}

#[gpui::test]
fn blur_clears_a_hold_rejects_input_and_focus_accepts_it_again(cx: &mut TestAppContext) {
    let h = open(cx);
    h.send(pressed(PadControl::DPadRight, PAD), cx);
    assert!(h.repeating(cx));
    h.set_window_active(false, cx);
    assert!(!h.repeating(cx));
    assert_eq!(h.held(cx), None);
    advance(cx, 1_000);
    assert_eq!(
        h.sent(),
        moves(1, Dir::Right),
        "nothing repeats after a blur"
    );
    h.send(pressed(PadControl::DPadDown, PAD), cx);
    h.send(pressed(PadControl::South, PAD), cx);
    assert_eq!(h.sent(), moves(1, Dir::Right), "inactive input is rejected");
    assert!(!h.repeating(cx));
    h.set_window_active(true, cx);
    h.send(pressed(PadControl::DPadDown, PAD), cx);
    assert_eq!(
        h.sent(),
        [
            GamepadIntent::Move(Dir::Right),
            GamepadIntent::Move(Dir::Down)
        ]
    );
    assert!(h.repeating(cx));
}

#[gpui::test]
fn a_disconnect_or_an_unavailable_reader_clears_a_hold(cx: &mut TestAppContext) {
    let h = open(cx);
    h.send(pressed(PadControl::DPadRight, PAD), cx);
    h.send(PadEvent::Disconnected { device: OTHER }, cx);
    assert!(
        h.repeating(cx),
        "another device's disconnect changes nothing"
    );
    h.send(PadEvent::Disconnected { device: PAD }, cx);
    assert!(!h.repeating(cx));
    assert_eq!(h.held(cx), None);
    advance(cx, 1_000);
    assert_eq!(h.sent(), moves(1, Dir::Right));

    h.send(stick_x(0.6), cx);
    assert_eq!(h.sent(), moves(2, Dir::Right));
    h.send(PadEvent::Unavailable, cx);
    assert!(!h.repeating(cx));
    advance(cx, 1_000);
    assert_eq!(h.sent(), moves(2, Dir::Right));
}

#[gpui::test]
fn non_direction_button_input_emits_once_per_press_and_never_repeats(cx: &mut TestAppContext) {
    let h = open(cx);
    for (control, intent) in [
        (PadControl::South, GamepadIntent::Confirm),
        (PadControl::East, GamepadIntent::Back),
        (PadControl::North, GamepadIntent::ContextMenu),
        (PadControl::LeftTrigger, GamepadIntent::ZonePrevious),
        (PadControl::RightTrigger, GamepadIntent::ZoneNext),
        (PadControl::LeftTrigger2, GamepadIntent::RoutePrevious),
        (PadControl::RightTrigger2, GamepadIntent::RouteNext),
    ] {
        h.send(pressed(control, PAD), cx);
        assert_eq!(h.sent().last(), Some(&intent), "{control:?}");
        assert!(!h.repeating(cx), "{control:?} arms no timer");
        advance(cx, 1_000);
        assert_eq!(
            h.sent().last(),
            Some(&intent),
            "{control:?} does not repeat"
        );
        h.send(released(control, PAD), cx);
        assert_eq!(
            h.sent().last(),
            Some(&intent),
            "{control:?} release emits nothing"
        );
    }
    assert_eq!(h.sent().len(), 7);
}

#[gpui::test]
fn stick_input_follows_the_hysteresis_through_the_entity(cx: &mut TestAppContext) {
    let h = open(cx);
    h.send(stick_x(0.6), cx);
    assert_eq!(h.sent(), moves(1, Dir::Right));
    advance(cx, 200);
    h.send(stick_x(0.45), cx);
    assert_eq!(
        h.sent(),
        moves(1, Dir::Right),
        "a retained value is no new edge"
    );
    assert!(h.repeating(cx));
    advance(cx, 200);
    assert_eq!(
        h.sent(),
        moves(2, Dir::Right),
        "the original deadline still stands"
    );
    h.send(stick_x(0.39), cx);
    assert!(!h.repeating(cx));
    advance(cx, 1_000);
    assert_eq!(h.sent(), moves(2, Dir::Right));
}

#[gpui::test]
fn dropping_the_entity_cancels_delivery_and_closes_the_channel(cx: &mut TestAppContext) {
    let h = open(cx);
    let tx = h.tx.clone();
    drop(h);
    // Releasing the entity happens on the next effect flush; its tasks are cancelled with it.
    cx.update(|_| ());
    cx.run_until_parked();
    assert!(
        tx.blocking_send(PadEvent::Unavailable).is_err(),
        "the reader's next send fails once nobody listens"
    );
}

#[gpui::test]
fn tracking_window_activation_follows_the_window(cx: &mut TestAppContext) {
    let h = open(cx);
    let window = cx.add_empty_window();
    let _subscription =
        window.update(|window, app| Gamepad::track_window_activation(&h.gamepad, window, app));
    assert!(!h.window_active(window), "a test window starts inactive");
    h.send(pressed(PadControl::DPadRight, PAD), window);
    assert!(!h.repeating(window), "inactive input is rejected");
    window.update(|window, _| window.activate_window());
    window.run_until_parked();
    assert!(h.window_active(window), "the activation reaches the entity");
    h.send(pressed(PadControl::DPadRight, PAD), window);
    assert!(h.repeating(window));
    // The user blurs the window: the hold and the schedule go with it.
    window.deactivate_window();
    assert!(!h.window_active(window));
    assert!(!h.repeating(window));
    assert_eq!(h.held(window), None);
}

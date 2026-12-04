//! The pure reducer under plain `#[test]`s with synthetic events and explicit `Instant`s.
//! The real entity on gpui's fake clock is exercised in `gpui_tests`. No test reads a device
//! or starts gilrs.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use crosshook_widgets::focus::Dir;

use super::{GamepadIntent, PadState, Transition};
use crate::bridge::gamepad::{GamepadDeviceId, PadAxis, PadControl, PadEvent};

/// Two devices, so isolation can be tested.
pub(super) const PAD: GamepadDeviceId = GamepadDeviceId(1);
pub(super) const OTHER: GamepadDeviceId = GamepadDeviceId(2);

fn at(base: Instant, ms: u64) -> Instant {
    base + Duration::from_millis(ms)
}

/// Synthetic reader events, as the bridge would normalize them.
pub(super) fn pressed(button: PadControl, device: GamepadDeviceId) -> PadEvent {
    PadEvent::ButtonPressed { device, button }
}

pub(super) fn released(button: PadControl, device: GamepadDeviceId) -> PadEvent {
    PadEvent::ButtonReleased { device, button }
}

pub(super) fn stick(axis: PadAxis, value: f32, device: GamepadDeviceId) -> PadEvent {
    PadEvent::AxisChanged {
        device,
        axis,
        value,
    }
}

pub(super) fn stick_x(value: f32) -> PadEvent {
    stick(PadAxis::LeftStickX, value, PAD)
}

fn stick_y(value: f32) -> PadEvent {
    stick(PadAxis::LeftStickY, value, PAD)
}

fn stick_x_from(device: GamepadDeviceId, value: f32) -> PadEvent {
    stick(PadAxis::LeftStickX, value, device)
}

fn move_to(direction: Dir, deadline: Instant) -> Transition {
    Transition::Move {
        direction,
        deadline,
    }
}

/// `count` moves in `direction`, as the entity emits them.
pub(super) fn moves(count: usize, direction: Dir) -> Vec<GamepadIntent> {
    vec![GamepadIntent::Move(direction); count]
}

/// The direction after each event of `events`, in order, on a fresh state.
fn directions_after(events: &[PadEvent]) -> Vec<Option<Dir>> {
    let mut state = PadState::new();
    let mut held = Vec::new();
    for event in events {
        state.apply(event.clone(), Instant::now());
        held.push(state.held());
    }
    held
}

#[test]
fn every_control_is_exactly_one_of_a_direction_or_an_intent() {
    for control in PadControl::ALL {
        assert_ne!(
            control.direction().is_some(),
            control.intent().is_some(),
            "{control:?}"
        );
    }
    let directions: HashSet<_> = PadControl::ALL
        .iter()
        .filter_map(|c| c.direction())
        .collect();
    let intents: HashSet<_> = PadControl::ALL.iter().filter_map(|c| c.intent()).collect();
    assert_eq!(directions.len(), 4);
    assert_eq!(intents.len(), 7);
}

#[test]
fn stick_input_starts_at_activation_and_is_kept_through_the_release_threshold() {
    let t0 = Instant::now();
    let mut state = PadState::new();
    assert_eq!(state.apply(stick_x(0.49), t0), Transition::Unchanged);
    assert_eq!(state.deadline(), None);
    assert_eq!(
        state.apply(stick_x(0.50), t0),
        move_to(Dir::Right, at(t0, 400))
    );
    for retained in [0.49_f32, 0.45, 0.40] {
        assert_eq!(
            state.apply(stick_x(retained), at(t0, 10)),
            Transition::Unchanged,
            "{retained} is retained without a new edge"
        );
        assert_eq!(state.deadline(), Some(at(t0, 400)));
    }
    assert_eq!(state.apply(stick_x(0.39), at(t0, 20)), Transition::Released);
    assert_eq!(state.deadline(), None);
    assert_eq!(state.held(), None);
}

#[test]
fn stick_input_points_where_the_sign_says_on_each_axis() {
    // Positive X is right, positive Y is up.
    for (event, direction) in [
        (stick_x(0.8), Dir::Right),
        (stick_x(-0.8), Dir::Left),
        (stick_y(0.8), Dir::Up),
        (stick_y(-0.8), Dir::Down),
    ] {
        assert_eq!(
            directions_after(std::slice::from_ref(&event)),
            [Some(direction)],
            "{event:?}"
        );
    }
}

#[test]
fn non_finite_and_out_of_range_stick_input_is_neutral_or_clamped() {
    let t0 = Instant::now();
    let mut state = PadState::new();
    for raw in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert_eq!(
            state.apply(stick_x(raw), t0),
            Transition::Unchanged,
            "{raw}"
        );
        assert_eq!(state.held(), None);
    }
    assert_eq!(
        state.apply(stick_x(2.0), t0),
        move_to(Dir::Right, at(t0, 400)),
        "an out-of-range value is clamped, not dropped"
    );
    assert_eq!(state.apply(stick_x(0.3), at(t0, 1)), Transition::Released);
    assert_eq!(
        state.apply(stick_x(-5.0), at(t0, 2)),
        move_to(Dir::Left, at(t0, 402))
    );
}

#[test]
fn diagonal_stick_input_is_one_direction_until_an_axis_is_clearly_dominant() {
    // A diagonal arrives as two events; the first axis to engage holds, and the other takes
    // over only when it exceeds the held axis by the hysteresis width.
    let cases: [(&[PadEvent], &[Option<Dir>]); 9] = [
        (
            &[stick_x(0.6), stick_y(0.5)],
            &[Some(Dir::Right), Some(Dir::Right)],
        ),
        (
            &[stick_y(0.6), stick_x(0.5)],
            &[Some(Dir::Up), Some(Dir::Up)],
        ),
        // A tie never takes an existing hold over; a tie with nothing held goes to the
        // horizontal axis (see the D-pad fallback test).
        (
            &[stick_x(0.6), stick_y(0.6)],
            &[Some(Dir::Right), Some(Dir::Right)],
        ),
        (
            &[stick_y(0.6), stick_x(0.6)],
            &[Some(Dir::Up), Some(Dir::Up)],
        ),
        (
            &[stick_x(-0.7), stick_y(0.6)],
            &[Some(Dir::Left), Some(Dir::Left)],
        ),
        (&[stick_x(-0.3), stick_y(-0.7)], &[None, Some(Dir::Down)]),
        // Clearly dominant: the other axis takes over at once.
        (
            &[stick_x(0.6), stick_y(0.9)],
            &[Some(Dir::Right), Some(Dir::Up)],
        ),
        (
            &[stick_y(-0.5), stick_x(-0.8)],
            &[Some(Dir::Down), Some(Dir::Left)],
        ),
        (&[stick_x(0.49), stick_y(0.49)], &[None, None]),
    ];
    for (events, expected) in cases {
        assert_eq!(directions_after(events), expected, "{events:?}");
    }
}

#[test]
fn a_stick_reversal_moves_the_other_way_at_once_with_a_fresh_delay() {
    let t0 = Instant::now();
    let mut state = PadState::new();
    assert_eq!(
        state.apply(stick_x(0.8), t0),
        move_to(Dir::Right, at(t0, 400))
    );
    assert_eq!(
        state.apply(stick_x(-0.8), at(t0, 300)),
        move_to(Dir::Left, at(t0, 700)),
        "one event that reverses the stick starts the opposite direction"
    );
    // Through the band: the hold ends below the release threshold, then the other way starts.
    assert_eq!(
        state.apply(stick_x(-0.45), at(t0, 350)),
        Transition::Unchanged
    );
    assert_eq!(
        state.apply(stick_x(-0.39), at(t0, 400)),
        Transition::Released
    );
    assert_eq!(
        state.apply(stick_x(-0.6), at(t0, 450)),
        move_to(Dir::Left, at(t0, 850))
    );
    // A weak reversal only ends the hold: the other way is below the activation threshold.
    assert_eq!(
        state.apply(stick_x(0.6), at(t0, 500)),
        move_to(Dir::Right, at(t0, 900))
    );
    assert_eq!(
        state.apply(stick_x(-0.45), at(t0, 550)),
        Transition::Released
    );
}

#[test]
fn a_dominant_takeover_resets_the_delay_and_a_weak_other_axis_does_not() {
    let t0 = Instant::now();
    let mut state = PadState::new();
    assert_eq!(
        state.apply(stick_x(0.6), t0),
        move_to(Dir::Right, at(t0, 400))
    );
    assert_eq!(
        state.apply(stick_y(0.65), at(t0, 100)),
        Transition::Unchanged
    );
    assert_eq!(state.deadline(), Some(at(t0, 400)));
    assert_eq!(
        state.apply(stick_y(0.9), at(t0, 200)),
        move_to(Dir::Up, at(t0, 600))
    );
    // The held axis keeps control while the other stays within the hysteresis width.
    assert_eq!(
        state.apply(stick_x(0.95), at(t0, 300)),
        Transition::Unchanged
    );
    assert_eq!(state.held(), Some(Dir::Up));
    assert_eq!(
        state.apply(stick_y(0.39), at(t0, 400)),
        move_to(Dir::Right, at(t0, 800)),
        "the hold ends and the still engaged other axis starts at once"
    );
}

#[test]
fn d_pad_input_holds_the_latest_press_and_falls_back_to_the_previous_one() {
    let t0 = Instant::now();
    let mut state = PadState::new();
    assert_eq!(
        state.apply(pressed(PadControl::DPadUp, PAD), t0),
        move_to(Dir::Up, at(t0, 400))
    );
    assert_eq!(
        state.apply(pressed(PadControl::DPadRight, PAD), at(t0, 100)),
        move_to(Dir::Right, at(t0, 500))
    );
    assert_eq!(
        state.apply(released(PadControl::DPadRight, PAD), at(t0, 150)),
        move_to(Dir::Up, at(t0, 550)),
        "the button still held carries on at once"
    );
    // Releasing a button that is not the active direction changes nothing.
    assert_eq!(
        state.apply(pressed(PadControl::DPadLeft, PAD), at(t0, 200)),
        move_to(Dir::Left, at(t0, 600))
    );
    assert_eq!(
        state.apply(released(PadControl::DPadUp, PAD), at(t0, 250)),
        Transition::Unchanged
    );
    assert_eq!(state.held(), Some(Dir::Left));
    assert_eq!(state.deadline(), Some(at(t0, 600)));
    assert_eq!(
        state.apply(released(PadControl::DPadLeft, PAD), at(t0, 300)),
        Transition::Released
    );
    // A release with nothing held is not a transition.
    assert_eq!(
        state.apply(released(PadControl::DPadLeft, PAD), at(t0, 350)),
        Transition::Unchanged
    );
}

#[test]
fn the_d_pad_has_priority_over_the_stick_and_an_engaged_stick_continues_after_it() {
    let t0 = Instant::now();
    let mut state = PadState::new();
    assert_eq!(
        state.apply(pressed(PadControl::DPadRight, PAD), t0),
        move_to(Dir::Right, at(t0, 400))
    );
    assert_eq!(state.apply(stick_x(0.6), at(t0, 50)), Transition::Unchanged);
    assert_eq!(state.apply(stick_y(0.6), at(t0, 60)), Transition::Unchanged);
    assert_eq!(
        state.deadline(),
        Some(at(t0, 400)),
        "the D-pad keeps its schedule"
    );
    assert_eq!(
        state.apply(released(PadControl::DPadRight, PAD), at(t0, 100)),
        move_to(Dir::Right, at(t0, 500)),
        "the engaged stick continues the hold with a fresh delay (a tie goes horizontal)"
    );
    assert_eq!(
        state.apply(stick_y(0.3), at(t0, 150)),
        Transition::Unchanged
    );
    assert_eq!(state.apply(stick_x(0.3), at(t0, 200)), Transition::Released);
}

#[test]
fn another_devices_release_or_disconnect_cannot_cancel_a_hold() {
    let t0 = Instant::now();
    let mut state = PadState::new();
    assert_eq!(
        state.apply(pressed(PadControl::DPadRight, PAD), t0),
        move_to(Dir::Right, at(t0, 400))
    );
    for unrelated in [
        released(PadControl::DPadRight, OTHER),
        released(PadControl::DPadDown, OTHER),
        stick_x_from(OTHER, 0.3),
        PadEvent::Disconnected { device: OTHER },
    ] {
        assert_eq!(state.apply(unrelated, at(t0, 50)), Transition::Unchanged);
        assert_eq!(state.held(), Some(Dir::Right));
        assert_eq!(state.deadline(), Some(at(t0, 400)));
    }
    assert_eq!(state.tracked_device(), Some(PAD));

    // A direction from another device takes over...
    assert_eq!(
        state.apply(pressed(PadControl::DPadDown, OTHER), at(t0, 100)),
        move_to(Dir::Down, at(t0, 500))
    );
    assert_eq!(state.tracked_device(), Some(OTHER));
    // ...and the first device's release is now the unrelated one.
    assert_eq!(
        state.apply(released(PadControl::DPadRight, PAD), at(t0, 150)),
        Transition::Unchanged
    );
    assert_eq!(state.held(), Some(Dir::Down));
    assert_eq!(
        state.apply(released(PadControl::DPadDown, OTHER), at(t0, 200)),
        Transition::Released
    );

    // A stick direction from another device takes over too, D-pad hold or not; an idle
    // stick from it does not.
    assert_eq!(
        state.apply(pressed(PadControl::DPadLeft, PAD), at(t0, 250)),
        move_to(Dir::Left, at(t0, 650))
    );
    assert_eq!(
        state.apply(stick_x_from(OTHER, 0.3), at(t0, 300)),
        Transition::Unchanged
    );
    assert_eq!(state.tracked_device(), Some(PAD));
    assert_eq!(
        state.apply(stick_x_from(OTHER, -0.6), at(t0, 350)),
        move_to(Dir::Left, at(t0, 750)),
        "the other device's direction wins over the tracked device's D-pad hold"
    );
    assert_eq!(state.tracked_device(), Some(OTHER));
    assert_eq!(
        state.apply(released(PadControl::DPadLeft, PAD), at(t0, 400)),
        Transition::Unchanged,
        "the first device's D-pad release is not tracked any more"
    );
    assert_eq!(state.held(), Some(Dir::Left));
    assert_eq!(
        state.apply(stick_x_from(OTHER, 0.3), at(t0, 450)),
        Transition::Released
    );
}

#[test]
fn repeat_input_is_due_at_400_ms_then_every_120_ms() {
    let t0 = Instant::now();
    let mut state = PadState::new();
    assert_eq!(
        state.apply(pressed(PadControl::DPadRight, PAD), t0),
        move_to(Dir::Right, at(t0, 400))
    );
    assert_eq!(state.repeat(at(t0, 399)), Transition::Unchanged);
    assert_eq!(state.repeat(at(t0, 400)), move_to(Dir::Right, at(t0, 520)));
    assert_eq!(state.repeat(at(t0, 519)), Transition::Unchanged);
    assert_eq!(state.repeat(at(t0, 520)), move_to(Dir::Right, at(t0, 640)));
    assert_eq!(state.repeat(at(t0, 640)), move_to(Dir::Right, at(t0, 760)));
    // Slightly late keeps the cadence.
    assert_eq!(state.repeat(at(t0, 770)), move_to(Dir::Right, at(t0, 880)));
    // Nothing is due after a release.
    assert_eq!(
        state.apply(released(PadControl::DPadRight, PAD), at(t0, 800)),
        Transition::Released
    );
    assert_eq!(state.repeat(at(t0, 900)), Transition::Unchanged);
}

#[test]
fn a_late_or_early_repeat_wake_never_bursts() {
    let t0 = Instant::now();
    let mut state = PadState::new();
    assert_eq!(
        state.apply(pressed(PadControl::DPadUp, PAD), t0),
        move_to(Dir::Up, at(t0, 400))
    );
    // A wake 1000 ms late yields exactly one move, scheduled from itself.
    assert_eq!(state.repeat(at(t0, 1000)), move_to(Dir::Up, at(t0, 1120)));
    assert_eq!(state.repeat(at(t0, 1120)), move_to(Dir::Up, at(t0, 1240)));
    // A wake before the deadline changes nothing and keeps the deadline.
    assert_eq!(state.repeat(at(t0, 1130)), Transition::Unchanged);
    assert_eq!(state.deadline(), Some(at(t0, 1240)));
    // A wake with nothing held is not a transition.
    assert_eq!(state.reset(), Transition::Released);
    assert_eq!(state.repeat(at(t0, 5000)), Transition::Unchanged);
}

#[test]
fn non_direction_button_input_holds_no_state_and_schedules_nothing() {
    let t0 = Instant::now();
    let mut state = PadState::new();
    for control in [
        PadControl::South,
        PadControl::East,
        PadControl::LeftTrigger,
        PadControl::RightTrigger,
        PadControl::LeftTrigger2,
        PadControl::RightTrigger2,
    ] {
        assert_eq!(
            state.apply(pressed(control, PAD), t0),
            Transition::Unchanged
        );
        assert_eq!(
            state.apply(released(control, PAD), t0),
            Transition::Unchanged
        );
        assert_eq!(state.held(), None, "{control:?}");
        assert_eq!(state.deadline(), None, "{control:?}");
    }
    assert_eq!(
        state.tracked_device(),
        None,
        "a press edge tracks no device"
    );
}

#[test]
fn disconnect_unavailable_and_reset_cancel_only_what_is_held() {
    let t0 = Instant::now();
    let mut state = PadState::new();
    assert_eq!(
        state.apply(PadEvent::Disconnected { device: PAD }, t0),
        Transition::Unchanged
    );
    assert_eq!(
        state.apply(PadEvent::Unavailable, t0),
        Transition::Unchanged
    );
    assert_eq!(state.reset(), Transition::Unchanged);

    assert_eq!(state.apply(stick_y(0.6), t0), move_to(Dir::Up, at(t0, 400)));
    assert_eq!(
        state.apply(PadEvent::Disconnected { device: PAD }, at(t0, 10)),
        Transition::Released
    );
    assert_eq!(state.tracked_device(), None);
    assert_eq!(state.deadline(), None);

    assert_eq!(
        state.apply(stick_y(0.6), at(t0, 20)),
        move_to(Dir::Up, at(t0, 420)),
        "a re-engaged stick starts again after a disconnect"
    );
    assert_eq!(
        state.apply(PadEvent::Unavailable, at(t0, 30)),
        Transition::Released
    );
    assert_eq!(state.tracked_device(), None);
    assert_eq!(state.held(), None);

    assert_eq!(
        state.apply(pressed(PadControl::DPadLeft, PAD), at(t0, 40)),
        move_to(Dir::Left, at(t0, 440))
    );
    assert_eq!(state.reset(), Transition::Released);
    assert_eq!(
        (state.held(), state.deadline(), state.tracked_device()),
        (None, None, None)
    );
}

//! Normalization tests with synthetic gilrs events and numeric ids. No test starts gilrs: the
//! `Code` comes from `Button::to_nec` (opaque) and a full `Event` is never built.

use std::io;
use std::time::Duration;

use gilrs::ev::Code;
use gilrs::{Axis, Button, Error, EventType};

use super::{
    axis_value, normalize, start_failure, EmptyReadBurst, GamepadDeviceId, PadAxis, PadControl,
    PadEvent, SpawnError, CHANNEL_CAPACITY, READER_THREAD,
};

const PAD: GamepadDeviceId = GamepadDeviceId(7);

/// An opaque platform code: the only public way to get a `Code` without a device.
fn code() -> Code {
    Button::South
        .to_nec()
        .expect("South has a native event code")
}

fn pressed(button: PadControl) -> Option<PadEvent> {
    Some(PadEvent::ButtonPressed {
        device: PAD,
        button,
    })
}

#[test]
fn every_supported_button_input_normalizes_to_one_owned_control() {
    let cases: [(Button, PadControl); 11] = [
        (Button::South, PadControl::South),
        (Button::East, PadControl::East),
        (Button::North, PadControl::North),
        (Button::LeftTrigger, PadControl::LeftTrigger),
        (Button::RightTrigger, PadControl::RightTrigger),
        (Button::LeftTrigger2, PadControl::LeftTrigger2),
        (Button::RightTrigger2, PadControl::RightTrigger2),
        (Button::DPadUp, PadControl::DPadUp),
        (Button::DPadDown, PadControl::DPadDown),
        (Button::DPadLeft, PadControl::DPadLeft),
        (Button::DPadRight, PadControl::DPadRight),
    ];
    for (button, control) in cases {
        assert_eq!(
            normalize(PAD, &EventType::ButtonPressed(button, code())),
            Some(PadEvent::ButtonPressed {
                device: PAD,
                button: control
            }),
            "{button:?}"
        );
        assert_eq!(
            normalize(PAD, &EventType::ButtonReleased(button, code())),
            Some(PadEvent::ButtonReleased {
                device: PAD,
                button: control
            }),
            "{button:?}"
        );
    }
    // Every control is reachable, and the owned table has no extra variant.
    assert_eq!(PadControl::ALL.len(), cases.len());
    for control in PadControl::ALL {
        assert!(cases.iter().any(|(_, known)| *known == control));
    }
}

#[test]
fn bumper_and_trigger_button_input_follows_the_gilrs_names() {
    // gilrs names LB/RB `LeftTrigger`/`RightTrigger` and LT/RT `LeftTrigger2`/`RightTrigger2`.
    assert_eq!(
        normalize(PAD, &EventType::ButtonPressed(Button::LeftTrigger, code())),
        pressed(PadControl::LeftTrigger)
    );
    assert_eq!(
        normalize(PAD, &EventType::ButtonPressed(Button::RightTrigger, code())),
        pressed(PadControl::RightTrigger)
    );
    assert_eq!(
        normalize(PAD, &EventType::ButtonPressed(Button::LeftTrigger2, code())),
        pressed(PadControl::LeftTrigger2)
    );
    assert_eq!(
        normalize(
            PAD,
            &EventType::ButtonPressed(Button::RightTrigger2, code())
        ),
        pressed(PadControl::RightTrigger2)
    );
}

#[test]
fn unsupported_button_input_is_dropped() {
    for button in [
        Button::West,
        Button::C,
        Button::Z,
        Button::Select,
        Button::Start,
        Button::Mode,
        Button::LeftThumb,
        Button::RightThumb,
        Button::Unknown,
    ] {
        assert_eq!(
            normalize(PAD, &EventType::ButtonPressed(button, code())),
            None
        );
        assert_eq!(
            normalize(PAD, &EventType::ButtonReleased(button, code())),
            None
        );
    }
}

#[test]
fn axis_input_normalizes_only_the_left_stick() {
    assert_eq!(
        normalize(PAD, &EventType::AxisChanged(Axis::LeftStickX, 0.25, code())),
        Some(PadEvent::AxisChanged {
            device: PAD,
            axis: PadAxis::LeftStickX,
            value: 0.25
        })
    );
    assert_eq!(
        normalize(
            PAD,
            &EventType::AxisChanged(Axis::LeftStickY, -0.75, code())
        ),
        Some(PadEvent::AxisChanged {
            device: PAD,
            axis: PadAxis::LeftStickY,
            value: -0.75
        })
    );
    for axis in [
        Axis::RightStickX,
        Axis::RightStickY,
        Axis::LeftZ,
        Axis::RightZ,
        Axis::DPadX,
        Axis::DPadY,
        Axis::Unknown,
    ] {
        assert_eq!(
            normalize(PAD, &EventType::AxisChanged(axis, 1.0, code())),
            None
        );
    }
}

#[test]
fn axis_input_is_neutral_when_not_finite_and_clamped_otherwise() {
    for raw in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert_eq!(axis_value(raw), 0.0, "{raw}");
        assert_eq!(
            normalize(PAD, &EventType::AxisChanged(Axis::LeftStickX, raw, code())),
            Some(PadEvent::AxisChanged {
                device: PAD,
                axis: PadAxis::LeftStickX,
                value: 0.0
            })
        );
    }
    for (raw, value) in [(1.5, 1.0), (-7.0, -1.0), (0.33, 0.33), (0.0, 0.0)] {
        assert_eq!(axis_value(raw), value, "{raw}");
    }
}

#[test]
fn changed_repeated_connected_and_dropped_input_is_ignored() {
    assert_eq!(
        normalize(PAD, &EventType::ButtonChanged(Button::South, 1.0, code())),
        None
    );
    assert_eq!(
        normalize(PAD, &EventType::ButtonRepeated(Button::South, code())),
        None
    );
    assert_eq!(normalize(PAD, &EventType::Connected), None);
    assert_eq!(normalize(PAD, &EventType::Dropped), None);
    assert_eq!(
        normalize(PAD, &EventType::ForceFeedbackEffectCompleted),
        None
    );
    assert_eq!(
        normalize(PAD, &EventType::Disconnected),
        Some(PadEvent::Disconnected { device: PAD })
    );
}

#[test]
fn device_ids_are_numeric_and_lossless() {
    assert_eq!(GamepadDeviceId::from(7), PAD);
    assert_eq!(GamepadDeviceId::from(usize::MAX), GamepadDeviceId(u64::MAX));
}

#[test]
fn owned_input_events_are_send_and_static() {
    fn assert_send_static<T: Send + 'static>() {}
    assert_send_static::<PadEvent>();
    assert_send_static::<GamepadDeviceId>();
    assert_send_static::<PadControl>();
    assert_send_static::<PadAxis>();
}

#[test]
fn the_reader_is_a_named_blocking_reader_over_a_bounded_channel() {
    assert_eq!(READER_THREAD, "crosshook-gamepad");
    assert_eq!(CHANNEL_CAPACITY, 64);
    let (_tx, rx) = tokio::sync::mpsc::channel::<PadEvent>(CHANNEL_CAPACITY);
    assert_eq!(rx.capacity(), CHANNEL_CAPACITY);
}

#[test]
fn a_spawn_error_shows_only_fixed_text() {
    let error = SpawnError::from(io::Error::other("/home/user/private/device"));
    assert_eq!(error.to_string(), "the gamepad reader could not be started");
    assert!(std::error::Error::source(&error).is_some());
}

#[test]
fn a_start_failure_input_logs_only_a_fixed_category_and_no_path() {
    // Only the safely constructible variants: `NotImplemented` holds a live gilrs context and
    // is only matched where it is used, never built in a test.
    assert_eq!(
        start_failure(&Error::InvalidAxisToBtn),
        "invalid axis-button configuration"
    );
    // `Other` boxes any error. A path-bearing one and an OS error give the same fixed line:
    // the return type is `&'static str`, so nothing from inside the box can reach the log.
    let with_path = Error::Other(Box::new(io::Error::other(
        "/home/user/private/devices/event13",
    )));
    let with_os_error = Error::Other(Box::new(io::Error::from_raw_os_error(13)));
    assert_eq!(start_failure(&with_path), "device backend unavailable");
    assert_eq!(start_failure(&with_path), start_failure(&with_os_error));
    for category in [
        start_failure(&Error::InvalidAxisToBtn),
        start_failure(&with_path),
    ] {
        for leak in ["home", "user", "private", "event13", "/", "13"] {
            assert!(
                !category.contains(leak),
                "{leak:?} leaked into {category:?}"
            );
        }
    }
}

#[test]
fn the_empty_read_guard_bounds_only_a_run_of_immediate_reads() {
    let immediate = Duration::ZERO;
    let slow = Duration::from_millis(2);
    // Empties that came back slowly never count, however many.
    let mut burst = EmptyReadBurst::default();
    for _ in 0..1_000 {
        assert!(!burst.push(slow));
    }
    // A run of immediate empties is bounded exactly by the burst size...
    let mut burst = EmptyReadBurst::default();
    for _ in 0..255 {
        assert!(!burst.push(immediate));
    }
    assert!(burst.push(immediate));
    // ...a read that took the whole immediate window is not immediate, and starts the count over...
    let mut burst = EmptyReadBurst::default();
    for _ in 0..200 {
        assert!(!burst.push(immediate));
    }
    assert!(!burst.push(Duration::from_millis(1)));
    for _ in 0..255 {
        assert!(!burst.push(immediate));
    }
    assert!(burst.push(immediate));
    // ...and so does an event (the reset after a successful read).
    let mut burst = EmptyReadBurst::default();
    for _ in 0..255 {
        assert!(!burst.push(immediate));
    }
    burst.reset();
    for _ in 0..255 {
        assert!(!burst.push(immediate));
    }
    assert!(burst.push(immediate));
}

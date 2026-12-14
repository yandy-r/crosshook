//! Hotplug and Steam Input through the synthetic event source and real shell focus.

use super::*;
use crate::shell::view::chrome::TOGGLE_SIDEBAR_ID;

#[gpui::test]
fn legend_follows_the_device_driving_navigation(cx: &mut TestAppContext) {
    use crosshook_view_model::navigation::controller::{Device, PadLayout};

    let (h, cx) = open(cx);
    let xbox = Device::classify(Some(0x045e), Some(0x0b13), &[]);
    let sony = Device::classify(Some(0x054c), Some(0x0ce6), &[]);
    let deck = Device::classify(Some(0x28de), Some(0x1205), &[]);
    let sony_id = GamepadDeviceId(2);
    let deck_id = GamepadDeviceId(3);
    let generic_id = GamepadDeviceId(4);
    h.send(
        PadEvent::Devices(vec![
            (PAD, xbox),
            (sony_id, sony),
            (deck_id, deck),
            (generic_id, Device::UNIDENTIFIED),
        ]),
        cx,
    );
    let layout = |cx: &mut VisualTestContext| h.view.read_with(cx, Shell::controller_layout);
    let press = |device, cx: &mut VisualTestContext| {
        h.send(
            PadEvent::ButtonPressed {
                device,
                button: PadControl::RightTrigger,
            },
            cx,
        );
    };
    press(PAD, cx);
    assert_eq!(layout(cx), PadLayout::Xbox);
    press(sony_id, cx);
    assert_eq!(
        layout(cx),
        PadLayout::Xbox,
        "the navigation owner still holds the lock"
    );
    advance(cx, 300);
    h.send(
        PadEvent::AxisChanged {
            device: sony_id,
            axis: PadAxis::LeftStickY,
            value: 0.1,
        },
        cx,
    );
    assert_eq!(
        layout(cx),
        PadLayout::Xbox,
        "stick drift does not take over"
    );
    press(sony_id, cx);
    assert_eq!(layout(cx), PadLayout::PlayStation);
    advance(cx, 300);
    press(deck_id, cx);
    assert_eq!(layout(cx), PadLayout::SteamDeck);
    h.send(PadEvent::Disconnected { device: deck_id }, cx);
    assert_eq!(layout(cx), PadLayout::Xbox, "return to the desktop default");
    advance(cx, 41);
    press(generic_id, cx);
    assert_eq!(layout(cx), PadLayout::Generic);

    h.view.update_in(cx, |shell, _, cx| {
        shell.apply_controller_choice(
            crosshook_view_model::settings::ControllerChoice::Off,
            false,
            cx,
        );
    });
    press(sony_id, cx);
    assert_eq!(layout(cx), PadLayout::Xbox);
    assert!(!h.view.read_with(cx, |shell, _| shell.controller_mode()));
}

#[gpui::test]
fn mirrored_input_moves_once_and_hotplug_preserves_focus_and_controller_mode(
    cx: &mut TestAppContext,
) {
    use crosshook_view_model::navigation::controller::Device;
    use crosshook_widgets::icons::PadLayout;

    let (h, cx) = open(cx);
    let virtual_pad = GamepadDeviceId(2);
    let dualsense = GamepadDeviceId(3);
    let deck = Device::classify(Some(0x28de), Some(0x1205), &["Steam Deck"]);
    let steam = Device::classify(Some(0x28de), Some(0x11ff), &["Steam Virtual Gamepad"]);
    let sony = Device::classify(Some(0x054c), Some(0x0ce6), &["DualSense"]);
    let mode =
        |cx: &mut VisualTestContext| h.view.read_with(cx, |shell, _| shell.controller_mode());
    let tap = |device, button, cx: &mut VisualTestContext| {
        h.send(PadEvent::ButtonPressed { device, button }, cx);
        h.send(PadEvent::ButtonReleased { device, button }, cx);
    };
    assert!(!mode(cx));
    h.send(
        PadEvent::Devices(vec![(PAD, deck), (virtual_pad, steam)]),
        cx,
    );
    assert!(!mode(cx), "enumeration alone leaves auto mode off");

    tap(virtual_pad, PadControl::RightTrigger, cx);
    tap(virtual_pad, PadControl::RightTrigger, cx);
    assert_eq!(zone(&h, cx), Zone::Sidebar);
    assert!(mode(cx));
    assert_focused(&h, cx, &nav_id(Route::Library));
    tap(PAD, PadControl::DPadDown, cx);
    advance(cx, 10);
    tap(virtual_pad, PadControl::DPadDown, cx);
    assert_focused(&h, cx, &nav_id(Route::Install));

    // Mirrored A activates once: the sidebar toggle flips the sidebar a single time.
    tests::focus(&h.view, cx, TOGGLE_SIDEBAR_ID);
    tap(PAD, PadControl::South, cx);
    advance(cx, 10);
    tap(virtual_pad, PadControl::South, cx);
    assert!(h
        .view
        .read_with(cx, |shell, _| shell.prefs().sidebar_collapsed));
    tests::focus(&h.view, cx, nav_id(Route::Install));

    tap(virtual_pad, PadControl::RightTrigger, cx);
    assert_eq!(zone(&h, cx), Zone::Content);
    tap(virtual_pad, PadControl::LeftTrigger, cx);
    assert_focused(&h, cx, &nav_id(Route::Install));

    // A wake scan can replace the entire inventory without individual connection events.
    h.send(PadEvent::Devices(Vec::new()), cx);
    assert_eq!(zone(&h, cx), Zone::Sidebar);
    assert_focused(&h, cx, &nav_id(Route::Install));
    assert!(mode(cx));
    assert!(!h.repeating(cx));
    h.send(PadEvent::Devices(vec![(dualsense, sony)]), cx);
    advance(cx, 41);
    tap(dualsense, PadControl::RightTrigger, cx);
    assert_eq!(zone(&h, cx), Zone::Content);
    assert_eq!(
        h.view.read_with(cx, Shell::controller_layout),
        PadLayout::PlayStation
    );
    tap(dualsense, PadControl::LeftTrigger, cx);
    assert_eq!(zone(&h, cx), Zone::Sidebar);
    assert_focused(&h, cx, &nav_id(Route::Install));

    h.send(
        PadEvent::ButtonPressed {
            device: dualsense,
            button: PadControl::DPadDown,
        },
        cx,
    );
    assert_focused(&h, cx, &nav_id(Route::Health));
    assert!(h.repeating(cx));
    h.send(PadEvent::Resumed, cx);
    advance(cx, 500);
    assert_focused(&h, cx, &nav_id(Route::Health));
    assert!(!h.repeating(cx));

    h.view.update_in(cx, |shell, _, cx| {
        shell.apply_controller_choice(
            crosshook_view_model::settings::ControllerChoice::Off,
            false,
            cx,
        );
    });
    tap(dualsense, PadControl::RightTrigger, cx);
    assert_eq!(zone(&h, cx), Zone::Sidebar);
    assert!(!mode(cx));
    cx.simulate_keystrokes("f6");
    assert_eq!(zone(&h, cx), Zone::Content);
}

#[gpui::test]
fn a_virtual_press_that_arrives_first_keeps_repeating_after_mirror_detection(
    cx: &mut TestAppContext,
) {
    let (h, cx) = open(cx);
    let virtual_pad = steam_and_xbox(&h, cx);
    to_sidebar(&h, cx);
    h.send(
        PadEvent::ButtonPressed {
            device: virtual_pad,
            button: PadControl::DPadDown,
        },
        cx,
    );
    assert_focused(&h, cx, &nav_id(Route::Library));
    advance(cx, 10);
    h.send(pressed(PadControl::DPadDown), cx);
    assert_focused(&h, cx, &nav_id(Route::Install));
    assert!(h.repeating(cx));

    advance(cx, 400);
    assert_focused(&h, cx, &nav_id(Route::Health));
    h.send(
        PadEvent::ButtonReleased {
            device: virtual_pad,
            button: PadControl::DPadDown,
        },
        cx,
    );
    assert!(!h.repeating(cx));
}

fn steam_and_xbox(h: &Harness, cx: &mut VisualTestContext) -> GamepadDeviceId {
    use crosshook_view_model::navigation::controller::Device;

    let virtual_pad = GamepadDeviceId(2);
    h.send(
        PadEvent::Devices(vec![
            (PAD, Device::classify(Some(0x045e), Some(0x0b13), &["Xbox"])),
            (
                virtual_pad,
                Device::classify(Some(0x28de), Some(0x11ff), &["Steam Virtual Gamepad"]),
            ),
        ]),
        cx,
    );
    virtual_pad
}

#[gpui::test]
fn a_mirrored_confirm_transfers_an_already_held_stick(cx: &mut TestAppContext) {
    let (h, cx) = open(cx);
    let virtual_pad = steam_and_xbox(&h, cx);
    to_sidebar(&h, cx);

    h.send(stick_y(-1.0), cx);
    let virtual_stick = |value| PadEvent::AxisChanged {
        device: virtual_pad,
        axis: PadAxis::LeftStickY,
        value,
    };
    h.send(virtual_stick(-1.0), cx);
    assert_focused(&h, cx, &nav_id(Route::Install));
    assert_eq!(h.held(cx), Some(Dir::Down));

    h.send(
        PadEvent::ButtonPressed {
            device: virtual_pad,
            button: PadControl::South,
        },
        cx,
    );
    advance(cx, 10);
    h.tap(PadControl::South, cx);
    assert_eq!(h.held(cx), Some(Dir::Down));
    assert!(h.repeating(cx));

    h.send(virtual_stick(0.0), cx);
    assert!(!h.repeating(cx));
}

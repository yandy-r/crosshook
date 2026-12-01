//! The controller's route contract against the real Library page (`#[gpui::test]`): a
//! controller source over a synthetic channel attached to the shell that `super::open` builds
//! with the real `LibraryHost`, so the page's declared default is actually drawn. No test
//! starts the reader or reads a device.

use crosshook_widgets::focus::{FocusId, Zone};
use gpui::{AppContext as _, Entity, TestAppContext, VisualTestContext};
use tokio::sync::mpsc;

use super::{library_backend, open};
use crate::bridge::gamepad::CHANNEL_CAPACITY;
use crate::input::gamepad::{Gamepad, GamepadDeviceId, PadControl, PadEvent};
use crate::screens::library::toolbar::SEARCH_ID;
use crate::shell::{Route, Shell};

/// The one device the synthetic controller reader reports.
const PAD: GamepadDeviceId = GamepadDeviceId(1);

/// Presses and releases a controller button through the attached source, flushing after each.
fn tap(tx: &mpsc::Sender<PadEvent>, button: PadControl, cx: &mut VisualTestContext) {
    for event in [
        PadEvent::ButtonPressed {
            device: PAD,
            button,
        },
        PadEvent::ButtonReleased {
            device: PAD,
            button,
        },
    ] {
        tx.try_send(event)
            .expect("the synthetic channel is never full");
        cx.run_until_parked();
    }
}

/// The focused control and its zone.
fn landed(view: &Entity<Shell>, cx: &mut VisualTestContext) -> (Option<FocusId>, Zone) {
    view.read_with(cx, |shell, _| {
        (
            shell.focus().zones().focused().cloned(),
            shell.focus().zones().zone(),
        )
    })
}

/// With its real page the Library draws the route's declared default, `library.search` (a
/// hostless shell only draws the Classic placeholder), so the controller's default paths land
/// on the search box, in the content zone.
#[gpui::test]
fn the_controller_lands_on_the_declared_search_default(cx: &mut TestAppContext) {
    let search = Route::Library.info().gamepad.default_focus;
    assert_eq!(search, SEARCH_ID);
    let (view, cx, _) = open(cx, library_backend(), true);
    // A controller source over a synthetic channel, attached as production attaches its reader.
    let (tx, rx) = mpsc::channel(CHANNEL_CAPACITY);
    let gamepad = cx.update(|_, cx| cx.new(|cx| Gamepad::from_receiver(rx, cx)));
    view.update_in(cx, |shell, window, cx| {
        shell.attach_gamepad(&gamepad, window, cx);
    });
    // A test window starts inactive: the user focuses it before touching the controller.
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    let on_search = (Some(FocusId::from(search)), Zone::Content);
    // A first direction lands on the declared default, like a sync.
    tap(&tx, PadControl::DPadDown, cx);
    assert_eq!(landed(&view, cx), on_search);
    // From the sidebar, B returns to it: skip to the declared default.
    let nav = FocusId::from(format!("nav.{}", Route::Library.info().id));
    let done = view.update_in(cx, |shell, window, cx| {
        shell.focus_control(&nav, window, cx)
    });
    assert!(done);
    cx.run_until_parked();
    tap(&tx, PadControl::East, cx);
    assert_eq!(landed(&view, cx), on_search);

    for route in [Route::Settings, Route::Library, Route::Discover] {
        view.update_in(cx, |shell, window, cx| shell.navigate(route, window, cx));
        cx.run_until_parked();
    }
    view.update_in(cx, Shell::go_back);
    cx.run_until_parked();
    assert!(view.update_in(cx, |shell, window, cx| {
        shell.focus_control(&FocusId::from(SEARCH_ID), window, cx)
    }));
    cx.run_until_parked();
    // Both history directions are available, but the actual Library search owns input.
    let assert_unchanged = |cx: &mut VisualTestContext| {
        view.read_with(cx, |shell, _| {
            assert_eq!(shell.route(), Route::Library);
            assert!(shell.history().can_go_back());
            assert!(shell.history().can_go_forward());
        });
        assert_eq!(landed(&view, cx), on_search);
    };
    tap(&tx, PadControl::East, cx);
    assert_unchanged(cx);
    for key in ["alt-left", "alt-right"] {
        cx.simulate_keystrokes(key);
        cx.run_until_parked();
        assert_unchanged(cx);
    }
}

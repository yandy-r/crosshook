//! Controller navigation through the real shell (`#[gpui::test]`): a [`Gamepad`] over a
//! synthetic channel, attached with [`Shell::attach_gamepad`], its intents dispatched as real
//! keystrokes and actions. No test starts the reader or reads a device. The route triggers and
//! the all-route contracts are in `contract`.
//!
//! The shell here has no page hosts, so the Library route draws the Classic placeholder in place
//! of its declared default (`library.search`); the placeholder is that route's documented
//! hostless fallback, and the tests say so where they rely on it.

mod contract;
mod hotplug;
mod legend;

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use crosshook_widgets::focus::{A11y, Dir, Role, Zone};
use crosshook_widgets::overlay::ModalSpec;
use gpui::{div, AppContext as _, Entity, ParentElement as _, TestAppContext, VisualTestContext};
use tokio::sync::mpsc;

use super::chrome::nav_id;
use super::tests::{self, HostLog, DEFAULTS};
use super::{Shell, OPEN_CLASSIC_ID};
use crate::bridge::gamepad::CHANNEL_CAPACITY;
use crate::input::gamepad::{
    Gamepad, GamepadDeviceId, GamepadIntent, PadAxis, PadControl, PadEvent,
};
use crate::shell::route::Route;

/// The one device the synthetic reader reports.
const PAD: GamepadDeviceId = GamepadDeviceId(1);
/// A desk window: the full sidebar, the Library's inspector and the console drawer.
const DESK: (f32, f32) = (1440.0, 900.0);

/// The real shell with a controller source over a synthetic channel attached.
struct Harness {
    view: Entity<Shell>,
    gamepad: Entity<Gamepad>,
    tx: mpsc::Sender<PadEvent>,
    log: Rc<RefCell<HostLog>>,
}

/// Opens the shell on an active window with a controller source attached.
fn open(cx: &mut TestAppContext) -> (Harness, &mut VisualTestContext) {
    let (view, cx, log) = tests::open(cx, DEFAULTS, DESK);
    let (tx, rx) = mpsc::channel(CHANNEL_CAPACITY);
    let gamepad = cx.update(|_, cx| cx.new(|cx| Gamepad::from_receiver(rx, cx)));
    view.update_in(cx, |shell, window, cx| {
        shell.attach_gamepad(&gamepad, window, cx);
    });
    // A test window starts inactive: the user focuses it before touching the controller.
    activate(cx);
    let harness = Harness {
        view,
        gamepad,
        tx,
        log,
    };
    (harness, cx)
}

/// The user focuses the window.
fn activate(cx: &mut VisualTestContext) {
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
}

impl Harness {
    /// Delivers one event as the reader would, and lets everything it triggers run.
    fn send(&self, event: PadEvent, cx: &mut VisualTestContext) {
        self.tx
            .try_send(event)
            .expect("the synthetic channel is never full");
        cx.run_until_parked();
    }

    /// Presses and releases `button`: one intent, no hold.
    fn tap(&self, button: PadControl, cx: &mut VisualTestContext) {
        self.send(pressed(button), cx);
        self.send(released(button), cx);
    }

    fn held(&self, cx: &mut VisualTestContext) -> Option<Dir> {
        cx.update(|_, cx| self.gamepad.read(cx).held())
    }

    fn repeating(&self, cx: &mut VisualTestContext) -> bool {
        cx.update(|_, cx| self.gamepad.read(cx).repeating())
    }

    fn handoffs(&self) -> u32 {
        self.log.borrow().handoffs
    }
}

fn pressed(button: PadControl) -> PadEvent {
    PadEvent::ButtonPressed {
        device: PAD,
        button,
    }
}

fn released(button: PadControl) -> PadEvent {
    PadEvent::ButtonReleased {
        device: PAD,
        button,
    }
}

/// The left stick's Y axis; positive is up.
fn stick_y(value: f32) -> PadEvent {
    PadEvent::AxisChanged {
        device: PAD,
        axis: PadAxis::LeftStickY,
        value,
    }
}

/// Moves the fake clock forward and runs everything that became due.
fn advance(cx: &mut VisualTestContext, ms: u64) {
    cx.executor().advance_clock(Duration::from_millis(ms));
    cx.run_until_parked();
}

fn zone(h: &Harness, cx: &mut VisualTestContext) -> Zone {
    h.view
        .read_with(cx, |shell, _| shell.focus().zones().zone())
}

fn focused(h: &Harness, cx: &mut VisualTestContext) -> Option<String> {
    tests::focused(&h.view, cx)
}

/// Asserts the focused control's id.
fn assert_focused(h: &Harness, cx: &mut VisualTestContext, expected: &str) {
    assert_eq!(focused(h, cx).as_deref(), Some(expected));
}

fn route(h: &Harness, cx: &mut VisualTestContext) -> Route {
    tests::route(&h.view, cx)
}

fn navigate(h: &Harness, cx: &mut VisualTestContext, to: Route) {
    tests::navigate(&h.view, cx, to);
}

/// From a cold window into the sidebar, onto its first entry. The zone hint starts at the
/// content, so RB visits the Library's inspector first.
fn to_sidebar(h: &Harness, cx: &mut VisualTestContext) {
    h.tap(PadControl::RightTrigger, cx);
    h.tap(PadControl::RightTrigger, cx);
    assert_eq!(zone(h, cx), Zone::Sidebar);
    assert_focused(h, cx, &nav_id(Route::Library));
}

/// Opens a sectioned dialog (header/body/footer, one button each) like the wizard;
/// returns whether it opened, plus its three focus ids.
fn open_sectioned_dialog(
    h: &Harness,
    cx: &mut VisualTestContext,
) -> (bool, String, String, String) {
    let mut ids = (String::new(), String::new(), String::new());
    let opened = h.view.update(cx, |shell, cx| {
        let id = shell.overlays.open_modal(
            ModalSpec::new("Sectioned").sections(["header", "body", "footer"]),
            |modal, focus, window, cx| {
                let header = modal
                    .focusable_in(
                        "header",
                        "head",
                        A11y::new(Role::Button, "Head"),
                        div().child("H"),
                    )
                    .build(focus, window, cx);
                let body = modal
                    .focusable_in(
                        "body",
                        "body",
                        A11y::new(Role::Button, "Body"),
                        div().child("B"),
                    )
                    .build(focus, window, cx);
                let foot = modal
                    .focusable_in(
                        "footer",
                        "foot",
                        A11y::new(Role::Button, "Foot"),
                        div().child("F"),
                    )
                    .build(focus, window, cx);
                gpui::IntoElement::into_any_element(div().child(body).child(header).child(foot))
            },
            cx,
        );
        if let Some(id) = id {
            ids = (
                format!("overlay.{}.head", id.get()),
                format!("overlay.{}.body", id.get()),
                format!("overlay.{}.foot", id.get()),
            );
        }
        id.is_some()
    });
    cx.run_until_parked();
    (opened, ids.0, ids.1, ids.2)
}

/// Opens a dialog with one OK button; returns whether it opened.
fn open_dialog(h: &Harness, cx: &mut VisualTestContext, label: &str) -> bool {
    let opened = h.view.update(cx, |shell, cx| {
        shell
            .overlays
            .open_modal(
                ModalSpec::new(label),
                |modal, focus, window, cx| {
                    modal
                        .focusable("ok", A11y::new(Role::Button, "OK"), div().child("OK"))
                        .build(focus, window, cx)
                },
                cx,
            )
            .is_some()
    });
    cx.run_until_parked();
    opened
}

/// How many overlays are open.
fn depth(h: &Harness, cx: &mut VisualTestContext) -> usize {
    h.view.read_with(cx, |shell, cx| shell.overlays.depth(cx))
}

#[gpui::test]
fn a_without_focus_does_nothing_and_the_first_move_lands_in_the_content(cx: &mut TestAppContext) {
    let (h, cx) = open(cx);
    assert!(cx.update(|window, _| window.is_window_active()));
    assert_eq!(focused(&h, cx), None, "a fresh window focuses nothing");

    // A is a no-op: nothing is focused, and the Classic button is not activated unseen.
    h.tap(PadControl::South, cx);
    assert_eq!(focused(&h, cx), None);
    assert_eq!(h.handoffs(), 0);
    assert_eq!(route(&h, cx), Route::Library);

    // The first direction lands like a sync on the content's landing item, without moving:
    // the Classic placeholder here (the Library's own `library.search` once its host is given).
    h.tap(PadControl::DPadDown, cx);
    assert_eq!(zone(&h, cx), Zone::Content);
    assert_focused(&h, cx, OPEN_CLASSIC_ID);
    assert_eq!(h.handoffs(), 0, "moving activates nothing");
}

#[gpui::test]
fn bumpers_cycle_the_routes_zones_like_f6_and_are_inert_under_a_dialog(cx: &mut TestAppContext) {
    let (h, cx) = open(cx);
    // Cold, the zone hint is the content: RB visits the Library's inspector, then the sidebar.
    h.tap(PadControl::RightTrigger, cx);
    assert_eq!(zone(&h, cx), Zone::Inspector);
    h.tap(PadControl::RightTrigger, cx);
    assert_eq!(zone(&h, cx), Zone::Sidebar);
    assert_focused(&h, cx, &nav_id(Route::Library));
    // LB goes back the way RB came; RB returns to the sidebar's remembered entry.
    h.tap(PadControl::LeftTrigger, cx);
    assert_eq!(zone(&h, cx), Zone::Inspector);
    h.tap(PadControl::RightTrigger, cx);
    assert_focused(&h, cx, &nav_id(Route::Library));

    // Settings has no inspector: its zones are the sidebar and the content only.
    navigate(&h, cx, Route::Settings);
    h.tap(PadControl::RightTrigger, cx);
    assert_eq!(zone(&h, cx), Zone::Content);
    h.tap(PadControl::RightTrigger, cx);
    assert_eq!(zone(&h, cx), Zone::Sidebar, "no inspector on Settings");

    // A dialog traps focus: the bumpers change nothing until it is closed.
    assert!(open_dialog(&h, cx, "Test dialog"));
    h.tap(PadControl::RightTrigger, cx);
    h.tap(PadControl::LeftTrigger, cx);
    assert_eq!(zone(&h, cx), Zone::Overlay);
    assert_eq!(depth(&h, cx), 1);
}

#[gpui::test]
fn bumpers_cycle_a_sectioned_dialogs_sections_and_b_still_closes_it(cx: &mut TestAppContext) {
    let (h, cx) = open(cx);
    let (opened, head, body, foot) = open_sectioned_dialog(&h, cx);
    assert!(opened);
    assert_eq!(depth(&h, cx), 1);
    // Opens on the first registered control (the body); RB then walks the declared order.
    assert_focused(&h, cx, &body);
    h.tap(PadControl::RightTrigger, cx);
    assert_eq!(
        focused(&h, cx).as_deref(),
        Some(foot.as_str()),
        "RB body → footer"
    );
    h.tap(PadControl::RightTrigger, cx);
    assert_eq!(
        focused(&h, cx).as_deref(),
        Some(head.as_str()),
        "RB footer → header wraps"
    );
    h.tap(PadControl::RightTrigger, cx);
    assert_eq!(
        focused(&h, cx).as_deref(),
        Some(body.as_str()),
        "RB header → body"
    );
    h.tap(PadControl::LeftTrigger, cx);
    assert_eq!(
        focused(&h, cx).as_deref(),
        Some(head.as_str()),
        "LB reverses body → header"
    );
    assert_eq!(depth(&h, cx), 1, "cycling never closes the dialog");
    // B still closes the dialog and focus returns to the page.
    h.tap(PadControl::East, cx);
    assert_eq!(depth(&h, cx), 0, "B closed the dialog");
}

#[gpui::test]
fn directions_are_the_arrow_keys_and_a_held_direction_repeats(cx: &mut TestAppContext) {
    let (h, cx) = open(cx);
    to_sidebar(&h, cx);

    // D-pad down moves at once, then after 400 ms, then every 120 ms, like a held arrow key.
    h.send(pressed(PadControl::DPadDown), cx);
    assert_focused(&h, cx, &nav_id(Route::Install));
    assert!(h.repeating(cx));
    advance(cx, 399);
    assert_focused(&h, cx, &nav_id(Route::Install));
    advance(cx, 1);
    assert_focused(&h, cx, &nav_id(Route::Health));
    advance(cx, 119);
    assert_focused(&h, cx, &nav_id(Route::Health));
    advance(cx, 1);
    assert_focused(&h, cx, &nav_id(Route::HostTools));
    h.send(released(PadControl::DPadDown), cx);
    assert!(!h.repeating(cx));
    advance(cx, 1_000);
    assert_focused(&h, cx, &nav_id(Route::HostTools));

    // Up steps back.
    h.tap(PadControl::DPadUp, cx);
    assert_focused(&h, cx, &nav_id(Route::Health));
    // Right hands off to the content's nearest control; Left returns to the sidebar's entry.
    h.tap(PadControl::DPadRight, cx);
    assert_eq!(zone(&h, cx), Zone::Content);
    assert_focused(&h, cx, OPEN_CLASSIC_ID);
    h.tap(PadControl::DPadLeft, cx);
    assert_eq!(zone(&h, cx), Zone::Sidebar);
    assert_focused(&h, cx, &nav_id(Route::Health));
    // The left stick drives the same arrows: down is negative Y.
    h.send(stick_y(-0.9), cx);
    assert_focused(&h, cx, &nav_id(Route::HostTools));
    assert!(h.repeating(cx));
    h.send(stick_y(0.0), cx);
    assert!(!h.repeating(cx));
    assert_eq!(h.held(cx), None);
}

#[gpui::test]
fn a_activates_and_b_returns_to_content_then_goes_back(cx: &mut TestAppContext) {
    let (h, cx) = open(cx);
    to_sidebar(&h, cx);
    h.tap(PadControl::DPadDown, cx);
    assert_focused(&h, cx, &nav_id(Route::Install));
    // A is Enter: move to Health and open it. This shell has no Health host, so
    // like Install's hostless fallback the sidebar selection keeps focus.
    h.tap(PadControl::DPadDown, cx);
    assert_focused(&h, cx, &nav_id(Route::Health));
    h.tap(PadControl::South, cx);
    assert_eq!(route(&h, cx), Route::Health);
    assert_focused(&h, cx, &nav_id(Route::Health));
    // B returns to the content: Back is its first control without the page.
    h.tap(PadControl::East, cx);
    assert_eq!(zone(&h, cx), Zone::Content);
    assert_focused(&h, cx, crate::shell::view::chrome::BACK_ID);
    assert_eq!(
        route(&h, cx),
        Route::Health,
        "B outside the content only moves focus"
    );
    assert_eq!(h.handoffs(), 0, "moving focus hands nothing off");
    // At the content root, B goes back in history.
    h.tap(PadControl::East, cx);
    assert_eq!(route(&h, cx), Route::Library);
}

#[gpui::test]
fn b_closes_only_the_top_overlay_before_touching_focus_or_history(cx: &mut TestAppContext) {
    let (h, cx) = open(cx);
    // A first switch lands on Install's hostless fallback: the native field
    // is not drawn without a host, so Back is the first content control.
    h.tap(PadControl::RightTrigger2, cx);
    assert_eq!(route(&h, cx), Route::Install);
    assert_focused(&h, cx, crate::shell::view::chrome::BACK_ID);
    assert!(open_dialog(&h, cx, "First"));
    assert!(open_dialog(&h, cx, "Second"));
    assert_eq!(depth(&h, cx), 2);

    // Under the dialogs the triggers are inert too: a route never switches beneath one.
    h.tap(PadControl::RightTrigger2, cx);
    h.tap(PadControl::LeftTrigger2, cx);
    assert_eq!(route(&h, cx), Route::Install);
    assert_eq!(depth(&h, cx), 2);

    // B closes one dialog at a time, the top one first; history waits.
    h.tap(PadControl::East, cx);
    assert_eq!(depth(&h, cx), 1);
    assert_eq!(route(&h, cx), Route::Install);
    h.tap(PadControl::East, cx);
    assert_eq!(depth(&h, cx), 0);
    assert_eq!(
        route(&h, cx),
        Route::Install,
        "history moves once every overlay is closed"
    );
    assert_focused(&h, cx, crate::shell::view::chrome::BACK_ID);
    h.tap(PadControl::East, cx);
    assert_eq!(route(&h, cx), Route::Library);
}

#[gpui::test]
fn an_inactive_window_drops_input_and_a_blur_clears_a_hold(cx: &mut TestAppContext) {
    let (h, cx) = open(cx);
    to_sidebar(&h, cx);
    h.send(pressed(PadControl::DPadDown), cx);
    assert_focused(&h, cx, &nav_id(Route::Install));
    assert_eq!(h.held(cx), Some(Dir::Down));
    // The user switches away: the shell's activation tracking clears the hold and the schedule.
    cx.deactivate_window();
    assert_eq!(h.held(cx), None);
    assert!(!h.repeating(cx));
    advance(cx, 1_000);
    assert_focused(&h, cx, &nav_id(Route::Install));

    // While inactive the source rejects events, and the shell drops intents handed to it
    // directly: A on the focused Install entry does not fire.
    h.send(pressed(PadControl::DPadDown), cx);
    assert!(!h.repeating(cx));
    cx.update(|window, cx| Shell::handle_gamepad(GamepadIntent::Confirm, window, cx));
    cx.run_until_parked();
    assert_eq!(route(&h, cx), Route::Library);

    // Back in focus, the same press moves again.
    activate(cx);
    assert!(cx.update(|window, _| window.is_window_active()));
    h.tap(PadControl::DPadDown, cx);
    assert_focused(&h, cx, &nav_id(Route::Health));
}

#[gpui::test]
fn controller_selects_palette_results_and_restores_focus_on_back(cx: &mut TestAppContext) {
    let (h, cx) = open(cx);
    tests::focus(&h.view, cx, super::chrome::COMMAND_PALETTE_ID);
    cx.simulate_keystrokes("ctrl-k");
    let query = tests::focused(&h.view, cx).unwrap();
    assert!(query.ends_with(".query"));
    h.tap(PadControl::LeftTrigger, cx);
    h.tap(PadControl::RightTrigger, cx);
    assert_eq!(tests::focused(&h.view, cx).as_deref(), Some(query.as_str()));
    h.tap(PadControl::East, cx);
    assert_eq!(
        tests::focused(&h.view, cx).as_deref(),
        Some(super::chrome::COMMAND_PALETTE_ID)
    );

    cx.simulate_keystrokes("ctrl-k");
    h.tap(PadControl::DPadDown, cx);
    h.tap(PadControl::South, cx);
    assert_eq!(tests::route(&h.view, cx), Route::Install);
}

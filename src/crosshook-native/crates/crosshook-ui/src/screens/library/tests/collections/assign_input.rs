//! The assign popover (Classic `CollectionAssignMenu`) driven by one input device only:
//! keyboard roving with Escape (the ported `collections.spec.ts` scenario), and a controller
//! with no keyboard or pointer at all.

use gpui::AppContext as _;
use tokio::sync::mpsc;

use super::*;
use crate::bridge::gamepad::CHANNEL_CAPACITY;
use crate::input::gamepad::{Gamepad, GamepadDeviceId, PadControl, PadEvent};

const PAD: GamepadDeviceId = GamepadDeviceId(1);

/// Presses and releases a controller button, flushing after each edge.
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

fn focused_id(view: &Entity<Shell>, cx: &mut VisualTestContext) -> String {
    focused(view, cx)
        .map(|id| id.as_str().to_owned())
        .unwrap_or_default()
}

/// Opens the second card's assign popover with the keyboard: card menu, then Add to collection….
fn open_assign_by_keyboard(view: &Entity<Shell>, cx: &mut VisualTestContext) {
    focus(view, cx, crate::screens::library::grid::GRID_ID);
    cx.simulate_keystrokes("right");
    cx.run_until_parked();
    cx.simulate_keystrokes("shift-f10 a enter");
    cx.run_until_parked();
    assert_eq!(depth(view, cx), 1, "the assign popover is open");
}

/// Classic: collections.spec.ts › assign menu opens on library card context menu and keyboard
/// navigates: arrows rove over the collection
/// rows and New collection… and wrap; Escape closes and focus returns to the card.
#[gpui::test]
fn the_assign_popover_roves_wraps_and_closes_with_escape(cx: &mut TestAppContext) {
    let (view, cx, store) = open_with_collections(cx);
    open_assign_by_keyboard(&view, cx);
    let first = focused_id(&view, cx);
    assert!(!first.is_empty(), "the popover focuses its first row");

    // Walk down until focus comes back to the first row: every stop is a distinct control.
    let mut stops = vec![first.clone()];
    for _ in 0..8 {
        cx.simulate_keystrokes("down");
        cx.run_until_parked();
        let now = focused_id(&view, cx);
        if now == first {
            break;
        }
        stops.push(now);
    }
    assert_eq!(focused_id(&view, cx), first, "down wraps to the first row");
    assert!(stops.len() >= 2, "rows plus New collection…: {stops:?}");
    cx.simulate_keystrokes("up");
    cx.run_until_parked();
    assert_eq!(
        focused_id(&view, cx),
        *stops.last().expect("a last stop"),
        "up wraps to the last row"
    );

    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(depth(&view, cx), 0);
    assert_eq!(
        focused(&view, cx),
        Some(FocusId::from(crate::screens::library::grid::GRID_ID))
    );
    assert!(store.0.borrow().writes.is_empty(), "roving writes nothing");
}

/// The controller alone: Y opens the card menu, the D-pad reaches Add to collection…, A
/// opens the popover and toggles a row, and B closes it with focus back on the card.
#[gpui::test]
fn the_assign_popover_is_operable_by_controller_only(cx: &mut TestAppContext) {
    let (view, cx, store) = open_with_collections(cx);
    let (tx, rx) = mpsc::channel(CHANNEL_CAPACITY);
    let gamepad = cx.update(|_, cx| cx.new(|cx| Gamepad::from_receiver(rx, cx)));
    view.update_in(cx, |shell, window, cx| {
        shell.attach_gamepad(&gamepad, window, cx);
    });
    cx.run_until_parked();
    // Setup only: the card is the starting point, as after any D-pad walk of the grid.
    focus(&view, cx, crate::screens::library::grid::GRID_ID);

    tap(&tx, PadControl::North, cx);
    assert_eq!(depth(&view, cx), 1, "Y opens the card menu");
    // Launch, Open details, Favorite, Add to collection….
    for _ in 0..3 {
        tap(&tx, PadControl::DPadDown, cx);
    }
    tap(&tx, PadControl::South, cx);
    assert_eq!(depth(&view, cx), 1, "the popover replaced the card menu");
    assert_eq!(store.0.borrow().reads, 1);

    // A on the first collection row adds the card's game, and the popover closes.
    tap(&tx, PadControl::South, cx);
    assert_eq!(store.0.borrow().writes.len(), 1, "A toggled one membership");
    assert!(store.0.borrow().writes[0].2, "the row was added");
    assert_eq!(depth(&view, cx), 0);
    assert_eq!(
        focused(&view, cx),
        Some(FocusId::from(crate::screens::library::grid::GRID_ID))
    );

    // Reopen and back out with B: nothing more is written.
    tap(&tx, PadControl::North, cx);
    for _ in 0..3 {
        tap(&tx, PadControl::DPadDown, cx);
    }
    tap(&tx, PadControl::South, cx);
    assert_eq!(depth(&view, cx), 1);
    tap(&tx, PadControl::East, cx);
    assert_eq!(depth(&view, cx), 0, "B closes the popover");
    assert_eq!(
        focused(&view, cx),
        Some(FocusId::from(crate::screens::library::grid::GRID_ID))
    );
    assert_eq!(store.0.borrow().writes.len(), 1);
}

/// Classic: collections.spec.ts › assign menu opens on library card context menu and keyboard
/// navigates (the accessible half): the popover is a named menu whose stops are one menu item
/// per collection ("Add to ..." or "Remove from ...") and "New collection...", each named, and
/// focus walks exactly those stops in order.
#[gpui::test]
fn the_assign_popover_stops_are_named_menu_items(cx: &mut TestAppContext) {
    use crate::screens::a11y_names::{audit, recorded};
    use crosshook_widgets::a11y::snapshot;
    use gpui::accesskit::Role;

    cx.update(|cx| cx.set_global(snapshot::Recorder::default()));
    let (view, cx, _store) = open_with_collections(cx);
    open_assign_by_keyboard(&view, cx);

    let nodes = recorded(cx);
    let menu: Vec<_> = nodes
        .iter()
        .filter(|(key, role, _)| key.starts_with("overlay.") && *role == Role::Menu)
        .collect();
    assert_eq!(menu.len(), 1, "one named popover: {nodes:?}");
    assert!(!menu[0].2.trim().is_empty(), "the popover is named");

    let items: Vec<(String, String)> = nodes
        .iter()
        .filter(|(_, role, _)| *role == Role::MenuItem)
        .map(|(key, _, name)| (key.clone(), name.clone()))
        .collect();
    let names: Vec<&str> = items.iter().map(|(_, name)| name.as_str()).collect();
    assert_eq!(
        names,
        ["Add to RPGs", "Add to Co-op", "New collection\u{2026}"],
        "{items:?}"
    );

    // The keyboard walks these same stops, in this order, and wraps.
    let mut walked = vec![focused_id(&view, cx)];
    for _ in 1..items.len() {
        cx.simulate_keystrokes("down");
        cx.run_until_parked();
        walked.push(focused_id(&view, cx));
    }
    let keys: Vec<String> = items.into_iter().map(|(key, _)| key).collect();
    assert_eq!(walked, keys, "focus rests on each named item in turn");

    let report = audit(cx, Some("overlay."));
    assert!(report.interactive >= 3, "{report:?}");
    report.assert_clean();
}

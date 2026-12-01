//! A split whose `max` is larger than its container: the sized pane is drawn within the
//! container so the handle and the other pane stay on screen, a restored size is kept (and comes
//! back when the window grows), and drags and keys never report a size that does not fit.

use gpui::{point, px, size, Modifiers, MouseButton, TestAppContext, VisualTestContext};

use super::{focus_handle, keys, model, open_in, rect, Harness, LIMITS};
use crate::split::{Axis, SizedPane, SplitChange, SplitModel};

/// A window narrower than [`LIMITS`]`.max` (600) plus the 8 px handle.
const NARROW: (f32, f32) = (400.0, 500.0);
/// The room it leaves the sized pane: 400 - 8.
const ROOM: u32 = 392;
const Y: f32 = 300.0;

fn open_narrow(
    cx: &mut TestAppContext,
    model: SplitModel,
) -> (gpui::Entity<Harness>, &mut VisualTestContext) {
    open_in(cx, NARROW, Axis::Horizontal, SizedPane::First, model)
}

fn handle_x(cx: &mut VisualTestContext) -> f32 {
    let [x, _, w, _] = rect(cx, "split-handle:demo").expect("handle drawn");
    x + w / 2.0
}

/// Presses the handle, drags it to `to` and releases there.
fn drag(cx: &mut VisualTestContext, to: f32) {
    let from = point(px(handle_x(cx)), px(Y));
    cx.simulate_mouse_move(from, None, Modifiers::none());
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(point(px(to), px(Y)), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(point(px(to), px(Y)), MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
}

fn committed(view: &gpui::Entity<Harness>, cx: &mut VisualTestContext) -> Vec<SplitChange> {
    view.read_with(cx, |h, _| h.committed())
}

#[gpui::test]
fn a_restored_size_larger_than_the_container_is_kept_but_drawn_within_it(cx: &mut TestAppContext) {
    let restored = SplitModel::restore(LIMITS, Some(600), false);
    let (view, cx) = open_narrow(cx, restored);
    assert_eq!(model(&view, cx), (600, false, ROOM), "stored size kept");
    assert_eq!(
        rect(cx, "split-first:demo").map(|r| r[2]),
        Some(ROOM as f32)
    );
    let [x, _, w, _] = rect(cx, "split-handle:demo").expect("handle drawn");
    assert_eq!((x, w), (ROOM as f32, 8.0), "the handle stays on screen");
    assert!(view.read_with(cx, |h, _| h.sink.borrow().is_empty()));

    // The window grows: the stored size comes back.
    cx.simulate_resize(size(px(1000.0), px(500.0)));
    cx.run_until_parked();
    assert_eq!(model(&view, cx), (600, false, 600));
    assert_eq!(rect(cx, "split-first:demo").map(|r| r[2]), Some(600.0));
}

#[gpui::test]
fn a_drag_past_the_container_edge_stops_at_what_fits(cx: &mut TestAppContext) {
    let (view, cx) = open_narrow(cx, SplitModel::new(LIMITS));
    drag(cx, 5_000.0);
    assert_eq!(model(&view, cx), (ROOM, false, ROOM));
    assert_eq!(
        committed(&view, cx),
        vec![SplitChange {
            size: ROOM,
            collapsed: false,
            committed: true
        }],
        "the saved size is what fits, not where the pointer went"
    );
}

#[gpui::test]
fn dragging_a_restored_oversized_pane_starts_from_what_is_drawn(cx: &mut TestAppContext) {
    let restored = SplitModel::restore(LIMITS, Some(600), false);
    let (view, cx) = open_narrow(cx, restored);
    let x = handle_x(cx);
    drag(cx, x - 50.0);
    assert_eq!(model(&view, cx), (ROOM - 50, false, ROOM - 50));
    assert_eq!(committed(&view, cx).len(), 1);
}

#[gpui::test]
fn keys_clamp_to_what_fits(cx: &mut TestAppContext) {
    let restored = SplitModel::restore(LIMITS, Some(600), false);
    let (view, cx) = open_narrow(cx, restored);
    focus_handle(&view, cx);
    keys(cx, "end");
    assert_eq!(model(&view, cx), (ROOM, false, ROOM));
    keys(cx, "right");
    assert_eq!(model(&view, cx).0, ROOM, "max holds at the room");
    keys(cx, "left");
    assert_eq!(model(&view, cx).0, ROOM - 16);
    let sizes: Vec<u32> = committed(&view, cx).iter().map(|c| c.size).collect();
    assert_eq!(
        sizes,
        vec![ROOM, ROOM - 16],
        "Right at the edge changed nothing"
    );
}

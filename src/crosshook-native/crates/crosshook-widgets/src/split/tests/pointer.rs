//! Mouse and touch: live resizing, exactly one committed change per drag, the collapse threshold,
//! double-click reset, and restoring a saved size.

use gpui::{
    point, px, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, Point, TestAppContext,
    TouchEvent, TouchId, TouchPhase, VisualTestContext,
};

use super::{model, open, open_default, rect, Harness, LIMITS};
use crate::split::{Axis, SizedPane, SplitChange, SplitModel};

const Y: f32 = 300.0;

fn at(x: f32) -> Point<Pixels> {
    point(px(x), px(Y))
}

/// The handle's centre along x.
fn handle_x(cx: &mut VisualTestContext) -> f32 {
    let [x, _, w, _] = rect(cx, "split-handle:demo").expect("handle drawn");
    x + w / 2.0
}

fn press(cx: &mut VisualTestContext, x: f32) {
    cx.simulate_mouse_move(at(x), None, Modifiers::none());
    cx.simulate_mouse_down(at(x), MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
}

fn drag(cx: &mut VisualTestContext, x: f32) {
    cx.simulate_mouse_move(at(x), MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
}

fn release(cx: &mut VisualTestContext, x: f32) {
    cx.simulate_mouse_up(at(x), MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
}

fn sink(view: &gpui::Entity<Harness>, cx: &mut VisualTestContext) -> (usize, Vec<SplitChange>) {
    view.read_with(cx, |h, _| (h.live(), h.committed()))
}

#[gpui::test]
fn a_mouse_drag_resizes_live_and_commits_once_on_release(cx: &mut TestAppContext) {
    let (view, cx) = open_default(cx);
    assert_eq!(rect(cx, "split-first:demo").map(|r| r[2]), Some(320.0));
    let x = handle_x(cx);
    press(cx, x);
    drag(cx, x + 60.0);
    assert_eq!(model(&view, cx), (380, false, 380));
    assert_eq!(
        rect(cx, "split-first:demo").map(|r| r[2]),
        Some(380.0),
        "the pane follows the pointer"
    );
    drag(cx, x + 76.0);
    let (live, committed) = sink(&view, cx);
    assert_eq!(live, 2, "one live change per move");
    assert!(committed.is_empty(), "nothing persists mid-drag");

    release(cx, x + 76.0);
    let (live, committed) = sink(&view, cx);
    assert_eq!(live, 2);
    assert_eq!(
        committed,
        vec![SplitChange {
            size: 396,
            collapsed: false,
            committed: true
        }],
        "exactly one persistence write, at the end of the drag"
    );
    // Moves after the release do nothing.
    drag(cx, x + 200.0);
    assert_eq!(model(&view, cx).0, 396);
    assert_eq!(sink(&view, cx).0, 2);
}

#[gpui::test]
fn the_drag_follows_the_pointer_outside_the_split_and_respects_max(cx: &mut TestAppContext) {
    let (view, cx) = open_default(cx);
    let x = handle_x(cx);
    press(cx, x);
    // Far past the window's right edge and below it.
    cx.simulate_mouse_move(
        point(px(5_000.0), px(2_000.0)),
        MouseButton::Left,
        Modifiers::none(),
    );
    cx.run_until_parked();
    assert_eq!(model(&view, cx).0, 600);
    // The button came up outside the window: the next move without it ends the drag.
    cx.simulate_mouse_move(at(10.0), None, Modifiers::none());
    cx.run_until_parked();
    let (_, committed) = sink(&view, cx);
    assert_eq!(committed.len(), 1);
    assert_eq!(committed[0].size, 600);
    assert!(!view.read_with(cx, |h, cx| h.split.read(cx).dragging()));
}

#[gpui::test]
fn a_drag_that_ends_where_it_started_commits_nothing(cx: &mut TestAppContext) {
    let (view, cx) = open_default(cx);
    let x = handle_x(cx);
    press(cx, x);
    drag(cx, x + 40.0);
    drag(cx, x);
    release(cx, x);
    let (live, committed) = sink(&view, cx);
    assert_eq!(live, 2);
    assert!(committed.is_empty());
}

#[gpui::test]
fn dragging_past_the_threshold_collapses_and_keeps_the_size(cx: &mut TestAppContext) {
    let (view, cx) = open_default(cx);
    let x = handle_x(cx);
    press(cx, x);
    drag(cx, x - 100.0);
    assert_eq!(model(&view, cx), (220, false, 220));
    drag(cx, x - 201.0);
    assert_eq!(model(&view, cx), (220, true, 0));
    assert_eq!(
        rect(cx, "split-first:demo"),
        None,
        "a collapsed pane is not drawn"
    );
    assert!(rect(cx, "split-handle:demo").is_some_and(|r| r[0] == 0.0));
    release(cx, x - 201.0);
    let (_, committed) = sink(&view, cx);
    assert_eq!(
        committed,
        vec![SplitChange {
            size: 220,
            collapsed: true,
            committed: true
        }]
    );

    // Dragging the collapsed pane back out starts from 0 and expands past the threshold.
    let x = handle_x(cx);
    press(cx, x);
    drag(cx, x + 60.0);
    assert_eq!(
        model(&view, cx),
        (220, true, 0),
        "still below the threshold"
    );
    drag(cx, x + 250.0);
    assert_eq!(model(&view, cx), (250, false, 250));
    release(cx, x + 250.0);
    assert_eq!(sink(&view, cx).1.len(), 2);
}

#[gpui::test]
fn the_second_pane_grows_toward_the_start(cx: &mut TestAppContext) {
    let (view, cx) = open(
        cx,
        Axis::Horizontal,
        SizedPane::Second,
        SplitModel::new(LIMITS),
    );
    assert_eq!(rect(cx, "split-second:demo").map(|r| r[2]), Some(320.0));
    let x = handle_x(cx);
    press(cx, x);
    drag(cx, x - 50.0);
    release(cx, x - 50.0);
    assert_eq!(model(&view, cx).0, 370);
}

#[gpui::test]
fn a_vertical_split_drags_along_y(cx: &mut TestAppContext) {
    let (view, cx) = open(
        cx,
        Axis::Vertical,
        SizedPane::First,
        SplitModel::new(LIMITS),
    );
    let [_, y, _, h] = rect(cx, "split-handle:demo").expect("handle drawn");
    let y = y + h / 2.0;
    let x = 500.0;
    cx.simulate_mouse_move(point(px(x), px(y)), None, Modifiers::none());
    cx.simulate_mouse_down(point(px(x), px(y)), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(
        point(px(x), px(y + 30.0)),
        MouseButton::Left,
        Modifiers::none(),
    );
    cx.simulate_mouse_up(
        point(px(x), px(y + 30.0)),
        MouseButton::Left,
        Modifiers::none(),
    );
    cx.run_until_parked();
    assert_eq!(model(&view, cx).0, 350);
    assert_eq!(rect(cx, "split-first:demo").map(|r| r[3]), Some(350.0));
}

#[gpui::test]
fn a_double_click_resets_to_the_default(cx: &mut TestAppContext) {
    let model_at = SplitModel::restore(LIMITS, Some(500), false);
    let (view, cx) = open(cx, Axis::Horizontal, SizedPane::First, model_at);
    let x = handle_x(cx);
    for click_count in [1, 2] {
        cx.simulate_event(MouseDownEvent {
            button: MouseButton::Left,
            position: at(x),
            modifiers: Modifiers::none(),
            click_count,
            first_mouse: false,
        });
        cx.simulate_event(MouseUpEvent {
            button: MouseButton::Left,
            position: at(x),
            modifiers: Modifiers::none(),
            click_count,
        });
    }
    cx.run_until_parked();
    assert_eq!(model(&view, cx), (320, false, 320));
    let (live, committed) = sink(&view, cx);
    assert_eq!(live, 0);
    assert_eq!(
        committed,
        vec![SplitChange {
            size: 320,
            collapsed: false,
            committed: true
        }]
    );
}

#[gpui::test]
fn a_restored_size_is_drawn(cx: &mut TestAppContext) {
    let restored = SplitModel::restore(LIMITS, Some(450), false);
    let (_, cx) = open(cx, Axis::Horizontal, SizedPane::First, restored);
    assert_eq!(rect(cx, "split-first:demo").map(|r| r[2]), Some(450.0));
}

#[gpui::test]
fn a_restored_collapsed_pane_is_not_drawn(cx: &mut TestAppContext) {
    let collapsed = SplitModel::restore(LIMITS, Some(450), true);
    let (view, cx) = open(cx, Axis::Horizontal, SizedPane::First, collapsed);
    assert_eq!(rect(cx, "split-first:demo"), None);
    assert_eq!(model(&view, cx), (450, true, 0));
}

fn touch(cx: &mut VisualTestContext, phase: TouchPhase, x: f32) {
    cx.simulate_event(TouchEvent {
        id: TouchId(1),
        phase,
        position: at(x),
        predicted_position: None,
        force: None,
    });
}

#[gpui::test]
fn a_touch_drag_on_the_handle_resizes_and_commits_once(cx: &mut TestAppContext) {
    let (view, cx) = open_default(cx);
    let x = handle_x(cx);
    touch(cx, TouchPhase::Started, x);
    assert!(view.read_with(cx, |h, cx| h.split.read(cx).dragging()));
    touch(cx, TouchPhase::Moved, x + 40.0);
    touch(cx, TouchPhase::Moved, x + 80.0);
    assert_eq!(model(&view, cx).0, 400);
    assert!(sink(&view, cx).1.is_empty());
    touch(cx, TouchPhase::Ended, x + 80.0);
    let (live, committed) = sink(&view, cx);
    assert_eq!(live, 2);
    assert_eq!(committed.len(), 1);
    assert_eq!(committed[0].size, 400);
}

#[gpui::test]
fn a_cancelled_touch_drag_restores_and_commits_nothing(cx: &mut TestAppContext) {
    let (view, cx) = open_default(cx);
    let x = handle_x(cx);
    touch(cx, TouchPhase::Started, x);
    touch(cx, TouchPhase::Moved, x + 40.0);
    touch(cx, TouchPhase::Cancelled, x + 40.0);
    assert_eq!(model(&view, cx), (320, false, 320));
    let (_, committed) = sink(&view, cx);
    assert!(committed.is_empty());
    assert_eq!(
        view.read_with(cx, |h, _| h.sink.borrow().last().copied()),
        Some(SplitChange {
            size: 320,
            collapsed: false,
            committed: false
        }),
        "the host's live view is told to go back"
    );
}

#[gpui::test]
fn a_touch_that_starts_off_the_handle_is_not_claimed(cx: &mut TestAppContext) {
    let (view, cx) = open_default(cx);
    touch(cx, TouchPhase::Started, 700.0);
    touch(cx, TouchPhase::Moved, 760.0);
    touch(cx, TouchPhase::Ended, 760.0);
    assert!(!view.read_with(cx, |h, cx| h.split.read(cx).dragging()));
    assert_eq!(model(&view, cx).0, 320);
    assert!(view.read_with(cx, |h, _| h.sink.borrow().is_empty()));
}

#[gpui::test]
fn a_touch_on_an_overlay_covering_the_handle_is_not_claimed(cx: &mut TestAppContext) {
    let (view, cx) = open_default(cx);
    let x = handle_x(cx);
    // A popover over the handle's middle, wide enough to still cover it once it has moved 40 px
    // right; the handle stays exposed below it.
    view.update(cx, |h, cx| {
        h.overlay = Some([x - 30.0, Y - 100.0, 120.0, 200.0]);
        cx.notify();
    });
    cx.run_until_parked();

    // The exposed part of the handle still takes a touch drag.
    let below = |x: f32| point(px(x), px(Y + 200.0));
    for (phase, at_x) in [
        (TouchPhase::Started, x),
        (TouchPhase::Moved, x + 40.0),
        (TouchPhase::Ended, x + 40.0),
    ] {
        cx.simulate_event(TouchEvent {
            id: TouchId(2),
            phase,
            position: below(at_x),
            predicted_position: None,
            force: None,
        });
    }
    assert_eq!(model(&view, cx).0, 360);
    let before = view.read_with(cx, |h, _| h.sink.borrow().len());

    // On the overlay, the same touch is the overlay's.
    let x = handle_x(cx);
    touch(cx, TouchPhase::Started, x);
    assert!(!view.read_with(cx, |h, cx| h.split.read(cx).dragging()));
    touch(cx, TouchPhase::Moved, x + 60.0);
    touch(cx, TouchPhase::Ended, x + 60.0);
    assert_eq!(model(&view, cx).0, 360, "the overlay's touch never resized");
    assert_eq!(view.read_with(cx, |h, _| h.sink.borrow().len()), before);
}

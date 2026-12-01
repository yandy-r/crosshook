//! The keyboard through the real keymap: Tab reaches and leaves the handle, the arrows along the
//! axis resize while the arrows across it move focus, Home/End/Enter, and Space does nothing.

use gpui::TestAppContext;

use super::{focus_handle, focused, keys, model, open, open_default, HANDLE_ID, LIMITS};
use crate::split::{Axis, SizedPane, SplitChange, SplitModel};

#[gpui::test]
fn tab_reaches_the_handle_and_tab_leaves_it(cx: &mut TestAppContext) {
    let (view, cx) = open_default(cx);
    focus_handle(&view, cx);
    keys(cx, "tab");
    assert_eq!(focused(&view, cx).as_deref(), Some("second.button"));
    keys(cx, "shift-tab");
    assert_eq!(focused(&view, cx).as_deref(), Some(HANDLE_ID));
    keys(cx, "shift-tab");
    assert_eq!(focused(&view, cx).as_deref(), Some("first.button"));
}

#[gpui::test]
fn arrows_along_the_axis_resize_and_each_press_commits(cx: &mut TestAppContext) {
    let (view, cx) = open_default(cx);
    focus_handle(&view, cx);
    keys(cx, "right right");
    assert_eq!(model(&view, cx), (352, false, 352));
    keys(cx, "left");
    assert_eq!(model(&view, cx).0, 336);
    assert_eq!(
        focused(&view, cx).as_deref(),
        Some(HANDLE_ID),
        "focus stays"
    );
    let committed = view.read_with(cx, |h, _| h.committed());
    assert_eq!(
        committed.iter().map(|c| c.size).collect::<Vec<_>>(),
        vec![336, 352, 336]
    );
    assert!(committed.iter().all(|c| c.committed));
    assert_eq!(view.read_with(cx, |h, _| h.live()), 0);
}

#[gpui::test]
fn arrows_across_the_axis_still_move_focus(cx: &mut TestAppContext) {
    let (view, cx) = open_default(cx);
    focus_handle(&view, cx);
    keys(cx, "up");
    assert_eq!(focused(&view, cx).as_deref(), Some("top"));
    assert_eq!(model(&view, cx).0, 320);
    assert!(view.read_with(cx, |h, _| h.sink.borrow().is_empty()));
}

#[gpui::test]
fn home_end_and_enter(cx: &mut TestAppContext) {
    let (view, cx) = open_default(cx);
    focus_handle(&view, cx);
    keys(cx, "home");
    assert_eq!(model(&view, cx), (200, false, 200));
    keys(cx, "end");
    assert_eq!(model(&view, cx), (600, false, 600));
    keys(cx, "enter");
    assert_eq!(model(&view, cx), (600, true, 0));
    assert_eq!(focused(&view, cx).as_deref(), Some(HANDLE_ID));
    keys(cx, "enter");
    assert_eq!(model(&view, cx), (600, false, 600));
    // At max already: End changes nothing and reports nothing.
    keys(cx, "end");
    let committed = view.read_with(cx, |h, _| h.committed());
    assert_eq!(
        committed,
        vec![
            SplitChange {
                size: 200,
                collapsed: false,
                committed: true
            },
            SplitChange {
                size: 600,
                collapsed: false,
                committed: true
            },
            SplitChange {
                size: 600,
                collapsed: true,
                committed: true
            },
            SplitChange {
                size: 600,
                collapsed: false,
                committed: true
            },
        ]
    );
}

#[gpui::test]
fn growing_a_collapsed_pane_expands_it_and_space_does_nothing(cx: &mut TestAppContext) {
    let collapsed = SplitModel::restore(LIMITS, Some(400), true);
    let (view, cx) = open(cx, Axis::Horizontal, SizedPane::First, collapsed);
    focus_handle(&view, cx);
    keys(cx, "space");
    assert_eq!(model(&view, cx), (400, true, 0));
    keys(cx, "left");
    assert_eq!(
        model(&view, cx),
        (400, true, 0),
        "shrinking stays collapsed"
    );
    keys(cx, "right");
    assert_eq!(model(&view, cx), (400, false, 400));
}

#[gpui::test]
fn the_arrows_move_the_handle_physically_for_a_second_sized_pane(cx: &mut TestAppContext) {
    let (view, cx) = open(
        cx,
        Axis::Horizontal,
        SizedPane::Second,
        SplitModel::new(LIMITS),
    );
    focus_handle(&view, cx);
    keys(cx, "left");
    assert_eq!(
        model(&view, cx).0,
        336,
        "the handle moves left: the right pane grows"
    );
    keys(cx, "right right");
    assert_eq!(model(&view, cx).0, 304);
}

#[gpui::test]
fn a_vertical_split_resizes_with_up_and_down_only(cx: &mut TestAppContext) {
    let (view, cx) = open(
        cx,
        Axis::Vertical,
        SizedPane::First,
        SplitModel::new(LIMITS),
    );
    focus_handle(&view, cx);
    keys(cx, "down");
    assert_eq!(model(&view, cx).0, 336);
    keys(cx, "up up");
    assert_eq!(model(&view, cx).0, 304);
    let reported = view.read_with(cx, |h, _| h.sink.borrow().len());
    // Left and Right are focus moves here, never resizes.
    keys(cx, "left right");
    assert_eq!(model(&view, cx).0, 304);
    assert_eq!(view.read_with(cx, |h, _| h.sink.borrow().len()), reported);
}

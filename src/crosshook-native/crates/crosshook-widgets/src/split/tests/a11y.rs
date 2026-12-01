//! The handle's accessibility node as a screen reader reads it (`accesskit_consumer`).

use accesskit_consumer::{common_filter, Tree};
use gpui::{accesskit, TestAppContext, VisualTestContext};

use super::{focus_handle, keys, model, open, open_default, open_in, HANDLE_ID, LIMITS};
use crate::a11y::snapshot::{self, Recorder};
use crate::split::{Axis, SizedPane, SplitLimits, SplitModel};

/// What a screen reader learns about the handle.
#[derive(Debug, PartialEq)]
struct Seen {
    role: accesskit::Role,
    name: Option<String>,
    value: Option<f64>,
    min: Option<f64>,
    max: Option<f64>,
    step: Option<f64>,
    orientation: Option<accesskit::Orientation>,
    expanded: Option<bool>,
    /// Whether the screen reader's increment and decrement reach the handle.
    steps: bool,
    /// Whether the screen reader's expand and collapse reach the handle.
    folds: bool,
}

fn handle_node(cx: &mut VisualTestContext) -> Seen {
    let (update, keys) = cx.update(|_, cx| snapshot::tree(cx));
    let tree = Tree::new(update, true);
    let state = tree.state();
    let index = keys
        .iter()
        .position(|(key, _)| key == HANDLE_ID)
        .expect("the handle was recorded");
    let node = state.root().children().nth(index).expect("handle node");
    Seen {
        role: node.role(),
        name: node.label(),
        value: node.numeric_value(),
        min: node.min_numeric_value(),
        max: node.max_numeric_value(),
        step: node.numeric_value_step(),
        orientation: node.orientation(),
        expanded: node.data().is_expanded(),
        steps: node.supports_action(accesskit::Action::Increment, &common_filter)
            && node.supports_action(accesskit::Action::Decrement, &common_filter),
        folds: node.supports_action(accesskit::Action::Expand, &common_filter)
            && node.supports_action(accesskit::Action::Collapse, &common_filter),
    }
}

#[gpui::test]
fn the_handle_is_a_named_splitter_with_its_size_as_value(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(Recorder::default()));
    let (view, cx) = open_default(cx);
    assert_eq!(
        handle_node(cx),
        Seen {
            role: accesskit::Role::Splitter,
            name: Some("Demo width".into()),
            value: Some(320.0),
            min: Some(0.0),
            max: Some(600.0),
            step: Some(16.0),
            orientation: Some(accesskit::Orientation::Vertical),
            expanded: Some(true),
            steps: true,
            folds: true,
        }
    );

    focus_handle(&view, cx);
    keys(cx, "enter");
    assert_eq!(model(&view, cx).2, 0);
    let collapsed = handle_node(cx);
    assert_eq!(collapsed.value, Some(0.0));
    assert_eq!(collapsed.expanded, Some(false));
}

#[gpui::test]
fn a_fixed_pane_offers_no_expand_or_collapse(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(Recorder::default()));
    let fixed = SplitLimits {
        collapse_threshold: 0,
        ..LIMITS
    };
    let (_, cx) = open(
        cx,
        Axis::Horizontal,
        SizedPane::First,
        SplitModel::new(fixed),
    );
    let seen = handle_node(cx);
    assert_eq!(
        (seen.min, seen.expanded, seen.folds),
        (Some(200.0), None, false)
    );
}

#[gpui::test]
fn the_range_max_is_what_fits_in_the_container(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(Recorder::default()));
    let restored = SplitModel::restore(LIMITS, Some(600), false);
    let (_, cx) = open_in(
        cx,
        (400.0, 500.0),
        Axis::Horizontal,
        SizedPane::First,
        restored,
    );
    let seen = handle_node(cx);
    assert_eq!((seen.value, seen.max), (Some(392.0), Some(392.0)));
}

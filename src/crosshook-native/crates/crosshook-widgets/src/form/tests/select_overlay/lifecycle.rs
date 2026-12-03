//! The overlay list against changes while it is open, and the inline fallback.

use gpui::TestAppContext;

use super::{changes, depth, focused_option, is_open, keys, open_view, protons, redraw_view};
use crate::form::SelectOption;

#[gpui::test]
fn a_value_changed_elsewhere_closes_the_open_list(cx: &mut TestAppContext) {
    let (view, cx) = open_view(cx, Some("p9"));
    keys(cx, "tab enter");
    assert_eq!(focused_option(&view, cx), 0);
    view.update(cx, |v, _| *v.value.borrow_mut() = Some("ge"));
    redraw_view(&view, cx);
    assert_eq!(depth(&view, cx), 0, "the list would show the old selection");
    assert!(!is_open(&view, cx));
    assert!(changes(&view, cx).is_empty());
    assert_eq!(
        super::focused(&view, cx, super::layer).as_deref(),
        Some("runner"),
        "focus returns to the trigger"
    );

    keys(cx, "enter");
    assert_eq!(focused_option(&view, cx), 2, "reopens on the new value");
}

#[gpui::test]
fn changed_options_close_the_open_list(cx: &mut TestAppContext) {
    let (view, cx) = open_view(cx, None);
    keys(cx, "tab enter");
    assert_eq!(depth(&view, cx), 1);
    view.update(cx, |v, _| {
        v.options
            .borrow_mut()
            .insert(0, SelectOption::new("p10", "Proton 10"));
    });
    redraw_view(&view, cx);
    assert_eq!(depth(&view, cx), 0, "a pick would name the wrong option");
    assert!(!is_open(&view, cx));
    assert_eq!(
        super::focused(&view, cx, super::layer).as_deref(),
        Some("runner")
    );
    assert!(changes(&view, cx).is_empty());
}

#[gpui::test]
fn a_list_the_overlays_refuse_opens_inline(cx: &mut TestAppContext) {
    let (view, cx) = open_view(cx, None);
    view.update(cx, |v, _| {
        *v.options.borrow_mut() = protons().into_iter().map(|o| o.disabled(true)).collect();
    });
    redraw_view(&view, cx);
    keys(cx, "tab enter");
    assert_eq!(depth(&view, cx), 0, "nothing enabled: no overlay");
    assert!(is_open(&view, cx));
    assert!(
        super::super::drawn(cx, "select-list:runner"),
        "the inline list"
    );
    keys(cx, "escape");
    assert!(!is_open(&view, cx));
}

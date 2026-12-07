//! The overlay list against changes while it is open, and the inline fallback.

use gpui::{AppContext as _, IntoElement as _, TestAppContext};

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

/// A pick whose list closes and draws a frame before the overlay host runs the deferred pick
/// still reports (the crosshook-ui onboarding modal draws in between).
#[gpui::test]
fn a_pick_reports_when_a_frame_draws_before_the_deferred_pick(cx: &mut TestAppContext) {
    let (view, cx) = open_view(cx, None);
    keys(cx, "tab enter down");
    assert_eq!(focused_option(&view, cx), 2);
    cx.update(|window, cx| {
        let enter = gpui::Keystroke::parse("enter").expect("a keystroke");
        window.dispatch_keystroke(enter, cx);
        window.draw(cx).clear(cx);
    });
    cx.run_until_parked();
    assert_eq!(changes(&view, cx), ["ge"]);
    assert_eq!(depth(&view, cx), 0);
}

/// Asserts focus is not in a closed list: on the root (`None`) or one of `drawn`, the controls
/// the frame still draws.
fn assert_focus_reachable(
    view: &gpui::Entity<super::View>,
    cx: &mut gpui::VisualTestContext,
    drawn: &[&str],
) {
    let focused = super::focused(view, cx, super::layer);
    assert!(
        focused.as_deref().is_none_or(|id| drawn.contains(&id)),
        "focus landed on {focused:?}, which is not drawn"
    );
}

/// YAN-3027: a select that stops being drawn (a route change, a collapsed section) closes its
/// open list right after that frame, leaving no overlay entry and no focus in the gone list.
#[gpui::test]
fn a_select_that_stops_being_drawn_closes_its_list(cx: &mut TestAppContext) {
    let (view, cx) = open_view(cx, None);
    keys(cx, "tab enter");
    assert_eq!(depth(&view, cx), 1);
    view.update(cx, |v, _| v.hidden.set(true));
    redraw_view(&view, cx);
    assert_eq!(depth(&view, cx), 0, "the list outlived its select");
    assert_focus_reachable(&view, cx, &["next"]);
    keys(cx, "enter");
    assert!(changes(&view, cx).is_empty(), "no stale pick");

    view.update(cx, |v, _| v.hidden.set(false));
    redraw_view(&view, cx);
    assert!(!is_open(&view, cx), "the select forgot the closed list");
    keys(cx, "tab enter");
    assert_eq!(depth(&view, cx), 1, "the select opens again");
}

/// A select drawn with a new state entity (the old one dropped) closes the old state's list.
#[gpui::test]
fn a_dropped_select_state_closes_its_list(cx: &mut TestAppContext) {
    let (view, cx) = open_view(cx, None);
    keys(cx, "tab enter");
    assert_eq!(depth(&view, cx), 1);
    view.update(cx, |v, cx| {
        v.state = cx.new(|_| crate::form::SelectState::new());
    });
    redraw_view(&view, cx);
    assert_eq!(depth(&view, cx), 0, "the dropped state's list stayed open");
    assert_focus_reachable(&view, cx, &["runner", "next"]);
}

/// A drawn select keeps its list open across frames.
#[gpui::test]
fn a_drawn_select_keeps_its_list_open(cx: &mut TestAppContext) {
    let (view, cx) = open_view(cx, None);
    keys(cx, "tab enter");
    for _ in 0..3 {
        redraw_view(&view, cx);
    }
    assert_eq!(depth(&view, cx), 1);
    assert!(is_open(&view, cx));
}

/// A dialog opened above an orphaned list stays open; the list closes once the dialog does.
#[gpui::test]
fn an_orphaned_list_under_a_dialog_waits_for_the_dialog(cx: &mut TestAppContext) {
    let (view, cx) = open_view(cx, None);
    keys(cx, "tab enter");
    assert_eq!(depth(&view, cx), 1);
    let modal = view.update(cx, |v, cx| {
        v.overlays
            .open_modal(
                crate::overlay::ModalSpec::new("Profile changed"),
                |_, _, _, _| gpui::Empty.into_any_element(),
                cx,
            )
            .expect("a modal")
    });
    cx.run_until_parked();
    view.update(cx, |v, _| v.hidden.set(true));
    redraw_view(&view, cx);
    assert_eq!(depth(&view, cx), 2, "the dialog above the list stays open");
    view.update(cx, |v, cx| v.overlays.close(modal, cx));
    redraw_view(&view, cx);
    assert_eq!(depth(&view, cx), 0, "the list closes once on top");
    assert_focus_reachable(&view, cx, &["next"]);
}

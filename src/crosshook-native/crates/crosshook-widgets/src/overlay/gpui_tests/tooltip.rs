//! Tooltip suite: hover and keyboard delays, dismissal and suppression.

use std::time::Duration;

use gpui::{point, px, Modifiers, TestAppContext, VisualTestContext, WindowHandle};

use super::harness::{self, advance, focused, keys, rect_of, update, visual, HarnessOpts, Shell};
use crate::overlay::{AnchorTarget, MenuItem};
use crate::theme::ThemeOptions;

const MS: fn(u64) -> Duration = Duration::from_millis;

/// A spot of the window that holds no control.
fn empty_spot() -> gpui::Point<gpui::Pixels> {
    point(px(900.), px(600.))
}

/// The target whose tooltip shows, by the host's own record.
fn shown(window: WindowHandle<Shell>, cx: &mut TestAppContext) -> Option<String> {
    window
        .update(cx, |shell, _, cx| {
            shell
                .overlays
                .tooltip_shown(cx)
                .map(|key| key.as_str().to_owned())
        })
        .unwrap()
}

/// The middle of the control `id`, in window coordinates.
fn centre_of(
    view: &gpui::Entity<Shell>,
    cx: &mut TestAppContext,
    id: &'static str,
) -> gpui::Point<gpui::Pixels> {
    let rect = rect_of(view, cx, id).unwrap_or_else(|| panic!("{id} registered a rect"));
    point(
        px(rect.x + rect.width / 2.0),
        px(rect.y + rect.height / 2.0),
    )
}

fn hover(visual: &mut VisualTestContext, cx: &mut TestAppContext, at: gpui::Point<gpui::Pixels>) {
    visual.simulate_mouse_move(at, None, Modifiers::none());
    cx.run_until_parked();
}

fn controller_mode() -> HarnessOpts {
    HarnessOpts {
        theme: ThemeOptions {
            controller_mode: true,
            ..ThemeOptions::default()
        },
        ..HarnessOpts::default()
    }
}

#[gpui::test]
fn a_hover_shows_the_tooltip_after_exactly_500ms(cx: &mut TestAppContext) {
    let (window, view) = harness::open(cx, HarnessOpts::default());
    let mut visual = visual(window, cx);
    let at = centre_of(&view, cx, "base.tip");

    hover(&mut visual, cx, at);
    assert_eq!(shown(window, cx), None, "nothing shows at once");
    advance(cx, MS(499));
    assert_eq!(shown(window, cx), None, "499 ms is one short of the delay");
    advance(cx, MS(2));
    assert_eq!(shown(window, cx).as_deref(), Some("base.tip"));
}

#[gpui::test]
fn the_pointer_leaving_hides_the_tooltip_and_cancels_a_pending_one(cx: &mut TestAppContext) {
    let (window, view) = harness::open(cx, HarnessOpts::default());
    let mut visual = visual(window, cx);
    let at = centre_of(&view, cx, "base.tip");

    hover(&mut visual, cx, at);
    advance(cx, MS(501));
    assert_eq!(shown(window, cx).as_deref(), Some("base.tip"));
    hover(&mut visual, cx, empty_spot());
    assert_eq!(shown(window, cx), None, "leaving hides a shown tooltip");

    hover(&mut visual, cx, at);
    advance(cx, MS(300));
    hover(&mut visual, cx, empty_spot());
    advance(cx, Duration::from_secs(5));
    assert_eq!(shown(window, cx), None, "leaving cancels a pending one");
}

#[gpui::test]
fn keyboard_focus_shows_the_tooltip_after_exactly_300ms(cx: &mut TestAppContext) {
    let (window, view) = harness::open(cx, HarnessOpts::default());

    keys(window, cx, "tab tab tab tab");
    assert_eq!(focused(&view, cx).as_deref(), Some("base.tip"));
    assert_eq!(shown(window, cx), None, "nothing shows at once");
    advance(cx, MS(299));
    assert_eq!(shown(window, cx), None);
    advance(cx, MS(2));
    assert_eq!(shown(window, cx).as_deref(), Some("base.tip"));
}

#[gpui::test]
fn moving_focus_away_hides_the_keyboard_tooltip(cx: &mut TestAppContext) {
    let (window, view) = harness::open(cx, HarnessOpts::default());

    keys(window, cx, "tab tab tab tab");
    advance(cx, MS(301));
    assert_eq!(shown(window, cx).as_deref(), Some("base.tip"));
    keys(window, cx, "shift-tab");
    assert_eq!(focused(&view, cx).as_deref(), Some("base.card"));
    assert_eq!(shown(window, cx), None);
}

#[gpui::test]
fn a_mouse_focus_requests_no_keyboard_tooltip(cx: &mut TestAppContext) {
    let (window, view) = harness::open(cx, HarnessOpts::default());
    let mut visual = visual(window, cx);
    let at = centre_of(&view, cx, "base.tip");

    // A click with no earlier pointer move: the focus comes from the mouse, not the keyboard.
    visual.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(focused(&view, cx).as_deref(), Some("base.tip"));
    advance(cx, MS(301));
    assert_eq!(
        shown(window, cx),
        None,
        "a mouse focus owes no 300 ms tooltip"
    );
    // Observed behaviour: the click leaves the pointer resting on the target, so the pointer
    // trigger fires at its own 500 ms, not at the keyboard's 300 ms.
    advance(cx, MS(198));
    assert_eq!(shown(window, cx), None, "499 ms after the click");
    advance(cx, MS(2));
    assert_eq!(shown(window, cx).as_deref(), Some("base.tip"));
}

#[gpui::test]
fn a_hover_after_a_mouse_focus_still_shows_the_pointer_tooltip(cx: &mut TestAppContext) {
    let (window, view) = harness::open(cx, HarnessOpts::default());
    let mut visual = visual(window, cx);
    let at = centre_of(&view, cx, "base.tip");

    visual.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(focused(&view, cx).as_deref(), Some("base.tip"));
    hover(&mut visual, cx, empty_spot());
    hover(&mut visual, cx, at);
    advance(cx, MS(301));
    assert_eq!(shown(window, cx), None, "the keyboard delay does not apply");
    advance(cx, MS(200));
    assert_eq!(
        shown(window, cx).as_deref(),
        Some("base.tip"),
        "the pointer delay of 500 ms does"
    );
}

#[gpui::test]
fn a_click_hides_a_shown_tooltip(cx: &mut TestAppContext) {
    let (window, view) = harness::open(cx, HarnessOpts::default());
    let mut visual = visual(window, cx);
    let at = centre_of(&view, cx, "base.tip");

    hover(&mut visual, cx, at);
    advance(cx, MS(501));
    assert_eq!(shown(window, cx).as_deref(), Some("base.tip"));
    visual.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(shown(window, cx), None);
}

#[gpui::test]
fn a_key_press_hides_the_shown_tooltip(cx: &mut TestAppContext) {
    let (window, view) = harness::open(cx, HarnessOpts::default());

    keys(window, cx, "tab tab tab tab");
    advance(cx, MS(301));
    assert_eq!(shown(window, cx).as_deref(), Some("base.tip"));
    keys(window, cx, "shift");
    assert_eq!(
        focused(&view, cx).as_deref(),
        Some("base.tip"),
        "a lone modifier moves no focus"
    );
    assert_eq!(shown(window, cx), None, "a key press hides it");
    advance(cx, Duration::from_secs(5));
    assert_eq!(
        shown(window, cx),
        None,
        "and it stays hidden while focus stays"
    );
}

#[gpui::test]
fn a_key_with_no_action_hides_the_shown_tooltip(cx: &mut TestAppContext) {
    let (window, view) = harness::open(cx, HarnessOpts::default());

    keys(window, cx, "tab tab tab tab");
    advance(cx, MS(301));
    assert_eq!(shown(window, cx).as_deref(), Some("base.tip"));
    keys(window, cx, "q");
    assert_eq!(focused(&view, cx).as_deref(), Some("base.tip"));
    assert_eq!(shown(window, cx), None);
}

#[gpui::test]
fn escape_hides_the_shown_tooltip_and_propagates(cx: &mut TestAppContext) {
    let (window, view) = harness::open(cx, HarnessOpts::default());

    keys(window, cx, "tab tab tab tab");
    advance(cx, MS(301));
    assert_eq!(shown(window, cx).as_deref(), Some("base.tip"));
    keys(window, cx, "escape");
    assert_eq!(shown(window, cx), None);
    assert_eq!(
        view.read_with(cx, |shell, _| shell.escaped.get()),
        1,
        "with no overlay open Escape still propagates"
    );
}

#[gpui::test]
fn controller_mode_shows_no_tooltip_for_hover_or_focus(cx: &mut TestAppContext) {
    let (window, view) = harness::open(cx, controller_mode());
    let mut visual = visual(window, cx);
    let at = centre_of(&view, cx, "base.tip");

    hover(&mut visual, cx, at);
    advance(cx, Duration::from_secs(5));
    assert_eq!(shown(window, cx), None, "hover");

    hover(&mut visual, cx, empty_spot());
    keys(window, cx, "tab tab tab tab");
    assert_eq!(focused(&view, cx).as_deref(), Some("base.tip"));
    advance(cx, Duration::from_secs(5));
    assert_eq!(shown(window, cx), None, "keyboard focus");
}

#[gpui::test]
fn a_menu_suppresses_the_tooltip_of_a_hover(cx: &mut TestAppContext) {
    let (window, view) = harness::open(cx, HarnessOpts::default());
    let mut visual = visual(window, cx);
    let at = centre_of(&view, cx, "base.tip");

    keys(window, cx, "tab tab tab");
    assert_eq!(focused(&view, cx).as_deref(), Some("base.card"));
    keys(window, cx, "shift-f10");
    assert!(
        window
            .update(cx, |shell, _, cx| shell.overlays.depth(cx))
            .unwrap()
            > 0,
        "the card's menu is open"
    );

    hover(&mut visual, cx, at);
    advance(cx, Duration::from_secs(5));
    assert_eq!(shown(window, cx), None);
}

#[gpui::test]
fn opening_a_menu_hides_a_shown_tooltip(cx: &mut TestAppContext) {
    let (window, view) = harness::open(cx, HarnessOpts::default());
    let mut visual = visual(window, cx);
    let at = centre_of(&view, cx, "base.tip");

    hover(&mut visual, cx, at);
    advance(cx, MS(501));
    assert_eq!(shown(window, cx).as_deref(), Some("base.tip"));

    update(&view, window, cx, |shell, _, cx| {
        let _ = shell.overlays.open_menu(
            AnchorTarget::Point { x: 600., y: 300. },
            vec![MenuItem::action("one", "One")],
            |_, _, _| {},
            cx,
        );
    });
    assert_eq!(shown(window, cx), None);
}

#[gpui::test]
fn a_visible_tooltip_follows_layout_changes_without_input(cx: &mut TestAppContext) {
    let (window, view) = harness::open(
        cx,
        HarnessOpts {
            theme: ThemeOptions {
                reduced_motion: true,
                ..ThemeOptions::default()
            },
            ..HarnessOpts::default()
        },
    );
    keys(window, cx, "tab tab tab tab");
    advance(cx, MS(301));
    assert_eq!(shown(window, cx).as_deref(), Some("base.tip"));
    let mut visual = visual(window, cx);
    let before = visual.debug_bounds("overlay.tooltip").unwrap();

    update(&view, window, cx, |shell, _, _| shell.tooltip_offset = 120.);
    assert_eq!(shown(window, cx).as_deref(), Some("base.tip"));
    let after = visual.debug_bounds("overlay.tooltip").unwrap();
    assert_ne!(before.origin.y, after.origin.y);
    let target = rect_of(&view, cx, "base.tip").unwrap();
    assert!(
        after.bottom() <= px(target.y),
        "{after:?} should be above {target:?}"
    );
    let renders = view.read_with(cx, |shell, _| shell.renders.get());
    advance(cx, Duration::from_secs(1));
    assert_eq!(view.read_with(cx, |shell, _| shell.renders.get()), renders);
}

#[gpui::test]
fn tooltip_text_is_the_focused_controls_accessible_description(cx: &mut TestAppContext) {
    use crate::a11y::snapshot::{tree, Recorder};

    cx.update(|cx| cx.set_global(Recorder::default()));
    let (window, view) = harness::open(cx, HarnessOpts::default());
    keys(window, cx, "tab tab tab tab");
    assert_eq!(focused(&view, cx).as_deref(), Some("base.tip"));
    cx.update(|cx| {
        let (update, keys) = tree(cx);
        let (_, id) = keys.iter().find(|(key, _)| key == "base.tip").unwrap();
        let (_, node) = update.nodes.iter().find(|(key, _)| key == id).unwrap();
        assert_eq!(node.role(), gpui::Role::Button);
        assert_eq!(node.description(), Some("Tip text"));
    });
}

//! The skip link (YAN-813): the first Tab stop, drawn only while focused, and moving focus into
//! the page's content; the sidebar never lands on it.

use crosshook_widgets::focus::Zone;
use gpui::{TestAppContext, VisualTestContext};

use super::assist::SKIP_LINK_ID;
use super::chrome::nav_id;
use super::tests::{focus, focused, navigate, open, DEFAULTS};
use super::{Shell, OPEN_CLASSIC_ID};
use crate::shell::route::Route;

const DESK: (f32, f32) = (1440.0, 900.0);

fn visible(view: &gpui::Entity<Shell>, cx: &mut VisualTestContext) -> bool {
    view.read_with(cx, |shell, _| shell.skip_link_visible())
}

fn zone(view: &gpui::Entity<Shell>, cx: &mut VisualTestContext) -> Zone {
    view.read_with(cx, |shell, _| shell.focus().zones().zone())
}

#[gpui::test]
fn the_skip_link_is_the_first_tab_stop_and_moves_focus_into_content(cx: &mut TestAppContext) {
    let (view, cx, _) = open(cx, DEFAULTS, DESK);
    assert!(!visible(&view, cx), "hidden until focused");
    cx.simulate_keystrokes("tab");
    assert_eq!(focused(&view, cx).as_deref(), Some(SKIP_LINK_ID));
    assert!(visible(&view, cx), "drawn while focused");

    cx.simulate_keystrokes("enter");
    assert_eq!(focused(&view, cx).as_deref(), Some(OPEN_CLASSIC_ID));
    assert_eq!(zone(&view, cx), Zone::Content);
    assert!(!visible(&view, cx), "hidden again once focus leaves");
}

#[gpui::test]
fn tab_order_runs_from_the_skip_link_into_the_sidebar_and_back(cx: &mut TestAppContext) {
    let (view, cx, _) = open(cx, DEFAULTS, DESK);
    cx.simulate_keystrokes("tab tab");
    assert_eq!(focused(&view, cx), Some(nav_id(Route::Library)));
    cx.simulate_keystrokes("shift-tab");
    assert_eq!(focused(&view, cx).as_deref(), Some(SKIP_LINK_ID));
}

#[gpui::test]
fn the_skip_link_lands_on_each_routes_declared_default(cx: &mut TestAppContext) {
    let (view, cx, _) = open(cx, DEFAULTS, DESK);
    navigate(&view, cx, Route::Settings);
    focus(&view, cx, SKIP_LINK_ID);
    cx.simulate_keystrokes("space");
    // Settings is ported (M3-06): its declared default is the first
    // section's nav entry, not the Classic button.
    assert_eq!(
        focused(&view, cx).as_deref(),
        Some(crate::screens::settings::DEFAULT_FOCUS)
    );
    assert_eq!(
        view.read_with(cx, |shell, _| shell.route()),
        Route::Settings
    );
}

#[gpui::test]
fn zone_cycling_into_the_sidebar_skips_the_link(cx: &mut TestAppContext) {
    let (view, cx, _) = open(cx, DEFAULTS, DESK);
    cx.simulate_keystrokes("tab enter");
    assert_eq!(zone(&view, cx), Zone::Content);
    cx.simulate_keystrokes("shift-f6");
    assert_eq!(zone(&view, cx), Zone::Sidebar);
    assert_eq!(focused(&view, cx), Some(nav_id(Route::Library)));
}

#[gpui::test]
fn arrows_and_home_in_the_sidebar_never_land_on_the_skip_link(cx: &mut TestAppContext) {
    let (view, cx, _) = open(cx, DEFAULTS, DESK);
    focus(&view, cx, nav_id(Route::Library));
    for key in ["up", "home", "left"] {
        cx.simulate_keystrokes(key);
        assert_ne!(focused(&view, cx).as_deref(), Some(SKIP_LINK_ID), "{key}");
        focus(&view, cx, nav_id(Route::Library));
    }
}

//! The route contracts under the controller: LT and RT cycling in [`Route::ALL`] order with
//! wrap and history, trigger-led focus, modal suppression, and every route's declared zones and
//! default checked against what the shell draws. It shares the harness of `super`.

use crosshook_widgets::focus::{FocusId, ModalZone, Zone};
use gpui::{TestAppContext, VisualTestContext};

use super::{assert_focused, depth, navigate, open, route, zone, Harness};
use super::{nav_id, PadControl, Route, OPEN_CLASSIC_ID};
use super::{tests, DEFAULTS, DESK};
use crate::shell::route::assert_zone_contract;

/// Entries on the back and the forward stacks.
fn history(h: &Harness, cx: &mut VisualTestContext) -> (usize, usize) {
    h.view.read_with(cx, |shell, _| {
        (shell.history().back_len(), shell.history().forward_len())
    })
}

/// F6 from the sidebar until it returns there: the route's zones after the sidebar, in order.
fn zone_cycle(h: &Harness, cx: &mut VisualTestContext) -> Vec<Zone> {
    let mut visited = Vec::new();
    for _ in 0..Zone::CYCLE.len() {
        h.tap(PadControl::RightTrigger, cx);
        visited.push(zone(h, cx));
        if zone(h, cx) == Zone::Sidebar {
            break;
        }
    }
    visited
}

/// Whether the shell draws no page for `route` (no host was given).
fn hostless(h: &Harness, cx: &mut VisualTestContext, route: Route) -> bool {
    h.view.read_with(cx, |shell, _| match route {
        Route::Settings => shell.settings_page().is_none(),
        _ => !shell.page_hosted(),
    })
}

#[gpui::test]
fn triggers_cycle_routes_in_route_all_order_with_wrap_and_history(cx: &mut TestAppContext) {
    let (h, cx) = open(cx);
    // RT walks Route::ALL from the home route, recording history like the sidebar does.
    h.tap(PadControl::RightTrigger2, cx);
    assert_eq!(route(&h, cx), Route::Install);
    h.tap(PadControl::RightTrigger2, cx);
    assert_eq!(route(&h, cx), Route::Health);
    assert_eq!(history(&h, cx), (2, 0));
    // History back (the keyboard), then RT again: a new navigation clears the forward stack.
    cx.simulate_keystrokes("alt-left");
    assert_eq!(route(&h, cx), Route::Install);
    assert_eq!(history(&h, cx), (1, 1));
    h.tap(PadControl::RightTrigger2, cx);
    assert_eq!(route(&h, cx), Route::Health);
    assert_eq!(history(&h, cx), (2, 0));

    // Both wrap at the ends of Route::ALL, and LT is the exact reverse of RT.
    navigate(&h, cx, Route::Settings);
    h.tap(PadControl::RightTrigger2, cx);
    assert_eq!(route(&h, cx), Route::Library, "Settings is the last route");
    h.tap(PadControl::LeftTrigger2, cx);
    assert_eq!(route(&h, cx), Route::Settings, "Library is the first route");
    for step in Route::ALL.iter().rev().skip(1) {
        h.tap(PadControl::LeftTrigger2, cx);
        assert_eq!(route(&h, cx), *step);
    }
    assert_eq!(
        route(&h, cx),
        Route::Library,
        "a full turn of LT returns home"
    );
}

#[gpui::test]
fn a_trigger_led_switch_lands_on_the_default_and_keeps_the_sidebar(cx: &mut TestAppContext) {
    let (h, cx) = open(cx);
    // Cold: Install's hostless fallback lands on Back because the native
    // field is not drawn without a host.
    h.tap(PadControl::RightTrigger2, cx);
    assert_eq!(route(&h, cx), Route::Install);
    assert_eq!(zone(&h, cx), Zone::Content);
    assert_focused(&h, cx, crate::shell::view::chrome::BACK_ID);
    // From the sidebar, the shared selection survives the switch.
    h.tap(PadControl::RightTrigger, cx);
    assert_focused(&h, cx, &nav_id(Route::Library));
    h.tap(PadControl::RightTrigger2, cx);
    assert_eq!(route(&h, cx), Route::Health);
    assert_focused(&h, cx, &nav_id(Route::Library));
    // A visited route remembers its hostless content item.
    h.tap(PadControl::LeftTrigger2, cx);
    assert_eq!(route(&h, cx), Route::Install);
    h.tap(PadControl::RightTrigger, cx);
    assert_eq!(zone(&h, cx), Zone::Content);
    assert_focused(&h, cx, crate::shell::view::chrome::BACK_ID);
}

#[gpui::test]
fn route_triggers_are_inert_under_a_modal_scope_outside_the_host(cx: &mut TestAppContext) {
    let (h, cx) = open(cx);
    h.view.update_in(cx, |shell, window, cx| {
        shell.focus.open_modal(ModalZone::Palette, 1, window, cx);
    });
    cx.run_until_parked();
    let modal = |cx: &mut VisualTestContext| {
        h.view
            .read_with(cx, |shell, _| shell.focus().zones().modal().is_some())
    };
    assert!(modal(cx));
    assert_eq!(depth(&h, cx), 0, "only the focus scope is open");
    h.tap(PadControl::RightTrigger2, cx);
    assert_eq!(route(&h, cx), Route::Library, "the trap holds");
    h.view.update_in(cx, |shell, window, cx| {
        shell.focus.close_modal(window, cx);
    });
    cx.run_until_parked();
    assert!(!modal(cx));
    h.tap(PadControl::RightTrigger2, cx);
    assert_eq!(route(&h, cx), Route::Install);
}

#[gpui::test]
fn every_route_passes_its_contract_and_draws_its_default_in_its_zone(cx: &mut TestAppContext) {
    for route in Route::ALL {
        assert_zone_contract(route);
    }
    let (h, cx) = open(cx);
    for to in Route::ALL {
        let info = to.info();
        let contract = info.gamepad;
        tests::focus(&h.view, cx, nav_id(to));
        navigate(&h, cx, to);
        assert_eq!(route(&h, cx), to);
        assert_eq!(zone(&h, cx), Zone::Sidebar, "the shared selection survives");
        // F6 visits exactly the declared zones, in order, back to the sidebar.
        let declared: Vec<_> = info
            .zones
            .iter()
            .skip(1)
            .copied()
            .chain([Zone::Sidebar])
            .collect();
        assert_eq!(zone_cycle(&h, cx), declared, "{to:?}");

        // The declared default is drawn unless the route is ported and hostless (the Library
        // here, whose page is the Classic placeholder instead).
        let default_drawn = h.view.update_in(cx, |shell, window, cx| {
            shell.focus_control(&FocusId::from(contract.default_focus), window, cx)
        });
        cx.run_until_parked();
        assert_eq!(
            default_drawn,
            !(info.ported && hostless(&h, cx, to)),
            "{to:?}"
        );

        // B lands in the declared zone, on the declared default or, for a hostless ported
        // route, the zone's first item: the header's Back once there is history, else the
        // placeholder.
        tests::focus(&h.view, cx, nav_id(to));
        h.tap(PadControl::East, cx);
        assert_eq!(zone(&h, cx), contract.default_zone, "{to:?}");
        if default_drawn {
            assert_focused(&h, cx, contract.default_focus);
        } else {
            let landed = tests::focused(&h.view, cx);
            assert!(
                matches!(
                    landed.as_deref(),
                    Some(OPEN_CLASSIC_ID | crate::shell::view::chrome::BACK_ID)
                ),
                "{to:?}: {landed:?}"
            );
        }
    }
}

#[gpui::test]
fn a_shell_outside_controller_mode_starts_no_reader(cx: &mut TestAppContext) {
    let (view, cx, _) = tests::open(cx, DEFAULTS, DESK);
    let attached = view.read_with(cx, |shell, _| shell.gamepad.is_some());
    assert!(!attached, "the test host leaves controller mode off");
}

#[test]
fn adjacent_routes_follow_route_all_and_wrap_at_both_ends() {
    let len = Route::ALL.len();
    let adjacent = crate::shell::view::gamepad::adjacent_route;
    for (index, route) in Route::ALL.iter().enumerate() {
        assert_eq!(adjacent(*route, true), Route::ALL[(index + 1) % len]);
        assert_eq!(adjacent(*route, false), Route::ALL[(index + len - 1) % len]);
    }
    assert_eq!(adjacent(Route::Settings, true), Route::Library);
    assert_eq!(adjacent(Route::Library, false), Route::Settings);
}

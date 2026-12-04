//! Every route at every viewport size (YAN-797): the native replacement for Classic's Playwright
//! route and breakpoint sweeps. One window over the fixture host (the real Library, Hero Detail
//! and Settings; the other pages are the "Open in Classic UI" placeholder until their hosts
//! exist) is resized through the viewports while each route is opened.

use crosshook_widgets::a11y::snapshot;
use gpui::{accesskit::Role, px, size, AppContext as _, TestAppContext, VisualTestContext};

use super::chrome::nav_id;
use super::{RegionProbe, Shell, OPEN_CLASSIC_ID};
use crate::screens::a11y_names::{audit, named, recorded};
use crate::shell::layout::LayoutKey;
use crate::shell::route::Route;
use crate::testing;

/// Classic's responsive breakpoint sweep sizes, and the 1024x800 deck window of its smoke suite.
const VIEWPORTS: [(f32, f32); 5] = [
    (1024.0, 800.0),
    (1280.0, 800.0),
    (1920.0, 1080.0),
    (2560.0, 1440.0),
    (3440.0, 1440.0),
];

/// Which routes the sweep drew as a native screen and which as the placeholder.
#[derive(Debug, Default)]
struct Coverage {
    /// Routes drawn as their native screen.
    native: Vec<Route>,
    /// Routes drawn as the Classic hand-off placeholder.
    placeholder: Vec<Route>,
}

fn selected_tabs(cx: &mut VisualTestContext) -> Vec<String> {
    let (update, keys) = cx.update(|_, cx| snapshot::tree(cx));
    keys.into_iter()
        .filter(|(key, _)| key.starts_with("nav."))
        .filter_map(|(key, id)| {
            let (_, node) = update.nodes.iter().find(|(node_id, _)| *node_id == id)?;
            (node.role() == Role::Tab && node.is_selected() == Some(true)).then_some(key)
        })
        .collect()
}

/// Classic: smoke.spec.ts › "browser dev mode smoke › route: ${route}" (9 routes) and
/// "responsive breakpoint sweep › ${w}x${h} › route": each route opens at each viewport with
/// its sidebar entry selected, its declared default focus (or the Classic hand-off) drawn
/// inside the window, the drawn regions inside the window, and a clean accessibility audit.
#[gpui::test]
fn every_route_opens_inside_every_viewport(cx: &mut TestAppContext) {
    cx.update(testing::record_accessibility);
    let fixture = testing::fixture_app().unwrap();
    let session = testing::fixture_session(&fixture);
    let host = testing::fixture_shell_host(&session, None);
    let (sim, shell) = testing::open_at(cx, VIEWPORTS[0], |window, cx| {
        cx.new(|cx| Shell::new(host, window, cx))
    })
    .unwrap();
    let probe = RegionProbe::default();
    shell.update(cx, |shell, _| shell.set_probe(probe.clone()));
    let cx = &mut VisualTestContext::from_window(sim.window(), cx);

    let mut coverage = Coverage::default();
    for (w, h) in VIEWPORTS {
        cx.simulate_resize(size(px(w), px(h)));
        cx.run_until_parked();
        // The resize really happened: the window is (w, h) and the shell laid out for it.
        let viewport = cx.update(|window, _| window.viewport_size());
        assert_eq!(
            (f32::from(viewport.width), f32::from(viewport.height)),
            (w, h),
            "the window is {w}x{h}"
        );
        for route in Route::ALL {
            let at = format!("{route:?} at {w}x{h}");
            // A region that stops being drawn for this route must not linger from the last one.
            probe.borrow_mut().clear();
            shell.update_in(cx, |shell, window, cx| shell.navigate(route, window, cx));
            cx.run_until_parked();
            assert_eq!(shell.read_with(cx, |shell, _| shell.route()), route, "{at}");
            let hosted = shell.read_with(cx, |shell, _| shell.page_hosted());

            // The sidebar marks exactly this route as the current one.
            let nodes = recorded(cx);
            assert_eq!(
                named(&nodes, &nav_id(route)).0,
                Role::Tab,
                "{at}: sidebar entry"
            );
            assert_eq!(selected_tabs(cx), [nav_id(route)], "{at}: selected entry");

            // Its declared default focus is drawn; an unhosted page draws the hand-off instead.
            let default = if hosted {
                route.info().gamepad.default_focus
            } else {
                OPEN_CLASSIC_ID
            };
            // A Kit text input records its node as `<id>.kit`.
            let kit = format!("{default}.kit");
            assert!(
                nodes
                    .iter()
                    .any(|(key, _, _)| key == default || *key == kit),
                "{at}: default focus {default} is not drawn: {:?}",
                nodes.iter().map(|n| n.0.as_str()).collect::<Vec<_>>()
            );
            let seen = if hosted {
                &mut coverage.native
            } else {
                &mut coverage.placeholder
            };
            if !seen.contains(&route) {
                seen.push(route);
            }
            let reached = shell.update_in(cx, |shell, window, cx| {
                let reached = shell.focus.focus(&default.into(), window, cx);
                cx.notify();
                reached
            });
            cx.run_until_parked();
            assert!(reached, "{at}: could not focus {default}");

            // The shell's layout bucket is the one this viewport maps to.
            let layout = shell.read_with(cx, |shell, _| shell.layout());
            let expected = LayoutKey::from_viewport(w, h);
            assert_eq!(
                layout.map(|layout| layout.key.bucket),
                Some(expected.bucket),
                "{at}: layout bucket"
            );

            // No horizontal overflow: every painted region and the focused control stay in the
            // window.
            assert!(probe.borrow().len() >= 4, "{at}: regions were not measured");
            for (name, bounds) in probe.borrow().iter() {
                let right = f32::from(bounds.origin.x + bounds.size.width);
                assert!(
                    right <= w + 0.5 && f32::from(bounds.origin.x) >= -0.5,
                    "{at}: {name} spans {bounds:?}"
                );
            }
            let focused = shell.read_with(cx, |shell, _| shell.focus().focused_rect());
            let focused = focused.unwrap_or_else(|| panic!("{at}: {default} has no bounds"));
            assert!(
                focused.x >= -0.5 && focused.x + focused.width <= w + 0.5,
                "{at}: {default} spills out of the window: {focused:?}"
            );
            let report = audit(cx, None);
            assert!(report.interactive > 0, "{at}: the audit checked nothing");
            report.assert_clean();
        }
    }

    // The sweep must have exercised both kinds of page, and Compatibility (not ported) must
    // offer the named Classic hand-off.
    assert!(coverage.native.contains(&Route::Library), "{coverage:?}");
    assert!(coverage.native.contains(&Route::Settings), "{coverage:?}");
    assert!(coverage.placeholder.contains(&Route::Compatibility));
    shell.update_in(cx, |shell, window, cx| {
        shell.navigate(Route::Compatibility, window, cx);
    });
    cx.run_until_parked();
    let nodes = recorded(cx);
    assert_eq!(
        named(&nodes, OPEN_CLASSIC_ID),
        (Role::Button, "Open in Classic UI".to_owned())
    );
}

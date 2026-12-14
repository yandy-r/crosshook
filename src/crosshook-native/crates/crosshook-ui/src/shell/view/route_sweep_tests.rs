//! Every route at every viewport size (YAN-797): the route and breakpoint sweeps. One window
//! over the fixture host (the real Library, Hero Detail and Settings; the idle test pages for
//! the other routes) is resized through the viewports while each route is opened.

use crosshook_widgets::a11y::snapshot;
use gpui::{accesskit::Role, px, size, AppContext as _, TestAppContext, VisualTestContext};

use super::chrome::nav_id;
use super::{RegionProbe, Shell, ShellHost};
use crate::screens::a11y_names::{audit, named, recorded};
use crate::shell::layout::LayoutKey;
use crate::shell::route::Route;
use crate::testing;

/// The responsive breakpoint sweep sizes, and the 1024x800 deck window.
const VIEWPORTS: [(f32, f32); 5] = [
    (1024.0, 800.0),
    (1280.0, 800.0),
    (1920.0, 1080.0),
    (2560.0, 1440.0),
    (3440.0, 1440.0),
];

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

/// The routes whose declared default waits for data the idle test pages never load: Proton
/// Manager's provider filter needs the catalog, Discover's search the settings read.
const GATED: [Route; 2] = [Route::ProtonManager, Route::Discover];

/// Each route opens at each viewport with its sidebar entry selected, its page's declared
/// default focus (unless the page is [`GATED`]) drawn inside the window, the drawn regions inside the window, and a clean
/// accessibility audit.
#[gpui::test]
fn every_route_opens_inside_every_viewport(cx: &mut TestAppContext) {
    cx.update(testing::record_accessibility);
    let fixture = testing::fixture_app().unwrap();
    let session = testing::fixture_session(&fixture);
    // The production Library, Hero Detail and Settings over the fixture stores; the other
    // pages are the idle test pages, whose reads never reach the fixture's runtime (the
    // deterministic scheduler forbids a wake-up from it).
    let host = ShellHost {
        proton_manager: testing::idle_proton_manager_host(),
        community: testing::idle_community(),
        compatibility: testing::idle_compatibility_host(),
        discover: testing::idle_discover_host(),
        host_tools: testing::idle_host_tools_host(),
        health: testing::idle_health_host(),
        install: testing::idle_install_host(),
        // A probe that answers, so the Host Tools page's refresh is enabled.
        nags: testing::quiet_nag_board_host(),
        ..cx.update(|cx| testing::fixture_shell_host(&session, None, cx))
    };
    let (sim, shell) = testing::open_at(cx, VIEWPORTS[0], |window, cx| {
        cx.new(|cx| Shell::new(host, window, cx))
    })
    .unwrap();
    let probe = RegionProbe::default();
    shell.update(cx, |shell, _| shell.set_probe(probe.clone()));
    let cx = &mut VisualTestContext::from_window(sim.window(), cx);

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

            // The sidebar marks exactly this route as the current one.
            let nodes = recorded(cx);
            assert_eq!(
                named(&nodes, &nav_id(route)).0,
                Role::Tab,
                "{at}: sidebar entry"
            );
            assert_eq!(selected_tabs(cx), [nav_id(route)], "{at}: selected entry");

            // Every route draws its page, and its declared default focus unless the page
            // waits for a setting the fixture leaves off.
            let default = route.info().gamepad.default_focus;
            // A Kit text input records its node as `<id>.kit`.
            let kit = format!("{default}.kit");
            let drawn = nodes
                .iter()
                .any(|(key, _, _)| key == default || *key == kit);
            let expected = !GATED.contains(&route);
            assert_eq!(
                drawn,
                expected,
                "{at}: default focus {default} drawn: {:?}",
                nodes.iter().map(|n| n.0.as_str()).collect::<Vec<_>>()
            );
            if drawn {
                let reached = shell.update_in(cx, |shell, window, cx| {
                    let reached = shell.focus.focus(&default.into(), window, cx);
                    cx.notify();
                    reached
                });
                cx.run_until_parked();
                assert!(reached, "{at}: could not focus {default}");
            }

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
            if drawn {
                let focused = shell.read_with(cx, |shell, _| shell.focus().focused_rect());
                let focused = focused.unwrap_or_else(|| panic!("{at}: {default} has no bounds"));
                assert!(
                    focused.x >= -0.5 && focused.x + focused.width <= w + 0.5,
                    "{at}: {default} spills out of the window: {focused:?}"
                );
            }
            let report = audit(cx, None);
            assert!(report.interactive > 0, "{at}: the audit checked nothing");
            report.assert_clean();
        }
    }
}

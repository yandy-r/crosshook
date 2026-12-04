//! The Host Tools page's accessibility tree (YAN-797): an axe-like audit of the page and the
//! expanded state of each card's Guidance and Details toggles.

use crosshook_widgets::a11y::snapshot;
use gpui::{accesskit::Role, TestAppContext, VisualTestContext};

use super::tests::{cached, rig, Rig};
use super::FOCUS_PREFIX;
use crate::screens::a11y_names::{assert_all_named, audit, named, recorded};
use crate::screens::nag_board::fake::Script;

fn visual(rig: &Rig, cx: &mut TestAppContext) -> VisualTestContext {
    VisualTestContext::from_window(rig.sim.window(), cx)
}

/// A control's expanded state in a fresh frame; `None` when it exposes none.
fn expanded(vcx: &mut VisualTestContext, key: &str) -> Option<bool> {
    vcx.update(|window, cx| {
        snapshot::clear(cx);
        window.refresh();
    });
    vcx.run_until_parked();
    let (update, keys) = vcx.update(|_, cx| snapshot::tree(cx));
    let id = keys.iter().find(|(k, _)| k == key)?.1;
    let (_, node) = update.nodes.iter().find(|(node_id, _)| *node_id == id)?;
    node.is_expanded()
}

/// Classic: routes.a11y.test.tsx › HostToolsPage accessibility › has no axe violations.
#[gpui::test]
fn the_page_has_no_accessibility_violations(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(snapshot::Recorder::default()));
    let rig = rig(cx, cached(), Script::default());
    let mut vcx = visual(&rig, cx);
    let report = audit(&mut vcx, Some(FOCUS_PREFIX));
    report.assert_clean();
    assert!(report.interactive >= 10, "{} controls", report.interactive);
    let nodes = recorded(&mut vcx);
    assert!(assert_all_named(&nodes, FOCUS_PREFIX) >= 10);
    assert_eq!(named(&nodes, super::REFRESH_ID).0, Role::Button);
}

/// Classic: routes.a11y.test.tsx › HostToolsPage accessibility (the Guidance and Details
/// disclosure buttons are not announced as plain buttons: they expose whether they are open).
#[gpui::test]
fn guidance_and_details_toggles_expose_their_expanded_state(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(snapshot::Recorder::default()));
    let rig = rig(cx, cached(), Script::default());
    // MangoHud (index 1) is unavailable, so it has install guidance; every card has details.
    for control in ["guidance", "details"] {
        let key = format!("host-tools.tool.1.{control}");
        let mut vcx = visual(&rig, cx);
        assert_eq!(expanded(&mut vcx, &key), Some(false), "{key} starts closed");
        rig.sim.click(cx, key.clone());
        let mut vcx = visual(&rig, cx);
        assert_eq!(expanded(&mut vcx, &key), Some(true), "{key} opens");
        let nodes = recorded(&mut vcx);
        let (role, name) = named(&nodes, &key);
        assert_eq!(role, Role::Button);
        assert!(name.starts_with("Hide "), "{name}");
        rig.sim.click(cx, key.clone());
        let mut vcx = visual(&rig, cx);
        assert_eq!(expanded(&mut vcx, &key), Some(false), "{key} closes");
    }
}

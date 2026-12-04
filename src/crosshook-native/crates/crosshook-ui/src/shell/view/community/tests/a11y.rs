//! The Community route's accessibility tree (YAN-797): an axe-like audit of the browse list and
//! the tap panel, and the import wizard as a named modal dialog that traps focus.

use crosshook_widgets::a11y::snapshot;
use crosshook_widgets::focus::Zone;
use gpui::{accesskit::Role, TestAppContext, VisualTestContext};

use super::{activate, await_element, open, wizard_modal};
use crate::screens::a11y_names::{assert_all_named, audit, named, recorded};
use crate::testing;

fn recording(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(snapshot::Recorder::default()));
}

/// Classic: routes.a11y.test.tsx › CommunityPage accessibility › has no axe violations (the
/// browse list, its search and the tap panel).
#[gpui::test]
fn the_browse_list_and_the_tap_panel_have_no_accessibility_violations(cx: &mut TestAppContext) {
    recording(cx);
    let app = testing::fixture_app().unwrap();
    let (sim, _shell) = open(cx, &app);
    let mut vcx = VisualTestContext::from_window(sim.window(), cx);
    let report = audit(&mut vcx, Some("community."));
    report.assert_clean();
    assert!(report.interactive >= 4, "{} controls", report.interactive);
    let nodes = recorded(&mut vcx);
    assert_eq!(
        named(&nodes, "community.tap.add"),
        (Role::Button, "Add tap".into())
    );
    assert_eq!(
        named(&nodes, "community.export"),
        (Role::Button, "Export profile…".into())
    );
    assert!(assert_all_named(&nodes, "community.") >= 4);
}

/// Classic: routes.a11y.test.tsx › CommunityPage accessibility (the import wizard is a named,
/// modal dialog, and Tab and Shift+Tab never leave it).
#[gpui::test]
fn the_import_wizard_is_a_named_modal_dialog_that_traps_focus(cx: &mut TestAppContext) {
    recording(cx);
    let app = testing::fixture_app().unwrap();
    let manifest = app.community_manifest().unwrap();
    let (sim, shell) = open(cx, &app);
    activate(&shell, cx, manifest);
    await_element(&sim, cx, "profile-editor.profile");
    let modal = wizard_modal(&shell, cx);
    let prefix = format!("overlay.{modal}.");

    let mut vcx = VisualTestContext::from_window(sim.window(), cx);
    let report = audit(&mut vcx, Some("overlay."));
    report.assert_clean();
    assert!(report.dialogs >= 1, "the wizard is a dialog");
    assert!(report.interactive > 0);
    let nodes = recorded(&mut vcx);
    assert!(assert_all_named(&nodes, &prefix) > 0);

    for key in [
        "tab",
        "tab",
        "tab",
        "shift-tab",
        "shift-tab",
        "tab",
        "tab",
        "tab",
        "tab",
    ] {
        sim.tap_key(cx, key);
        shell.read_with(cx, |shell, _| {
            assert_eq!(shell.focus.zones().zone(), Zone::Overlay, "after {key}");
            let focused = shell
                .focus
                .zones()
                .focused()
                .map(|id| id.as_str().to_owned());
            let focused = focused.expect("the wizard holds focus");
            assert!(
                focused.starts_with(&prefix)
                    || focused.starts_with("profile-editor.")
                    || focused.starts_with("community.import."),
                "focus left the wizard after {key}: {focused}"
            );
        });
    }
}

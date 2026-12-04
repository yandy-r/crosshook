//! The Discover page's accessibility tree (YAN-797): an axe-like audit of the page and of the
//! trainer picker, which is a named modal dialog that traps focus.

use crosshook_widgets::a11y::snapshot;
use crosshook_widgets::focus::Zone;
use gpui::{accesskit::Role, TestAppContext};

use super::tests::{open, screen};
use super::FOCUS_PREFIX;
use crate::screens::a11y_names::{assert_all_named, audit, named, recorded};

fn recording(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(snapshot::Recorder::default()));
}

/// Classic: routes.a11y.test.tsx › DiscoverPage accessibility › has no axe violations.
#[gpui::test]
fn the_page_has_no_accessibility_violations(cx: &mut TestAppContext) {
    recording(cx);
    let (_view, cx, _backend) = open(cx);
    let report = audit(cx, Some(FOCUS_PREFIX));
    report.assert_clean();
    assert!(report.interactive >= 3, "{} controls", report.interactive);
    let nodes = recorded(cx);
    assert!(assert_all_named(&nodes, FOCUS_PREFIX) >= 3);
    assert_eq!(
        named(&nodes, &format!("{}.kit", super::SEARCH_ID)),
        (Role::TextInput, "Search trainer catalog".to_owned())
    );
    assert_eq!(named(&nodes, "discover.facet.game").0, Role::ComboBox);
}

/// Classic: routes.a11y.test.tsx › DiscoverPage accessibility (the trainer picker is a named,
/// modal dialog; Tab and Shift+Tab never leave it).
#[gpui::test]
fn the_trainer_modal_is_a_named_modal_dialog_that_traps_focus(cx: &mut TestAppContext) {
    recording(cx);
    let (view, cx, _backend) = open(cx);
    let page = screen(&view, cx);
    page.update_in(cx, |s, _, cx| s.open_trainer_modal(cx));
    cx.run_until_parked();
    let modal = page
        .read_with(cx, |s, _| s.trainer_modal().expect("modal id"))
        .get();
    let prefix = format!("overlay.{modal}.");

    let report = audit(cx, Some("overlay."));
    report.assert_clean();
    assert!(report.dialogs >= 1, "the trainer picker is a dialog");
    assert!(report.interactive > 0);
    let nodes = recorded(cx);
    assert!(assert_all_named(&nodes, &prefix) > 0);
    assert_eq!(
        named(&nodes, &format!("{prefix}close")),
        (Role::Button, "Close".to_owned())
    );

    for key in [
        "tab",
        "tab",
        "tab",
        "shift-tab",
        "shift-tab",
        "tab",
        "tab",
        "tab",
    ] {
        cx.simulate_keystrokes(key);
        cx.run_until_parked();
        view.read_with(cx, |shell, _| {
            assert_eq!(shell.focus().zones().zone(), Zone::Overlay, "after {key}");
            let focused = shell
                .focus()
                .zones()
                .focused()
                .map(|id| id.as_str().to_owned());
            let focused = focused.expect("the picker holds focus");
            assert!(
                focused.starts_with(&prefix),
                "focus left the picker after {key}: {focused}"
            );
        });
    }
}

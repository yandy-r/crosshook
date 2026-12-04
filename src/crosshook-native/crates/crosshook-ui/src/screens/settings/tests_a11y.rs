//! Accessibility of every Settings section (YAN-797): an axe-like audit of the nav and the
//! section pane, and a Tab walk whose every stop has a name.

use crosshook_view_model::settings::SettingsSection;
use crosshook_widgets::a11y::snapshot;
use gpui::TestAppContext;

use super::nav_focus_id;
use super::prefix_storage::{target_focus_id, REMOVE_ID, SCAN_ID};
use super::tests::{depth, open, page, press};
use super::tests_traversal::{focus, name_of, names, tab_walk};
use crate::screens::a11y_names::{assert_all_named, audit, recorded};

/// Classic: routes.a11y.test.tsx › SettingsPage accessibility › has no axe violations, for
/// every section of the page (Classic renders them all on one scrolling page).
#[gpui::test]
fn every_section_has_no_accessibility_violations_and_every_tab_stop_is_named(
    cx: &mut TestAppContext,
) {
    cx.update(|cx| cx.set_global(snapshot::Recorder::default()));
    let (view, cx, _) = open(cx, SettingsSection::General);
    for &section in SettingsSection::ALL {
        page(&view, cx).update(cx, |s, cx| s.restore_section(section, cx));
        cx.run_until_parked();
        assert_eq!(
            page(&view, cx).read_with(cx, |s, _| s.view_model().section()),
            section
        );

        let report = audit(cx, Some("settings."));
        assert!(
            report.violations.is_empty(),
            "{section:?}: {:?}",
            report.violations
        );
        assert!(report.interactive > 0, "{section:?} drew no control");

        let nodes = names(cx);
        focus(&view, cx, &nav_focus_id(section));
        for id in tab_walk(&view, cx, 40) {
            assert!(
                !name_of(&nodes, &id).is_empty(),
                "{section:?}: Tab stop {id} has no name"
            );
        }
    }
}

/// Classic: routes.a11y.test.tsx › SettingsPage accessibility (a confirmation dialog): the
/// storage cleanup's confirmation is a named modal dialog and Tab and Shift+Tab stay inside it.
#[gpui::test]
fn the_cleanup_confirmation_is_a_named_modal_dialog_that_traps_focus(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(snapshot::Recorder::default()));
    let (view, cx, _) = open(cx, SettingsSection::StorageHealth);
    press(&view, cx, SCAN_ID);
    press(&view, cx, target_focus_id(0));
    press(&view, cx, REMOVE_ID);
    assert_eq!(depth(&view, cx), 1, "the confirmation is open");

    let report = audit(cx, Some("overlay."));
    report.assert_clean();
    assert!(report.dialogs >= 1, "the confirmation is a dialog");
    assert!(report.interactive >= 2, "Cancel and the destructive action");
    let nodes = recorded(cx);
    assert!(assert_all_named(&nodes, "overlay.") >= 2);

    let focused = |view: &gpui::Entity<crate::shell::Shell>, cx: &mut gpui::VisualTestContext| {
        view.read_with(cx, |shell, _| {
            shell
                .focus()
                .zones()
                .focused()
                .map(|id| id.as_str().to_owned())
        })
        .expect("the confirmation holds focus")
    };
    for key in ["tab", "tab", "tab", "shift-tab", "shift-tab", "tab"] {
        cx.simulate_keystrokes(key);
        cx.run_until_parked();
        let now = focused(&view, cx);
        assert!(
            now.starts_with("overlay."),
            "focus left the dialog after {key}: {now}"
        );
    }
}

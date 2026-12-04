//! The shell chrome's accessibility tree (YAN-797): every sidebar entry, header button and the
//! inspector handle carries the name a screen reader reads, and the axe-like audit over the
//! recorded tree is clean.

use crosshook_widgets::a11y::snapshot;
use gpui::{accesskit::Role, TestAppContext};

use super::chrome::{
    nav_id, BACK_ID, COMMAND_PALETTE_ID, CURRENTLY_PLAYING_ID, FAVORITES_ID, FORWARD_ID,
    TOGGLE_SIDEBAR_ID,
};
use super::panels::INSPECTOR_HANDLE_ID;
use super::tests::{open, DEFAULTS};
use crate::screens::a11y_names::{audit, named, recorded};
use crate::shell::route::Route;

/// Classic: skip-link.a11y › "AppShell chrome passes axe"; components.a11y › "Inspector
/// accessibility › has no axe violations for a route without inspector body".
#[gpui::test]
fn the_shell_chrome_is_named_and_passes_the_audit(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(snapshot::Recorder::default()));
    let (_view, cx, _) = open(cx, DEFAULTS, (1440.0, 900.0));
    let nodes = recorded(cx);

    for route in Route::ALL {
        let info = route.info();
        assert_eq!(
            named(&nodes, &nav_id(route)),
            (Role::Tab, info.nav_label.to_owned()),
            "{route:?} sidebar entry"
        );
    }
    for (key, role, name) in [
        (FAVORITES_ID, Role::Button, "Favorites"),
        (CURRENTLY_PLAYING_ID, Role::Button, "Currently Playing"),
        (COMMAND_PALETTE_ID, Role::Button, "Command palette"),
        (TOGGLE_SIDEBAR_ID, Role::Button, "Collapse sidebar"),
        (BACK_ID, Role::Button, "Go back"),
        (FORWARD_ID, Role::Button, "Go forward"),
        // The inspector's resize handle is a keyboard-steppable slider named for what it sizes.
        (INSPECTOR_HANDLE_ID, Role::Slider, "Inspector width"),
    ] {
        assert_eq!(named(&nodes, key), (role, name.to_owned()), "{key}");
    }

    let report = audit(cx, None);
    assert!(report.interactive > 0, "the audit checked nothing");
    report.assert_clean();
}

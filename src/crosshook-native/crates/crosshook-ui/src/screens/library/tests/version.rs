//! The version badge on grid cards and list rows (M4-15): the status stored with
//! each profile's latest snapshot, none without one.

use crosshook_view_model::version::VersionStatus;

use super::*;

fn versioned_backend() -> Backend {
    let mut backend = library_backend();
    backend.cards[0].version = Some(VersionStatus::GameUpdated);
    backend.cards[1].version = Some(VersionStatus::Matched);
    backend
}

fn drawn(cx: &mut VisualTestContext, selector: &'static str) -> bool {
    cx.debug_bounds(selector).is_some()
}

#[gpui::test]
fn cards_and_rows_show_the_stored_version_status(cx: &mut TestAppContext) {
    let (view, cx, _harness) = open(cx, versioned_backend(), true);
    assert_eq!(visible(&view, cx), ["alpha", "beta", "gamma"]);
    assert!(drawn(cx, "library.version.0:Game Updated"));
    assert!(drawn(cx, "library.version.1:Matched"));
    for selector in [
        "library.version.2:Game Updated",
        "library.version.2:Matched",
        "library.version.2:Untracked",
        "library.version.2:Unknown",
    ] {
        assert!(!drawn(cx, selector), "no snapshot, no badge");
    }

    send(&view, cx, LibraryIntent::SetViewMode(LibraryViewMode::List));
    assert!(drawn(cx, "library.version.0:Game Updated"));
    assert!(drawn(cx, "library.version.1:Matched"));
}

#[gpui::test]
fn a_reload_replaces_the_badge(cx: &mut TestAppContext) {
    let (view, cx, harness) = open(cx, versioned_backend(), true);
    assert!(drawn(cx, "library.version.0:Game Updated"));
    // Mark as verified elsewhere, then the shell asks the Library to reload.
    harness.backend.borrow_mut().cards[0].version = Some(VersionStatus::Matched);
    send(&view, cx, LibraryIntent::Refresh);
    assert!(drawn(cx, "library.version.0:Matched"));
    assert!(!drawn(cx, "library.version.0:Game Updated"));
}

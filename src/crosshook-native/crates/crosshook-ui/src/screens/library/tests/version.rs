//! The version badge on grid cards and list rows (M4-15): the status stored with
//! each profile's latest snapshot, none without one.

use crosshook_view_model::version::VersionStatus;
use crosshook_widgets::a11y::snapshot;
use gpui::accesskit::Role;

use super::*;
use crate::screens::a11y_names::{named, recorded};

fn versioned_backend() -> Backend {
    let mut backend = library_backend();
    backend.cards[0].version = Some(VersionStatus::GameUpdated);
    backend.cards[1].version = Some(VersionStatus::Matched);
    backend.cards[2].version = Some(VersionStatus::Untracked);
    backend
}

fn drawn(cx: &mut VisualTestContext, selector: &'static str) -> bool {
    cx.debug_bounds(selector).is_some()
}

fn show_list(view: &Entity<Shell>, cx: &mut VisualTestContext) {
    // Give the virtual list enough room to paint all three fixture rows.
    cx.simulate_resize(size(px(1920.), px(1080.)));
    send(view, cx, LibraryIntent::SetViewMode(LibraryViewMode::List));
}

#[gpui::test]
fn cards_and_rows_show_the_stored_version_status(cx: &mut TestAppContext) {
    let (view, cx, _harness) = open(cx, versioned_backend(), true);
    assert_eq!(visible(&view, cx), ["alpha", "beta", "gamma"]);
    assert!(drawn(cx, "library.version.0:Game Updated"));
    assert!(drawn(cx, "library.version.1:Matched"));
    assert!(drawn(cx, "library.version.2:Untracked"));

    show_list(&view, cx);
    assert!(drawn(cx, "library.version.0:Game Updated"));
    assert!(drawn(cx, "library.version.1:Matched"));
    assert!(drawn(cx, "library.version.2:Untracked"));
}

fn assert_version_names(cx: &mut VisualTestContext) {
    let nodes = recorded(cx);
    assert_eq!(
        named(&nodes, "library.card.0"),
        (Role::ListItem, "Alpha Quest, Game Updated".to_owned())
    );
    assert_eq!(
        named(&nodes, "library.card.1"),
        (Role::ListItem, "Beta Racer, Matched".to_owned())
    );
    assert_eq!(
        named(&nodes, "library.card.2"),
        (Role::ListItem, "gamma, Untracked".to_owned())
    );
}

/// Orca on a real display (YAN-3257): the virtual grid exposes one option per card. Include the
/// version badge in that option's name so its state is spoken when the card receives focus.
#[gpui::test]
fn grid_card_names_include_the_version_status(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(snapshot::Recorder::default()));
    let (_view, cx, _harness) = open(cx, versioned_backend(), true);
    assert_version_names(cx);
}

/// The list reuses the same virtual items and must expose the same profile-and-version names.
#[gpui::test]
fn list_row_names_include_the_version_status(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(snapshot::Recorder::default()));
    let (view, cx, _harness) = open(cx, versioned_backend(), true);
    show_list(&view, cx);
    assert_version_names(cx);
}

/// A card without a stored snapshot keeps its ordinary name and draws no version badge.
#[gpui::test]
fn profile_without_a_snapshot_has_no_version_suffix(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(snapshot::Recorder::default()));
    let (_view, cx, _harness) = open(cx, library_backend(), true);
    let nodes = recorded(cx);
    assert_eq!(
        named(&nodes, "library.card.2"),
        (Role::ListItem, "gamma".to_owned())
    );
    for selector in [
        "library.version.2:Game Updated",
        "library.version.2:Matched",
        "library.version.2:Untracked",
        "library.version.2:Unknown",
    ] {
        assert!(!drawn(cx, selector), "no snapshot, no badge");
    }
}

/// Version badges belong with the card controls, below the cover's title-bearing art.
#[gpui::test]
fn grid_version_badge_does_not_cover_the_art_title(cx: &mut TestAppContext) {
    let (_view, cx, _harness) = open(cx, versioned_backend(), true);
    let cover = cx
        .debug_bounds("library.grid.cover.0")
        .expect("first card cover");
    let badge = cx
        .debug_bounds("library.version.0:Game Updated")
        .expect("version badge");
    assert!(
        badge.origin.y >= cover.bottom(),
        "badge {badge:?} should start below the cover {cover:?}"
    );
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

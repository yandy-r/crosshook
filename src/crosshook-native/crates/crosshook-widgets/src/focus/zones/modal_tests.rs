//! Tests for opening modal scopes with an initial focus and for the modal depth.

use super::super::geometry::Rect;
use super::super::item::{A11y, FocusId, FocusItem, ModalZone, Role, Zone};
use super::FocusZones;

fn item(id: &'static str, zone: Zone, x: f32, y: f32) -> FocusItem {
    FocusItem::new(
        id,
        zone,
        Rect::new(x, y, 100.0, 40.0),
        A11y::new(Role::Button, id),
    )
}

fn id(s: &'static str) -> FocusId {
    FocusId::from(s)
}

fn focused(zones: &FocusZones) -> Option<&str> {
    zones.focused().map(FocusId::as_str)
}

/// A base card plus a dialog with three buttons.
fn dialog() -> Vec<FocusItem> {
    vec![
        item("card.0", Zone::Content, 200.0, 0.0),
        item("dialog.ok", Zone::Overlay, 300.0, 300.0),
        item("dialog.cancel", Zone::Overlay, 420.0, 300.0),
        item("dialog.more", Zone::Overlay, 540.0, 300.0),
    ]
}

#[test]
fn the_initial_id_lands_instead_of_the_first_item() {
    let items = dialog();
    let mut z = FocusZones::new("library");
    z.focus(&items, &id("card.0"));
    z.open_modal_with(ModalZone::Overlay, 0, Some(id("dialog.cancel")));
    assert_eq!(
        z.sync(&items),
        None,
        "a reachable initial id is kept, not repaired"
    );
    assert_eq!(focused(&z), Some("dialog.cancel"));
}

#[test]
fn an_absent_initial_id_falls_back_to_the_first_item() {
    let items = dialog();
    let mut z = FocusZones::new("library");
    z.open_modal_with(ModalZone::Overlay, 0, Some(id("dialog.missing")));
    assert_eq!(z.sync(&items), Some(id("dialog.ok")));
}

#[test]
fn a_disabled_initial_id_falls_back_to_the_first_item() {
    let mut items = dialog();
    items[2] = items[2].clone().disabled(true);
    let mut z = FocusZones::new("library");
    z.open_modal_with(ModalZone::Overlay, 0, Some(id("dialog.cancel")));
    assert_eq!(z.sync(&items), Some(id("dialog.ok")));
}

#[test]
fn an_initial_id_outside_the_scope_falls_back_to_the_first_item() {
    let items = dialog();
    let mut z = FocusZones::new("library");
    z.open_modal_with(ModalZone::Overlay, 0, Some(id("card.0")));
    assert_eq!(
        z.sync(&items),
        Some(id("dialog.ok")),
        "a base item behind the dialog is not reachable"
    );
}

#[test]
fn open_modal_without_an_initial_id_still_lands_on_the_first_item() {
    let items = dialog();
    let mut z = FocusZones::new("library");
    z.focus(&items, &id("card.0"));
    z.open_modal(ModalZone::Overlay, 0);
    assert_eq!(z.sync(&items), Some(id("dialog.ok")));
}

#[test]
fn modal_depth_counts_stacked_scopes() {
    let mut z = FocusZones::new("library");
    assert_eq!(z.modal_depth(), 0);
    z.open_modal(ModalZone::Overlay, 0);
    assert_eq!(z.modal_depth(), 1);
    z.open_modal_with(ModalZone::Overlay, 1, Some(id("confirm.yes")));
    assert_eq!(z.modal_depth(), 2);
    assert!(z.close_modal());
    assert_eq!(z.modal_depth(), 1);
    assert!(z.close_modal());
    assert_eq!(z.modal_depth(), 0);
    assert!(!z.close_modal(), "closing with nothing open stays false");
    assert_eq!(z.modal_depth(), 0);
}

#[test]
fn closing_restores_the_opener_after_an_initial_focus() {
    let items = dialog();
    let mut z = FocusZones::new("library");
    z.focus(&items, &id("card.0"));
    z.open_modal_with(ModalZone::Overlay, 0, Some(id("dialog.more")));
    z.sync(&items);
    assert_eq!(focused(&z), Some("dialog.more"));
    assert!(z.close_modal());
    assert_eq!(z.sync(&items), None, "the opener is restored and valid");
    assert_eq!(focused(&z), Some("card.0"));
}

#[test]
fn stacked_scopes_restore_the_scope_below_not_the_initial_id() {
    let mut items = dialog();
    items.push(item("confirm.yes", Zone::Overlay, 320.0, 340.0).layer(1));
    items.push(item("confirm.no", Zone::Overlay, 440.0, 340.0).layer(1));
    let mut z = FocusZones::new("library");
    z.open_modal_with(ModalZone::Overlay, 0, Some(id("dialog.cancel")));
    z.sync(&items);
    z.open_modal_with(ModalZone::Overlay, 1, Some(id("confirm.no")));
    z.sync(&items);
    assert_eq!(focused(&z), Some("confirm.no"));
    assert!(z.close_modal());
    assert_eq!(z.sync(&items), None);
    assert_eq!(
        focused(&z),
        Some("dialog.cancel"),
        "the lower dialog gets its own focus back"
    );
}

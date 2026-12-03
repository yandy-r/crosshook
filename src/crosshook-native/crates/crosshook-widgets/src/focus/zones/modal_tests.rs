//! Tests for opening modal scopes with an initial focus, for the modal depth, and for
//! LB/RB section cycling inside a sectioned modal (YAN-2820).

use super::super::geometry::Rect;
use super::super::item::{A11y, FocusId, FocusItem, ModalSection, ModalZone, Role, Zone};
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

const HEADER: ModalSection = ModalSection::new_static("header");
const BODY: ModalSection = ModalSection::new_static("body");
const FOOTER: ModalSection = ModalSection::new_static("footer");

/// A sectioned dialog like the wizard: one header button, two body fields, two footer buttons,
/// plus a base card behind it. Registration order is body, header, footer (the wizard's Tab
/// order); cycling order is header, body, footer.
fn wizard() -> Vec<FocusItem> {
    vec![
        item("card.0", Zone::Content, 200.0, 0.0),
        item("body.a", Zone::Overlay, 300.0, 100.0).section(BODY.clone()),
        item("body.b", Zone::Overlay, 300.0, 160.0).section(BODY.clone()),
        item("foot.a", Zone::Overlay, 300.0, 400.0).section(FOOTER.clone()),
        item("head.skip", Zone::Overlay, 600.0, 20.0).section(HEADER.clone()),
        item("body.c", Zone::Overlay, 300.0, 220.0).section(BODY.clone()),
        item("foot.b", Zone::Overlay, 420.0, 400.0).section(FOOTER.clone()),
    ]
}

fn open_wizard(items: &[FocusItem]) -> FocusZones {
    let mut z = FocusZones::new("library");
    z.focus(items, &id("card.0"));
    z.open_modal_with_sections(
        ModalZone::Overlay,
        0,
        None,
        &[HEADER.clone(), BODY.clone(), FOOTER.clone()],
    );
    z.sync(items);
    z
}

#[test]
fn rb_cycles_header_body_footer_and_wraps_lb_reverses() {
    let items = wizard();
    let mut z = open_wizard(&items);
    assert_eq!(focused(&z), Some("body.a"), "opens on the first body field");
    assert_eq!(
        z.cycle_zone(&items, true),
        Some(id("foot.a")),
        "body → footer"
    );
    assert_eq!(
        z.cycle_zone(&items, true),
        Some(id("head.skip")),
        "footer → header wraps"
    );
    assert_eq!(
        z.cycle_zone(&items, true),
        Some(id("body.a")),
        "header → body"
    );
    assert_eq!(
        z.cycle_zone(&items, false),
        Some(id("head.skip")),
        "LB reverses body → header"
    );
    assert_eq!(
        z.cycle_zone(&items, false),
        Some(id("foot.a")),
        "header → footer"
    );
    assert_eq!(
        z.cycle_zone(&items, false),
        Some(id("body.a")),
        "footer → body"
    );
}

#[test]
fn section_cycling_remembers_each_section_and_never_leaves_the_modal() {
    let items = wizard();
    let mut z = open_wizard(&items);
    assert!(z.focus(&items, &id("body.c")));
    assert_eq!(z.cycle_zone(&items, true), Some(id("foot.a")));
    assert!(z.focus(&items, &id("foot.b")));
    assert_eq!(
        z.cycle_zone(&items, true),
        Some(id("head.skip")),
        "footer → header"
    );
    assert_eq!(
        z.cycle_zone(&items, true),
        Some(id("body.c")),
        "the body remembers its field"
    );
    assert_eq!(
        z.cycle_zone(&items, false),
        Some(id("head.skip")),
        "LB returns to the header"
    );
    assert_eq!(
        z.cycle_zone(&items, false),
        Some(id("foot.b")),
        "the footer remembers its button"
    );
    assert!(!z.focus(&items, &id("card.0")), "the trap still holds");
    assert_eq!(z.modal_section(), Some(&FOOTER));
}

#[test]
fn a_modal_without_sections_keeps_zone_cycling_inert() {
    let items = dialog();
    let mut z = FocusZones::new("library");
    z.open_modal(ModalZone::Overlay, 0);
    z.sync(&items);
    assert_eq!(focused(&z), Some("dialog.ok"));
    assert_eq!(z.cycle_zone(&items, true), None, "RB does nothing");
    assert_eq!(z.cycle_zone(&items, false), None, "LB does nothing");
    assert_eq!(focused(&z), Some("dialog.ok"));
    assert!(!z.modal_cycles_sections());
}

#[test]
fn section_cycling_skips_empty_and_disabled_sections() {
    let mut items = wizard();
    // The header's only control is disabled (Skip while busy): RB goes body → footer directly.
    items[4] = items[4].clone().disabled(true);
    let mut z = open_wizard(&items);
    assert_eq!(focused(&z), Some("body.a"));
    assert_eq!(z.cycle_zone(&items, true), Some(id("foot.a")));
    assert_eq!(
        z.cycle_zone(&items, true),
        Some(id("body.a")),
        "footer wraps past the empty header to the body"
    );
    // A modal whose sections hold one reachable group between them cannot cycle.
    let mut single = wizard();
    single.retain(|item| item.id.as_str() != "head.skip" && !item.id.as_str().starts_with("foot."));
    let mut z = FocusZones::new("library");
    z.open_modal_with_sections(
        ModalZone::Overlay,
        0,
        None,
        &[HEADER.clone(), BODY.clone(), FOOTER.clone()],
    );
    z.sync(&single);
    assert_eq!(z.cycle_zone(&single, true), None);
}

#[test]
fn only_the_topmost_modals_sections_cycle() {
    let mut items = wizard();
    items.push(item("confirm.yes", Zone::Overlay, 320.0, 340.0).layer(1));
    items.push(item("confirm.no", Zone::Overlay, 440.0, 340.0).layer(1));
    let mut z = open_wizard(&items);
    // A confirm without sections over the wizard: cycling is inert again.
    z.open_modal(ModalZone::Overlay, 1);
    z.sync(&items);
    assert_eq!(focused(&z), Some("confirm.yes"));
    assert_eq!(z.cycle_zone(&items, true), None);
    assert!(z.close_modal());
    z.sync(&items);
    assert_eq!(
        z.cycle_zone(&items, true),
        Some(id("foot.a")),
        "closing the confirm restores wizard cycling"
    );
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

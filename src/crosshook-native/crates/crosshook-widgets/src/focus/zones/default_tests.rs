//! Tests for declared defaults ([`FocusZones::register_default`]): where focus lands when a zone
//! has no valid memory, and that a stale, disabled or missing default never traps focus.

use super::super::geometry::{Dir, Rect};
use super::super::item::{A11y, FocusId, FocusItem, ModalZone, Role, Zone};
use super::FocusZones;

/// The focus id the route declares: the page's own control.
const PAGE_CONTROL: &str = "page.control";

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

/// A page in registration order: the sidebar, then the header controls in the content
/// zone before the page's own control, then the console drawer handle (content as well).
fn page() -> Vec<FocusItem> {
    vec![
        item("nav.library", Zone::Sidebar, 0.0, 0.0),
        item("nav.install", Zone::Sidebar, 0.0, 60.0),
        item("nav.settings", Zone::Sidebar, 0.0, 120.0),
        item("header.back", Zone::Content, 200.0, 0.0),
        item("header.forward", Zone::Content, 300.0, 0.0),
        item(PAGE_CONTROL, Zone::Content, 200.0, 120.0),
        item("console.resize", Zone::Content, 200.0, 240.0),
    ]
}

/// `page()` without the page control: a route whose declared default is not drawn.
fn without_page_control() -> Vec<FocusItem> {
    page()
        .into_iter()
        .filter(|item| item.id.as_str() != PAGE_CONTROL)
        .collect()
}

fn disable(items: &mut [FocusItem], id: &str) {
    items
        .iter_mut()
        .find(|item| item.id.as_str() == id)
        .expect("the item is drawn")
        .disabled = true;
}

#[test]
fn a_declared_default_beats_registration_order() {
    let items = page();
    let mut z = FocusZones::new("install");
    assert_eq!(
        z.sync(&items),
        Some(id("header.back")),
        "with no default, the zone's first item lands: the header, before the page"
    );
    let mut z = FocusZones::new("install");
    z.register_default("install", Zone::Content, PAGE_CONTROL);
    assert_eq!(z.sync(&items), Some(id(PAGE_CONTROL)));
    assert_eq!(z.zone(), Zone::Content);
    assert_eq!(
        z.remembered(Zone::Content),
        Some(&id(PAGE_CONTROL)),
        "landing on the default remembers it like any other focus"
    );
}

#[test]
fn memory_beats_the_default() {
    let items = page();
    let mut z = FocusZones::new("install");
    z.register_default("install", Zone::Content, PAGE_CONTROL);
    z.sync(&items);
    z.focus(&items, &id("header.forward"));

    // Out of the zone and back in: the remembered header control, not the default.
    z.cycle_zone(&items, true);
    assert_eq!(z.zone(), Zone::Sidebar);
    assert_eq!(z.cycle_zone(&items, false), Some(id("header.forward")));

    // The same across a route switch.
    z.set_route("library");
    z.sync(&items);
    z.set_route("install");
    assert_eq!(focused(&z), Some("header.forward"));
}

#[test]
fn a_disabled_default_falls_back_and_never_traps_focus() {
    let mut z = FocusZones::new("install");
    z.register_default("install", Zone::Content, PAGE_CONTROL);
    let mut items = page();
    assert_eq!(z.sync(&items), Some(id(PAGE_CONTROL)));
    disable(&mut items, PAGE_CONTROL);
    assert_eq!(
        z.sync(&items),
        Some(id("header.back")),
        "a default that became disabled is skipped"
    );

    // Disabled from the start: the zone's first item, not the default.
    let mut items = page();
    disable(&mut items, PAGE_CONTROL);
    let mut z = FocusZones::new("install");
    z.register_default("install", Zone::Content, PAGE_CONTROL);
    assert_eq!(z.sync(&items), Some(id("header.back")));
}

#[test]
fn a_stale_default_falls_back_to_the_first_reachable_item() {
    // The route stopped drawing its default (a ported page replaced the button).
    let items = without_page_control();
    let mut z = FocusZones::new("install");
    z.register_default("install", Zone::Content, PAGE_CONTROL);
    assert_eq!(z.sync(&items), Some(id("header.back")));
}

#[test]
fn cycle_zone_lands_on_the_zones_default() {
    let items = page();
    let mut z = FocusZones::new("install");
    z.register_default("install", Zone::Content, PAGE_CONTROL);
    z.focus(&items, &id("nav.settings"));
    assert_eq!(
        z.cycle_zone(&items, true),
        Some(id(PAGE_CONTROL)),
        "Sidebar → Content, as the Inspector is empty"
    );
    assert_eq!(
        z.cycle_zone(&items, false),
        Some(id("nav.settings")),
        "the sidebar's memory"
    );
}

#[test]
fn set_route_lands_on_the_destination_default() {
    let items = page();
    let mut z = FocusZones::new("library");
    z.register_default("install", Zone::Content, PAGE_CONTROL);
    z.focus(&items, &id("header.forward"));
    z.set_route("install");
    assert_eq!(
        focused(&z),
        Some(PAGE_CONTROL),
        "the destination's default replaces the focus carried over from the previous route"
    );
    assert_eq!(
        z.sync(&items),
        None,
        "the default is drawn, nothing to repair"
    );
}

#[test]
fn set_route_keeps_the_sidebar_item_that_switched_the_route() {
    // From the sidebar, the current zone is the sidebar: its memory wins, and the content
    // default stays where it belongs.
    let items = page();
    let mut z = FocusZones::new("library");
    z.register_default("install", Zone::Content, PAGE_CONTROL);
    z.focus(&items, &id("nav.install"));
    z.set_route("install");
    assert_eq!(focused(&z), Some("nav.install"));
    assert_eq!(z.sync(&items), None);
}

#[test]
fn a_stale_destination_default_falls_back_to_the_zones_first_item() {
    // The destination stopped drawing its declared default.
    let items = without_page_control();
    let mut z = FocusZones::new("library");
    z.register_default("install", Zone::Content, PAGE_CONTROL);
    z.focus(&items, &id("header.forward"));
    z.set_route("install");
    assert_eq!(
        focused(&z),
        Some(PAGE_CONTROL),
        "adopted before the route has drawn"
    );
    assert_eq!(
        z.sync(&items),
        Some(id("header.back")),
        "not drawn on install, so the zone's first item"
    );
}

#[test]
fn a_default_of_another_route_or_zone_does_not_apply() {
    let items = page();
    let mut z = FocusZones::new("library");
    z.register_default("install", Zone::Content, PAGE_CONTROL);
    z.register_default("library", Zone::Inspector, "header.forward");
    assert_eq!(
        z.sync(&items),
        Some(id("header.back")),
        "neither install's content default nor library's inspector default is consulted"
    );
}

#[test]
fn a_later_registration_replaces_the_default() {
    let items = page();
    let mut z = FocusZones::new("install");
    z.register_default("install", Zone::Content, PAGE_CONTROL);
    z.register_default("install", Zone::Content, "header.forward");
    assert_eq!(z.sync(&items), Some(id("header.forward")));
}

#[test]
fn a_default_never_pulls_focus_out_of_a_modal() {
    let mut items = page();
    items.push(item("dialog.ok", Zone::Overlay, 300.0, 300.0));
    let mut z = FocusZones::new("install");
    z.register_default("install", Zone::Content, PAGE_CONTROL);
    assert_eq!(z.sync(&items), Some(id(PAGE_CONTROL)));
    z.open_modal(ModalZone::Overlay, 0);
    assert_eq!(
        z.sync(&items),
        Some(id("dialog.ok")),
        "the dialog traps focus"
    );
    // With the dialog's control gone, focus is cleared rather than landing on the default behind.
    let closed: Vec<_> = items
        .iter()
        .filter(|item| item.zone != Zone::Overlay)
        .cloned()
        .collect();
    assert_eq!(z.sync(&closed), None);
    assert_eq!(focused(&z), None);
}

#[test]
fn a_tab_only_item_is_reached_only_by_tab_and_direct_focus() {
    let mut items = vec![
        item("skip", Zone::Sidebar, 0.0, 0.0).tab_only(),
        item("nav.a", Zone::Sidebar, 0.0, 50.0),
        item("nav.b", Zone::Sidebar, 0.0, 100.0),
        item("page.main", Zone::Content, 200.0, 50.0),
    ];
    let mut z = FocusZones::new("install");
    // Tab from nothing lands on it, and it is focused but not remembered.
    assert_eq!(z.next(&items, true), Some(id("skip")));
    assert_eq!(z.remembered(Zone::Sidebar), None);
    assert!(z.focus(&items, &id("page.main")));
    assert_eq!(
        z.cycle_zone(&items, false),
        Some(id("nav.a")),
        "F6 skips it"
    );
    // Arrows (and the D-pad) and Home never pick it.
    assert_eq!(
        z.arrow(&items, Dir::Up),
        Some(id("nav.b")),
        "Up wraps past it"
    );
    assert_eq!(z.edge(&items, false), Some(id("nav.a")), "Home skips it");
    // Leaving it remembers nothing new, and a repair lands on a navigable item.
    assert!(z.focus(&items, &id("skip")));
    assert_eq!(z.remembered(Zone::Sidebar), Some(&id("nav.a")));
    items.retain(|item| item.id.as_str() != "nav.a" && item.id.as_str() != "nav.b");
    items.retain(|item| item.id.as_str() != "skip");
    assert_eq!(z.sync(&items), Some(id("page.main")));
}

//! Simulator tests for [`FocusZones`]: traversal order, spatial navigation in a grid and in a
//! form, zone memory across route switches, modal scoping, disabled-skip and zone hand-off.

use super::super::geometry::{Dir, Rect};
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

/// Sidebar column at x 0, a 3x2 card grid at x 200.., an inspector column at x 700.
fn shell() -> Vec<FocusItem> {
    vec![
        item("nav.library", Zone::Sidebar, 0.0, 0.0),
        item("nav.profiles", Zone::Sidebar, 0.0, 60.0),
        item("nav.settings", Zone::Sidebar, 0.0, 120.0),
        item("card.0", Zone::Content, 200.0, 0.0),
        item("card.1", Zone::Content, 320.0, 0.0),
        item("card.2", Zone::Content, 440.0, 0.0),
        item("card.3", Zone::Content, 200.0, 60.0),
        item("card.4", Zone::Content, 320.0, 60.0),
        item("card.5", Zone::Content, 440.0, 60.0),
        item("inspector.launch", Zone::Inspector, 700.0, 0.0),
        item("inspector.edit", Zone::Inspector, 700.0, 60.0),
    ]
}

/// A two-column form: labels are not focusable, fields are, with a save button below.
fn form() -> Vec<FocusItem> {
    vec![
        item("form.name", Zone::Content, 200.0, 0.0),
        item("form.exe", Zone::Content, 200.0, 60.0),
        item("form.prefix", Zone::Content, 200.0, 120.0),
        item("form.proton", Zone::Content, 420.0, 0.0),
        item("form.fps", Zone::Content, 420.0, 60.0),
        item("form.save", Zone::Content, 420.0, 180.0),
    ]
}

#[test]
fn tab_follows_registration_order_and_wraps_both_ways() {
    let items = shell();
    let mut z = FocusZones::new("library");
    assert_eq!(z.next(&items, true), Some(id("nav.library")));
    assert_eq!(z.next(&items, true), Some(id("nav.profiles")));
    for _ in 0..9 {
        z.next(&items, true);
    }
    assert_eq!(focused(&z), Some("inspector.edit"));
    assert_eq!(
        z.next(&items, true),
        Some(id("nav.library")),
        "Tab wraps to the first item"
    );
    assert_eq!(
        z.next(&items, false),
        Some(id("inspector.edit")),
        "Shift+Tab wraps back"
    );
    let mut fresh = FocusZones::new("library");
    assert_eq!(
        fresh.next(&items, false),
        Some(id("inspector.edit")),
        "Shift+Tab from nothing"
    );
}

#[test]
fn arrows_walk_a_grid_by_row_and_column() {
    let items = shell();
    let mut z = FocusZones::new("library");
    assert!(z.focus(&items, &id("card.0")));
    assert_eq!(z.arrow(&items, Dir::Right), Some(id("card.1")));
    assert_eq!(z.arrow(&items, Dir::Down), Some(id("card.4")));
    assert_eq!(z.arrow(&items, Dir::Right), Some(id("card.5")));
    assert_eq!(z.arrow(&items, Dir::Up), Some(id("card.2")));
}

#[test]
fn arrows_walk_a_form_down_columns_and_across_rows() {
    let items = form();
    let mut z = FocusZones::new("profiles");
    z.focus(&items, &id("form.name"));
    assert_eq!(z.arrow(&items, Dir::Down), Some(id("form.exe")));
    assert_eq!(
        z.arrow(&items, Dir::Right),
        Some(id("form.fps")),
        "same row beats the save button"
    );
    assert_eq!(z.arrow(&items, Dir::Down), Some(id("form.save")));
    assert_eq!(
        z.arrow(&items, Dir::Left),
        Some(id("form.prefix")),
        "nearest row to the left"
    );
}

#[test]
fn arrows_wrap_within_a_zone_when_nothing_lies_ahead() {
    let items = shell();
    let mut z = FocusZones::new("library");
    z.focus(&items, &id("card.4"));
    assert_eq!(
        z.arrow(&items, Dir::Down),
        Some(id("card.1")),
        "wraps to the top of the column"
    );
    z.focus(&items, &id("nav.settings"));
    assert_eq!(z.arrow(&items, Dir::Down), Some(id("nav.library")));
}

#[test]
fn arrows_hand_off_at_zone_edges_to_the_remembered_item() {
    let items = shell();
    let mut z = FocusZones::new("library");
    z.focus(&items, &id("card.0"));
    assert_eq!(
        z.arrow(&items, Dir::Left),
        Some(id("nav.library")),
        "nearest sidebar item"
    );
    z.focus(&items, &id("nav.settings"));
    z.focus(&items, &id("card.3"));
    assert_eq!(
        z.arrow(&items, Dir::Left),
        Some(id("nav.settings")),
        "the sidebar's remembered item wins when it lies in that direction"
    );
    z.focus(&items, &id("card.5"));
    assert_eq!(z.arrow(&items, Dir::Right), Some(id("inspector.edit")));
    assert_eq!(z.zone(), Zone::Inspector);
}

#[test]
fn disabled_items_are_skipped_by_every_move() {
    let mut items = shell();
    for it in &mut items {
        if it.id.as_str() == "card.1" || it.id.as_str() == "nav.profiles" {
            it.disabled = true;
        }
    }
    let mut z = FocusZones::new("library");
    z.focus(&items, &id("card.0"));
    assert_eq!(
        z.arrow(&items, Dir::Right),
        Some(id("card.2")),
        "arrow skips a disabled card"
    );
    z.focus(&items, &id("nav.library"));
    assert_eq!(
        z.next(&items, true),
        Some(id("nav.settings")),
        "Tab skips a disabled item"
    );
    assert!(
        !z.focus(&items, &id("card.1")),
        "a disabled item cannot be focused directly"
    );
}

#[test]
fn focus_repairs_when_the_focused_item_becomes_disabled_or_disappears() {
    let mut items = shell();
    let mut z = FocusZones::new("library");
    z.focus(&items, &id("card.0"));
    z.focus(&items, &id("card.4"));
    assert_eq!(z.sync(&items), None, "nothing to repair");
    items.retain(|it| it.id.as_str() != "card.4");
    assert_eq!(
        z.sync(&items),
        Some(id("card.0")),
        "first item of the zone when memory is gone"
    );
    items
        .iter_mut()
        .find(|it| it.id.as_str() == "card.0")
        .unwrap()
        .disabled = true;
    assert_eq!(z.sync(&items), Some(id("card.1")));
    assert_eq!(FocusZones::new("x").sync(&[]), None, "nothing reachable");
}

#[test]
fn f6_cycles_base_zones_with_memory() {
    let items = shell();
    let mut z = FocusZones::new("library");
    z.focus(&items, &id("card.4"));
    assert_eq!(z.cycle_zone(&items, true), Some(id("inspector.launch")));
    assert_eq!(z.cycle_zone(&items, true), Some(id("nav.library")));
    assert_eq!(
        z.cycle_zone(&items, true),
        Some(id("card.4")),
        "content remembers its card"
    );
    assert_eq!(
        z.cycle_zone(&items, false),
        Some(id("nav.library")),
        "Shift+F6 goes back"
    );
    let no_inspector: Vec<_> = items
        .iter()
        .filter(|i| i.zone != Zone::Inspector)
        .cloned()
        .collect();
    z.focus(&no_inspector, &id("card.0"));
    assert_eq!(
        z.cycle_zone(&no_inspector, true),
        Some(id("nav.library")),
        "empty zones are skipped"
    );
}

#[test]
fn home_and_end_stay_in_the_current_zone() {
    let items = shell();
    let mut z = FocusZones::new("library");
    z.focus(&items, &id("card.4"));
    assert_eq!(z.edge(&items, false), Some(id("card.0")));
    assert_eq!(z.edge(&items, true), Some(id("card.5")));
    z.focus(&items, &id("nav.profiles"));
    assert_eq!(z.edge(&items, true), Some(id("nav.settings")));
}

#[test]
fn zone_memory_is_kept_per_route_across_route_switches() {
    let library = shell();
    let profiles = form();
    let mut z = FocusZones::new("library");
    z.focus(&library, &id("card.5"));
    z.set_route("profiles");
    assert_eq!(
        z.sync(&profiles),
        Some(id("form.name")),
        "a new route starts on its first item"
    );
    z.focus(&profiles, &id("form.fps"));
    z.set_route("library");
    assert_eq!(
        z.sync(&library),
        None,
        "the restored card is still there, nothing to repair"
    );
    assert_eq!(focused(&z), Some("card.5"));
    z.set_route("profiles");
    z.sync(&profiles);
    assert_eq!(focused(&z), Some("form.fps"));
    assert_eq!(z.remembered(Zone::Content), Some(&id("form.fps")));
    z.set_route("profiles");
    assert_eq!(
        focused(&z),
        Some("form.fps"),
        "switching to the same route changes nothing"
    );
}

#[test]
fn modal_scope_traps_focus_and_restores_the_opener() {
    let mut items = shell();
    items.push(item("dialog.ok", Zone::Overlay, 300.0, 300.0));
    items.push(item("dialog.cancel", Zone::Overlay, 420.0, 300.0));
    let mut z = FocusZones::new("library");
    z.focus(&items, &id("card.2"));
    z.open_modal(ModalZone::Overlay, 0);
    assert_eq!(z.modal(), Some((Zone::Overlay, 0)));
    assert_eq!(
        z.sync(&items),
        Some(id("dialog.ok")),
        "the dialog opens on its first item"
    );
    assert_eq!(z.next(&items, true), Some(id("dialog.cancel")));
    assert_eq!(
        z.next(&items, true),
        Some(id("dialog.ok")),
        "Tab cycles inside the dialog"
    );
    assert_eq!(
        z.arrow(&items, Dir::Left),
        Some(id("dialog.cancel")),
        "arrows wrap, never leave"
    );
    assert_eq!(
        z.cycle_zone(&items, true),
        None,
        "F6 is disabled while a modal is open"
    );
    assert!(
        !z.focus(&items, &id("card.0")),
        "clicks behind the dialog do not take focus"
    );
    assert!(z.close_modal());
    assert_eq!(
        z.sync(&items),
        None,
        "the opener is restored and still valid"
    );
    assert_eq!(focused(&z), Some("card.2"));
    assert!(!z.close_modal(), "no scope left");
}

#[test]
fn only_the_topmost_of_stacked_modals_is_reachable() {
    let mut items = shell();
    items.push(item("dialog.ok", Zone::Overlay, 300.0, 300.0));
    items.push(item("confirm.yes", Zone::Overlay, 320.0, 340.0).layer(1));
    items.push(item("palette.input", Zone::Palette, 300.0, 20.0));
    let mut z = FocusZones::new("library");
    z.open_modal(ModalZone::Overlay, 0);
    z.sync(&items);
    z.open_modal(ModalZone::Overlay, 1);
    assert_eq!(z.sync(&items), Some(id("confirm.yes")));
    assert!(
        !z.focus(&items, &id("dialog.ok")),
        "the lower dialog is out of scope"
    );
    z.close_modal();
    z.sync(&items);
    assert_eq!(focused(&z), Some("dialog.ok"));
    z.close_modal();
    z.open_modal(ModalZone::Palette, 0);
    assert_eq!(z.sync(&items), Some(id("palette.input")));
    z.close_modal();
    assert!(
        !z.focus(&items, &id("palette.input")),
        "modal-zone items are unreachable with no modal open"
    );
}

#[test]
fn a_route_switch_from_the_sidebar_keeps_sidebar_focus_and_its_shared_memory() {
    let library = shell();
    let mut z = FocusZones::new("library");
    z.focus(&library, &id("nav.profiles"));
    z.set_route("profiles");
    assert_eq!(
        focused(&z),
        Some("nav.profiles"),
        "the item that switched the route keeps focus"
    );
    let mut profiles = form();
    profiles.extend(library.iter().filter(|i| i.zone == Zone::Sidebar).cloned());
    assert_eq!(
        z.sync(&profiles),
        None,
        "the sidebar item is drawn on every route"
    );
    z.focus(&profiles, &id("form.fps"));
    z.focus(&profiles, &id("nav.settings"));
    z.set_route("settings");
    assert_eq!(
        z.remembered(Zone::Sidebar),
        Some(&id("nav.settings")),
        "one sidebar memory for all routes"
    );
    assert_eq!(
        z.remembered(Zone::Content),
        None,
        "content memory is per route"
    );
}

#[test]
fn left_and_right_in_a_single_column_do_nothing() {
    let items = vec![
        item("list.0", Zone::Content, 200.0, 0.0),
        item("list.1", Zone::Content, 200.0, 60.0),
        item("list.2", Zone::Content, 200.0, 120.0),
    ];
    let mut z = FocusZones::new("library");
    z.focus(&items, &id("list.1"));
    assert_eq!(z.arrow(&items, Dir::Left), None);
    assert_eq!(z.arrow(&items, Dir::Right), None);
    assert_eq!(focused(&z), Some("list.1"));
    assert_eq!(z.arrow(&items, Dir::Down), Some(id("list.2")));
    assert_eq!(
        z.arrow(&items, Dir::Down),
        Some(id("list.0")),
        "Down still wraps in the column"
    );
}

#[test]
fn home_and_end_in_an_empty_zone_do_nothing() {
    let items: Vec<_> = shell()
        .into_iter()
        .filter(|i| i.zone != Zone::Content)
        .collect();
    let mut z = FocusZones::new("library");
    assert_eq!(z.zone(), Zone::Content);
    assert_eq!(z.edge(&items, false), None);
    assert_eq!(z.edge(&items, true), None);
    assert_eq!(focused(&z), None);
}

#[test]
fn tab_from_an_item_that_became_disabled_moves_on_from_its_position() {
    let mut items = shell();
    let mut z = FocusZones::new("library");
    z.focus(&items, &id("card.1"));
    items
        .iter_mut()
        .find(|i| i.id.as_str() == "card.1")
        .unwrap()
        .disabled = true;
    assert_eq!(z.next(&items, true), Some(id("card.2")));
    z.focus(&items, &id("card.2"));
    items
        .iter_mut()
        .find(|i| i.id.as_str() == "card.2")
        .unwrap()
        .disabled = true;
    assert_eq!(
        z.next(&items, false),
        Some(id("card.0")),
        "Shift+Tab skips the disabled card.1"
    );
}

#[test]
fn a_move_among_500_focusables_stays_under_a_millisecond() {
    use std::time::{Duration, Instant};
    // 25 x 20 card grid in the content zone plus a sidebar: 500 focusables in all.
    let mut items: Vec<FocusItem> = (0..10)
        .map(|i| {
            FocusItem::new(
                format!("nav.{i}"),
                Zone::Sidebar,
                Rect::new(0.0, i as f32 * 50.0, 150.0, 40.0),
                A11y::new(Role::Link, "nav"),
            )
        })
        .collect();
    items.extend((0..490).map(|i| {
        let (col, row) = (i % 25, i / 25);
        let rect = Rect::new(200.0 + col as f32 * 120.0, row as f32 * 160.0, 110.0, 150.0);
        FocusItem::new(
            format!("card.{i}"),
            Zone::Content,
            rect,
            A11y::new(Role::ListItem, "card"),
        )
    }));
    assert_eq!(items.len(), 500);
    let mut z = FocusZones::new("library");
    z.focus(&items, &FocusId::from("card.250".to_string()));
    let dirs = [Dir::Right, Dir::Down, Dir::Left, Dir::Up];
    let mut samples: Vec<Duration> = (0..200)
        .map(|i| {
            // `layout`: the gpui layer rebuilds the item list from prepaint bounds every frame.
            let start = Instant::now();
            let frame: Vec<FocusItem> = items.clone();
            z.sync(&frame);
            z.arrow(&frame, dirs[i % dirs.len()]);
            start.elapsed()
        })
        .collect();
    samples.sort();
    let median = samples[samples.len() / 2];
    assert!(
        median <= Duration::from_millis(1),
        "median focus move took {median:?}"
    );
}

#[test]
fn tab_skips_items_that_are_not_tab_stops_but_arrows_reach_them() {
    // A tab strip's unselected tabs sit between a field and a button.
    let items = vec![
        item("field", Zone::Content, 0.0, 0.0),
        item("tab.a", Zone::Content, 0.0, 60.0),
        item("tab.b", Zone::Content, 120.0, 60.0).tab_stop(false),
        item("tab.c", Zone::Content, 240.0, 60.0).tab_stop(false),
        item("save", Zone::Content, 0.0, 120.0),
    ];
    let mut z = FocusZones::new("form");
    assert!(z.focus(&items, &id("tab.a")));
    assert_eq!(z.next(&items, true), Some(id("save")), "forward skips");
    assert_eq!(z.next(&items, false), Some(id("tab.a")), "backward skips");
    assert_eq!(z.arrow(&items, Dir::Right), Some(id("tab.b")));
    assert_eq!(z.arrow(&items, Dir::Right), Some(id("tab.c")));
    // Tab from an item that is not a stop moves on to the next stop either way.
    assert_eq!(z.next(&items, true), Some(id("save")));
    assert!(z.focus(&items, &id("tab.c")));
    assert_eq!(z.next(&items, false), Some(id("tab.a")));
}

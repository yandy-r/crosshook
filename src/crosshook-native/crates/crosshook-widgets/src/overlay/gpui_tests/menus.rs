//! Menu suite: the context-menu trigger, navigation, closing and corner placement.

use gpui::{point, px, Entity, Modifiers, MouseButton, TestAppContext, WindowHandle};

use super::harness::{
    focused, gpui_focused, keys, open, rect_of, update, visual, HarnessOpts, Shell,
};
use crate::focus::Rect;
use crate::overlay::placement::{AnchorTarget, MARGIN};
use crate::overlay::MenuItem;

/// The shell opened with `base.card` focused (Tab to `base.open`, `other`, then `card`).
fn open_on_card(cx: &mut TestAppContext) -> (WindowHandle<Shell>, Entity<Shell>) {
    let (window, view) = open(cx, HarnessOpts::default());
    keys(window, cx, "tab tab tab");
    assert_eq!(focused(&view, cx).as_deref(), Some("base.card"));
    assert!(gpui_focused(window, cx, "base.card"));
    (window, view)
}

/// How many overlays the host holds open.
fn depth(window: WindowHandle<Shell>, view: &Entity<Shell>, cx: &mut TestAppContext) -> usize {
    update(view, window, cx, |shell, _, cx| shell.overlays.depth(cx))
}

/// The ids chosen in the menu so far.
fn selected(view: &Entity<Shell>, cx: &mut TestAppContext) -> Vec<String> {
    view.read_with(cx, |shell, _| shell.selected.borrow().clone())
}

/// The `overlay.<n>.` prefix of the open menu's item ids, read from the focused item.
fn menu_prefix(view: &Entity<Shell>, cx: &mut TestAppContext) -> String {
    let id = focused(view, cx).expect("a menu item holds focus");
    let (prefix, _) = id
        .rsplit_once('.')
        .unwrap_or_else(|| panic!("{id} is not a dotted overlay id"));
    assert!(prefix.starts_with("overlay."), "{id} is an overlay item");
    format!("{prefix}.")
}

/// The id of the menu item `item` in the open menu.
fn item_id(prefix: &str, item: &str) -> String {
    format!("{prefix}{item}")
}

fn center(rect: Rect) -> gpui::Point<gpui::Pixels> {
    point(
        px(rect.x + rect.width / 2.0),
        px(rect.y + rect.height / 2.0),
    )
}

fn assert_menu_closed_on(
    window: WindowHandle<Shell>,
    view: &Entity<Shell>,
    cx: &mut TestAppContext,
    base: &'static str,
) {
    assert_eq!(depth(window, view, cx), 0, "the menu is closed");
    assert_eq!(focused(view, cx).as_deref(), Some(base));
    assert!(gpui_focused(window, cx, base), "gpui focus is on {base}");
}

#[gpui::test]
fn shift_f10_opens_the_menu_on_its_first_enabled_item(cx: &mut TestAppContext) {
    let (window, view) = open_on_card(cx);
    keys(window, cx, "shift-f10");
    assert_eq!(depth(window, &view, cx), 1, "the menu is open");
    let prefix = menu_prefix(&view, cx);
    let first = item_id(&prefix, "first");
    assert_eq!(focused(&view, cx), Some(first.clone()));
    assert!(gpui_focused(window, cx, first));
    assert!(selected(&view, cx).is_empty(), "opening chooses nothing");
}

#[gpui::test]
fn the_menu_key_opens_the_menu_on_its_first_enabled_item(cx: &mut TestAppContext) {
    let (window, view) = open_on_card(cx);
    keys(window, cx, "menu");
    assert_eq!(depth(window, &view, cx), 1, "the menu is open");
    let prefix = menu_prefix(&view, cx);
    let first = item_id(&prefix, "first");
    assert_eq!(focused(&view, cx), Some(first.clone()));
    assert!(gpui_focused(window, cx, first));
}

#[gpui::test]
fn down_skips_the_disabled_item_and_enter_selects_the_next_one(cx: &mut TestAppContext) {
    let (window, view) = open_on_card(cx);
    keys(window, cx, "shift-f10");
    let prefix = menu_prefix(&view, cx);

    keys(window, cx, "down");
    let second = item_id(&prefix, "second");
    assert_eq!(
        focused(&view, cx),
        Some(second.clone()),
        "Down skips the disabled item"
    );
    assert!(gpui_focused(window, cx, second));

    keys(window, cx, "enter");
    assert_eq!(selected(&view, cx), ["second"]);
    assert_menu_closed_on(window, &view, cx, "base.card");
}

#[gpui::test]
fn end_and_home_move_to_the_last_and_first_items(cx: &mut TestAppContext) {
    let (window, view) = open_on_card(cx);
    keys(window, cx, "shift-f10");
    let prefix = menu_prefix(&view, cx);

    keys(window, cx, "end");
    let third = item_id(&prefix, "third");
    assert_eq!(
        focused(&view, cx),
        Some(third.clone()),
        "End goes to the last item"
    );
    assert!(gpui_focused(window, cx, third));

    keys(window, cx, "home");
    let first = item_id(&prefix, "first");
    assert_eq!(
        focused(&view, cx),
        Some(first.clone()),
        "Home goes to the first item"
    );
    assert!(gpui_focused(window, cx, first));
    assert_eq!(depth(window, &view, cx), 1, "the menu stays open");
}

#[gpui::test]
fn tab_closes_the_menu_and_restores_focus(cx: &mut TestAppContext) {
    let (window, view) = open_on_card(cx);
    keys(window, cx, "shift-f10");
    assert_eq!(depth(window, &view, cx), 1);

    keys(window, cx, "tab");
    assert_menu_closed_on(window, &view, cx, "base.card");
    assert!(selected(&view, cx).is_empty(), "closing chooses nothing");
}

#[gpui::test]
fn escape_closes_the_menu_and_restores_focus(cx: &mut TestAppContext) {
    let (window, view) = open_on_card(cx);
    keys(window, cx, "shift-f10");
    assert_eq!(depth(window, &view, cx), 1);

    keys(window, cx, "escape");
    assert_menu_closed_on(window, &view, cx, "base.card");
    assert!(selected(&view, cx).is_empty(), "closing chooses nothing");
    assert_eq!(
        view.read_with(cx, |shell, _| shell.escaped.get()),
        0,
        "the Escape was consumed by the menu"
    );
}

#[gpui::test]
fn a_right_click_opens_the_menu_at_the_pointer(cx: &mut TestAppContext) {
    let (window, view) = open(cx, HarnessOpts::default());
    let card = rect_of(&view, cx, "base.card").expect("base.card registered");
    let pointer = center(card);

    let mut visual = visual(window, cx);
    visual.simulate_mouse_down(pointer, MouseButton::Right, Modifiers::none());
    cx.run_until_parked();

    assert_eq!(depth(window, &view, cx), 1, "the menu is open");
    let prefix = menu_prefix(&view, cx);
    let first = item_id(&prefix, "first");
    let rect = rect_of(&view, cx, first).expect("the first item registered a rect");
    let (x, y) = (f32::from(pointer.x), f32::from(pointer.y));
    assert!(
        rect.x >= x - 1.0 && rect.x <= x + 32.0,
        "the menu starts at the pointer's x: item {rect:?}, pointer ({x}, {y})"
    );
    assert!(
        rect.y >= y - 1.0 && rect.y <= y + 32.0,
        "the menu starts just below the pointer: item {rect:?}, pointer ({x}, {y})"
    );
}

#[gpui::test]
fn a_press_outside_closes_the_menu_and_focuses_the_clicked_control(cx: &mut TestAppContext) {
    let (window, view) = open_on_card(cx);
    keys(window, cx, "shift-f10");
    assert_eq!(depth(window, &view, cx), 1);

    let other = rect_of(&view, cx, "base.other").expect("base.other registered");
    let mut visual = visual(window, cx);
    visual.simulate_click(center(other), Modifiers::none());
    cx.run_until_parked();

    assert_menu_closed_on(window, &view, cx, "base.other");
    assert!(selected(&view, cx).is_empty(), "closing chooses nothing");
}

#[gpui::test]
fn a_menu_opened_in_the_bottom_right_corner_stays_inside_the_margin(cx: &mut TestAppContext) {
    let (window, view) = open_on_card(cx);
    update(&view, window, cx, |shell, _, cx| {
        let _ = shell.overlays.open_menu(
            AnchorTarget::Point {
                x: 1270.0,
                y: 790.0,
            },
            vec![
                MenuItem::action("first", "First"),
                MenuItem::action("second", "Second"),
                MenuItem::action("third", "Third"),
            ],
            |_, _, _| {},
            cx,
        );
    });
    assert_eq!(depth(window, &view, cx), 1, "the menu is open");

    let prefix = menu_prefix(&view, cx);
    for name in ["first", "second", "third"] {
        let id = item_id(&prefix, name);
        let rect = rect_of(&view, cx, id.clone()).unwrap_or_else(|| panic!("{id} has a rect"));
        assert!(
            rect.x >= MARGIN
                && rect.y >= MARGIN
                && rect.x + rect.width <= 1280.0 - MARGIN
                && rect.y + rect.height <= 800.0 - MARGIN,
            "{id} lies inside (8, 8)-(1272, 792): {rect:?}"
        );
    }
}

#[gpui::test]
fn opening_a_second_menu_replaces_the_first(cx: &mut TestAppContext) {
    let (window, view) = open_on_card(cx);
    keys(window, cx, "shift-f10");
    assert_eq!(depth(window, &view, cx), 1);
    let first_prefix = menu_prefix(&view, cx);

    update(&view, window, cx, |shell, _, cx| {
        let _ = shell.overlays.open_menu(
            AnchorTarget::Point { x: 600.0, y: 300.0 },
            vec![MenuItem::action("only", "Only")],
            |_, _, _| {},
            cx,
        );
    });
    assert_eq!(
        depth(window, &view, cx),
        1,
        "the second menu replaced the first"
    );
    let second_prefix = menu_prefix(&view, cx);
    assert_ne!(first_prefix, second_prefix, "it is a new overlay");
    let only = item_id(&second_prefix, "only");
    assert_eq!(focused(&view, cx), Some(only));
    assert!(
        rect_of(&view, cx, item_id(&first_prefix, "first")).is_none(),
        "the first menu's items are gone"
    );

    keys(window, cx, "escape");
    assert_menu_closed_on(window, &view, cx, "base.card");
}

#[gpui::test]
fn nested_context_menus_only_open_the_inner_menu(cx: &mut TestAppContext) {
    let (window, view) = open(
        cx,
        HarnessOpts {
            nested_menus: true,
            ..HarnessOpts::default()
        },
    );
    keys(window, cx, "tab tab tab shift-f10 enter");
    assert_eq!(selected(&view, cx), ["first"]);

    let at = center(rect_of(&view, cx, "base.card").unwrap());
    let mut visual = visual(window, cx);
    visual.simulate_event(gpui::MouseDownEvent {
        button: MouseButton::Right,
        position: at,
        modifiers: Modifiers::none(),
        click_count: 1,
        first_mouse: false,
    });
    cx.run_until_parked();
    keys(window, cx, "enter");
    assert_eq!(selected(&view, cx), ["first", "first"]);
}

#[gpui::test]
fn a_tall_menu_stays_inside_a_small_window_and_scrolls_the_focused_row_into_view(
    cx: &mut TestAppContext,
) {
    let (window, view) = open(
        cx,
        HarnessOpts {
            focus_first: true,
            window_size: Some((240., 190.)),
            ..HarnessOpts::default()
        },
    );
    let id = update(&view, window, cx, |shell, _, cx| {
        shell
            .overlays
            .open_menu(
                AnchorTarget::Point { x: 235., y: 185. },
                (0..32)
                    .map(|i| MenuItem::action(format!("item{i}"), format!("Item {i}")))
                    .collect(),
                |_, _, _| {},
                cx,
            )
            .unwrap()
    });
    let prefix = menu_prefix(&view, cx);
    let last = item_id(&prefix, "item31");
    let bounds = |cx: &mut TestAppContext| {
        window
            .update(cx, |shell, _, cx| shell.overlays.menu_bounds(id, cx))
            .unwrap()
    };
    let initial = bounds(cx);
    assert!(
        initial.left() >= px(MARGIN) && initial.right() <= px(240. - MARGIN),
        "{initial:?}"
    );
    assert!(
        initial.top() >= px(MARGIN) && initial.bottom() <= px(190. - MARGIN),
        "{initial:?}"
    );
    assert!(px(rect_of(&view, cx, last.clone()).unwrap().bottom()) > initial.bottom());
    keys(window, cx, "end");
    let rect = rect_of(&view, cx, last.clone()).unwrap();
    let scrolled = bounds(cx);
    assert!(gpui_focused(window, cx, last));
    assert!(
        px(rect.y) >= scrolled.top() && px(rect.bottom()) <= scrolled.bottom(),
        "{rect:?} in {scrolled:?}"
    );

    keys(window, cx, "home");
    let first = item_id(&prefix, "item0");
    let rect = rect_of(&view, cx, first.clone()).unwrap();
    assert!(gpui_focused(window, cx, first));
    assert!(
        px(rect.y) >= scrolled.top() && px(rect.bottom()) <= scrolled.bottom(),
        "{rect:?} in {scrolled:?}"
    );
}

#[gpui::test]
fn oversized_menu_requests_leave_the_open_menu_intact(cx: &mut TestAppContext) {
    let (window, view) = open_on_card(cx);
    keys(window, cx, "shift-f10");
    let first = focused(&view, cx).unwrap();
    update(&view, window, cx, |shell, _, cx| {
        let result = shell.overlays.open_menu(
            AnchorTarget::Point { x: 0., y: 0. },
            vec![MenuItem::action("item", "Item"); crate::overlay::MAX_MENU_ITEMS + 1],
            |_, _, _| {},
            cx,
        );
        assert_eq!(result, None);
        assert_eq!(shell.overlays.depth(cx), 1);
    });
    assert!(gpui_focused(window, cx, first));
}

#[gpui::test]
fn a_menu_reports_its_close_reason_and_id_once(cx: &mut TestAppContext) {
    use crate::overlay::DismissReason;
    use std::{cell::RefCell, rc::Rc};

    let (window, view) = open_on_card(cx);
    let closed = Rc::new(RefCell::new(Vec::new()));
    let opener = view.downgrade();
    let record = closed.clone();
    let id = update(&view, window, cx, |shell, _, cx| {
        shell.overlays.on_menu_closed(
            move |id, reason, window, cx| {
                opener
                    .update(cx, |shell, cx| {
                        assert!(shell
                            .focus
                            .handle(&"base.card".into(), cx)
                            .is_focused(window));
                    })
                    .unwrap();
                record.borrow_mut().push((id, reason));
            },
            cx,
        );
        shell
            .overlays
            .open_menu(
                AnchorTarget::Point { x: 100., y: 100. },
                vec![MenuItem::action("item", "Item")],
                |_, _, _| {},
                cx,
            )
            .unwrap()
    });
    keys(window, cx, "escape");
    update(&view, window, cx, |shell, _, cx| {
        shell.overlays.close(id, cx);
    });
    assert_eq!(*closed.borrow(), [(id, DismissReason::Escape)]);
}

//! Keyboard-opened Library menu placement (YAN-2800): Shift+F10 opens the menu next to the
//! focused card or row, on a tall window with several cards, in the grid and in the list.

use crosshook_view_model::library::LibraryViewMode;
use crosshook_widgets::overlay::MENU_SURFACE;

use super::*;

/// The window size the bug was found at (YAN-2723, Hyprland).
const WINDOW: (f32, f32) = (2688.0, 1620.0);
/// How far below the anchor the menu may start: the overlay gap plus pixel snapping.
const SLACK: f32 = 12.0;

fn six_cards() -> Backend {
    Backend {
        cards: [
            "Alpha Quest",
            "Beta Racer",
            "Delta Ops",
            "Echo Drift",
            "Foxtrot",
            "Gamma",
        ]
        .iter()
        .enumerate()
        .map(|(i, game)| card(&format!("p{i}"), game, ""))
        .collect(),
        ..Backend::default()
    }
}

#[gpui::test]
fn keyboard_menu_opens_at_the_focused_card_on_a_tall_window(cx: &mut TestAppContext) {
    let (view, cx, _harness) = open(cx, six_cards(), true);
    cx.simulate_resize(size(px(WINDOW.0), px(WINDOW.1)));
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();

    for (mode, container, keys, index) in [
        (
            LibraryViewMode::Grid,
            super::super::grid::GRID_ID,
            "home right right right",
            3,
        ),
        (
            LibraryViewMode::List,
            super::super::list::LIST_ID,
            "home down down",
            2,
        ),
    ] {
        send(&view, cx, LibraryIntent::SetViewMode(mode));
        focus(&view, cx, container);
        cx.simulate_keystrokes(keys);
        cx.run_until_parked();
        let selected = screen(&view, cx).read_with(cx, |s, _| s.vm.selected_index());
        assert_eq!(
            selected,
            Some(index),
            "{mode:?}: the cursor is on card {index}"
        );
        let item = cx
            .debug_bounds(super::super::states::CURSOR_CARD)
            .unwrap_or_else(|| panic!("{mode:?}: card {index} is drawn"));

        cx.simulate_keystrokes("shift-f10");
        cx.run_until_parked();
        let menu = cx
            .debug_bounds(MENU_SURFACE)
            .unwrap_or_else(|| panic!("{mode:?}: the menu is drawn"));
        let (menu_x, menu_y) = (f32::from(menu.origin.x), f32::from(menu.origin.y));
        let item_left = f32::from(item.origin.x);
        let item_right = item_left + f32::from(item.size.width);
        let item_top = f32::from(item.origin.y);
        let item_bottom = item_top + f32::from(item.size.height);
        assert!(
            (item_left - SLACK..=item_right).contains(&menu_x),
            "{mode:?}: menu at x {menu_x} is not over card {index} ({item:?})"
        );
        assert!(
            (item_top..=item_bottom + SLACK).contains(&menu_y),
            "{mode:?}: menu at y {menu_y} is not at card {index} ({item:?})"
        );

        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
    }
}

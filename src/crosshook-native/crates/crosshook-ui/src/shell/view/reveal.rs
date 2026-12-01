//! Keeps keyboard focus visible: when focus moves to a control inside one of the shell's scroll
//! containers (the sidebar's sections, the page body), the container scrolls just enough to
//! show it. A focus that does not change never scrolls, so the wheel stays in the user's hands.

use crosshook_widgets::focus::{FocusId, Rect};
use gpui::{point, px, ScrollHandle};

use super::chrome::nav_id;
use super::OPEN_CLASSIC_ID;
use crate::shell::route::{Route, SidebarSection};

/// The shell's scroll containers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Scroller {
    Sidebar,
    Page,
}

/// The container `id` scrolls in, if any. The sidebar footer (Settings and the collapse toggle)
/// and the header never scroll.
pub(super) fn scroller_for(id: &FocusId) -> Option<Scroller> {
    let id = id.as_str();
    if id == OPEN_CLASSIC_ID {
        return Some(Scroller::Page);
    }
    Route::ALL
        .into_iter()
        .filter(|route| route.info().section != SidebarSection::Footer)
        .any(|route| nav_id(route) == id)
        .then_some(Scroller::Sidebar)
}

/// The vertical offset change that brings `item` fully into a viewport spanning
/// `top..bottom`, or `0` when it is already visible. An item taller than the viewport is
/// aligned to the top.
pub(super) fn reveal_delta(item: Rect, top: f32, bottom: f32) -> f32 {
    let (item_top, item_bottom) = (item.y, item.y + item.height);
    if item_top < top || item.height > bottom - top {
        top - item_top
    } else if item_bottom > bottom {
        bottom - item_bottom
    } else {
        0.0
    }
}

/// Scrolls `handle` so `item` (window coordinates from the last frame) is visible. Returns
/// whether the offset changed.
pub(super) fn reveal(handle: &ScrollHandle, item: Rect) -> bool {
    let bounds = handle.bounds();
    let top = f32::from(bounds.origin.y);
    let delta = reveal_delta(item, top, top + f32::from(bounds.size.height));
    if delta == 0.0 {
        return false;
    }
    let offset = handle.offset();
    let max = f32::from(handle.max_offset().y);
    let y = (f32::from(offset.y) + delta).clamp(-max, 0.0);
    if y == f32::from(offset.y) {
        return false;
    }
    handle.set_offset(point(offset.x, px(y)));
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(y: f32, height: f32) -> Rect {
        Rect::new(0.0, y, 100.0, height)
    }

    #[test]
    fn a_visible_item_does_not_scroll() {
        assert_eq!(reveal_delta(item(50.0, 40.0), 0.0, 400.0), 0.0);
    }

    #[test]
    fn an_item_below_scrolls_up_just_enough() {
        assert_eq!(reveal_delta(item(380.0, 40.0), 0.0, 400.0), -20.0);
    }

    #[test]
    fn an_item_above_or_taller_than_the_viewport_aligns_to_the_top() {
        assert_eq!(reveal_delta(item(-30.0, 40.0), 0.0, 400.0), 30.0);
        assert_eq!(reveal_delta(item(100.0, 500.0), 0.0, 400.0), -100.0);
    }

    #[test]
    fn only_scrolling_controls_have_a_scroller() {
        assert_eq!(
            scroller_for(&FocusId::from(OPEN_CLASSIC_ID)),
            Some(Scroller::Page)
        );
        assert_eq!(
            scroller_for(&FocusId::from(nav_id(Route::Discover))),
            Some(Scroller::Sidebar)
        );
        assert_eq!(scroller_for(&FocusId::from(nav_id(Route::Settings))), None);
        assert_eq!(scroller_for(&FocusId::from("header.back")), None);
    }
}

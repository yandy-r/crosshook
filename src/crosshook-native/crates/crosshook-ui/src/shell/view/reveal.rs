//! Explicit membership of the shell's scroll containers. Fixed sidebar footer controls and the
//! header are deliberately absent: their window bounds can overlap a scroller's content without
//! being descendants of it.

use crosshook_widgets::focus::FocusId;

use super::chrome::{nav_id, CURRENTLY_PLAYING_ID, FAVORITES_ID};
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
    if id == FAVORITES_ID || id == CURRENTLY_PLAYING_ID {
        return Some(Scroller::Sidebar);
    }
    Route::ALL
        .into_iter()
        .filter(|route| route.info().section != SidebarSection::Footer)
        .any(|route| nav_id(route) == id)
        .then_some(Scroller::Sidebar)
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(
            scroller_for(&FocusId::from(FAVORITES_ID)),
            Some(Scroller::Sidebar)
        );
        assert_eq!(
            scroller_for(&FocusId::from(CURRENTLY_PLAYING_ID)),
            Some(Scroller::Sidebar)
        );
        assert_eq!(scroller_for(&FocusId::from(nav_id(Route::Settings))), None);
        assert_eq!(scroller_for(&FocusId::from("header.back")), None);
    }
}

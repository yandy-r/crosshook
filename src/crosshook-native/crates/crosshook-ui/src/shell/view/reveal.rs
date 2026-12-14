//! Explicit membership of the shell's sidebar scroll container. Fixed sidebar footer controls and
//! the header are deliberately absent: their window bounds can overlap the scroller's content
//! without being descendants of it.

use crosshook_widgets::focus::FocusId;

use super::chrome::{nav_id, CURRENTLY_PLAYING_ID, FAVORITES_ID};
use crate::shell::route::{Route, SidebarSection};

/// Whether `id` scrolls in the sidebar. The sidebar footer (Settings and the collapse toggle)
/// and the header never scroll.
pub(super) fn scrolls_in_sidebar(id: &FocusId) -> bool {
    let id = id.as_str();
    if id == FAVORITES_ID || id == CURRENTLY_PLAYING_ID {
        return true;
    }
    Route::ALL
        .into_iter()
        .filter(|route| route.info().section != SidebarSection::Footer)
        .any(|route| nav_id(route) == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_scrolling_sidebar_controls_are_members() {
        assert!(scrolls_in_sidebar(&FocusId::from(nav_id(Route::Discover))));
        assert!(scrolls_in_sidebar(&FocusId::from(FAVORITES_ID)));
        assert!(scrolls_in_sidebar(&FocusId::from(CURRENTLY_PLAYING_ID)));
        assert!(!scrolls_in_sidebar(&FocusId::from(nav_id(Route::Settings))));
        assert!(!scrolls_in_sidebar(&FocusId::from("header.back")));
    }
}

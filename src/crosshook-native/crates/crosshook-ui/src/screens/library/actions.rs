//! The Library's own key bindings, active while its grid or list has focus.

use gpui::{actions, App, KeyBinding};

actions!(
    crosshook_library,
    [
        /// F on a focused card: toggle its favorite (Classic reaches the heart with Tab).
        ToggleFavoriteAtCursor,
    ]
);

/// Key context of the element around the Library grid or list.
pub const LIBRARY_CONTEXT: &str = "CrosshookLibrary";

/// Binds the Library keys. Call once per app.
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new(
        "f",
        ToggleFavoriteAtCursor,
        Some(LIBRARY_CONTEXT),
    )]);
}

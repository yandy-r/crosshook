//! Actions and key bindings of the virtual widgets.

use gpui::{actions, App, KeyBinding};

actions!(
    crosshook_virtual,
    [
        CursorUp,
        CursorDown,
        /// Left: the previous card in a grid row.
        CursorLeft,
        /// Right: the next card in a grid row.
        CursorRight,
        CursorPageUp,
        CursorPageDown,
        /// Home: the first item.
        CursorFirst,
        /// End: the last item.
        CursorLast,
        /// Enter or Space on the cursor item.
        ActivateItem,
        /// Ctrl+C in a log view: copy the selected lines.
        CopyLines,
        /// Ctrl+A in a log view: select every shown line.
        SelectAllLines,
    ]
);

/// Key context of a focused [`super::VirtualList`]. Its bindings sit below the focus layer's
/// `CrosshookFocus` context, so they win while the list has focus; a move off the list's edge
/// propagates to the layer.
pub const LIST_CONTEXT: &str = "CrosshookVirtualList";

/// Key context of a focused [`super::LogView`] (copy and select all).
pub const LOG_CONTEXT: &str = "CrosshookLogView";

/// Binds the list, grid, table and log keys. Call once per app, after
/// [`crate::focus::bind_keys`].
pub fn bind_keys(cx: &mut App) {
    let list = Some(LIST_CONTEXT);
    let log = Some(LOG_CONTEXT);
    cx.bind_keys([
        KeyBinding::new("up", CursorUp, list),
        KeyBinding::new("down", CursorDown, list),
        KeyBinding::new("left", CursorLeft, list),
        KeyBinding::new("right", CursorRight, list),
        KeyBinding::new("pageup", CursorPageUp, list),
        KeyBinding::new("pagedown", CursorPageDown, list),
        KeyBinding::new("home", CursorFirst, list),
        KeyBinding::new("end", CursorLast, list),
        KeyBinding::new("enter", ActivateItem, list),
        KeyBinding::new("space", ActivateItem, list),
        KeyBinding::new("ctrl-c", CopyLines, log),
        KeyBinding::new("ctrl-a", SelectAllLines, log),
    ]);
}

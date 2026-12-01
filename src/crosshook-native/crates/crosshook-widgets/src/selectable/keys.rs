//! Actions and key bindings of [`super::SelectableText`].

use gpui::{actions, App, KeyBinding};

actions!(
    crosshook_selectable,
    [
        /// Shift+Left: extend the selection one character back.
        SelectLeft,
        /// Shift+Right: extend the selection one character forward.
        SelectRight,
        /// Shift+Up: extend the selection one line up.
        SelectUp,
        /// Shift+Down: extend the selection one line down.
        SelectDown,
        /// Shift+Home: extend the selection to the start.
        SelectToStart,
        /// Shift+End: extend the selection to the end.
        SelectToEnd,
        /// Ctrl+A: select all the text.
        SelectAllText,
        /// Ctrl+C: copy the selection.
        CopySelection,
    ]
);

/// Key context of a focused [`super::SelectableText`]. It sits below the focus layer's context,
/// so these bindings win while the text has focus; plain arrows still move focus.
pub const SELECTABLE_CONTEXT: &str = "CrosshookSelectableText";

/// Binds the selection keys. Call once per app, after [`crate::focus::bind_keys`].
pub fn bind_keys(cx: &mut App) {
    let context = Some(SELECTABLE_CONTEXT);
    cx.bind_keys([
        KeyBinding::new("shift-left", SelectLeft, context),
        KeyBinding::new("shift-right", SelectRight, context),
        KeyBinding::new("shift-up", SelectUp, context),
        KeyBinding::new("shift-down", SelectDown, context),
        KeyBinding::new("shift-home", SelectToStart, context),
        KeyBinding::new("shift-end", SelectToEnd, context),
        KeyBinding::new("ctrl-a", SelectAllText, context),
        KeyBinding::new("ctrl-c", CopySelection, context),
    ]);
}

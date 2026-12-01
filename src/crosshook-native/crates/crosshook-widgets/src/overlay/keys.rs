//! Overlay actions, key contexts and key bindings.

use gpui::{actions, App, KeyBinding};

actions!(
    crosshook_overlay,
    [
        /// Escape: closes the top overlay. The handler propagates when the stack is empty.
        DismissOverlay,
        /// The gamepad's B button, sent through the controller bridge's `dispatch_action`: the
        /// same handler as [`DismissOverlay`], reported as a back dismissal.
        DismissOverlayBack,
        /// Shift+F10 or the Menu key on a focused wrapper: opens its context menu.
        OpenContextMenu,
        /// Tab or Shift+Tab inside a menu: closes it and restores focus (WAI-ARIA APG).
        CloseMenu,
    ]
);

/// Key context of the root element the overlay host installs. Escape is bound here.
pub const OVERLAY_CONTEXT: &str = "CrosshookOverlay";

/// Key context of a wrapper that owns a context menu. Shift+F10 and the Menu key are bound here.
pub const CONTEXT_MENU_CONTEXT: &str = "CrosshookContextMenu";

/// Key context of an open menu surface. Tab and Shift+Tab are bound here, so they close the menu
/// instead of moving focus.
pub const MENU_CONTEXT: &str = "CrosshookMenu";

/// Binds the overlay keys: Escape, Shift+F10 and Menu, and Tab and Shift+Tab inside a menu. Call
/// once per app, next to [`crate::focus::bind_keys`].
pub fn bind_keys(cx: &mut App) {
    let overlay = Some(OVERLAY_CONTEXT);
    let wrapper = Some(CONTEXT_MENU_CONTEXT);
    let menu = Some(MENU_CONTEXT);
    cx.bind_keys([
        KeyBinding::new("escape", DismissOverlay, overlay),
        KeyBinding::new("shift-f10", OpenContextMenu, wrapper),
        KeyBinding::new("menu", OpenContextMenu, wrapper),
        KeyBinding::new("tab", CloseMenu, menu),
        KeyBinding::new("shift-tab", CloseMenu, menu),
    ]);
}

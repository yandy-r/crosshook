//! The shell's actions and key bindings.
//!
//! The gamepad's B button is the overlay layer's
//! [`crosshook_widgets::overlay::DismissOverlayBack`] (sent by the controller bridge, M1-23): the
//! overlay host consumes it while an overlay is open, and the shell handles it otherwise
//! (back to the content zone, then history back). The controller's LT and RT are
//! [`PreviousRoute`] and [`NextRoute`]; neither has a keyboard binding.

use gpui::{actions, App, KeyBinding};

actions!(
    crosshook_shell,
    [
        /// Alt+Left, mouse button 4, the header back button: the previous route.
        NavigateBack,
        /// Alt+Right, mouse button 5, the header forward button: the next route.
        NavigateForward,
        /// Moves focus to the page's main control: what the "Skip to main content" link (the
        /// first Tab stop, YAN-813) and gamepad B outside the content zone do.
        SkipToContent,
        /// A content link asks the shell to open Settings.
        OpenSettings,
        /// Collapses or expands the sidebar (persisted).
        ToggleSidebar,
        /// LT: the previous route in `Route::ALL` order, wrapping. Controller only.
        PreviousRoute,
        /// RT: the next route in `Route::ALL` order, wrapping. Controller only.
        NextRoute,
        OpenCommandPalette,
        RenameActiveProfile,
    ]
);

#[derive(Clone, Copy, PartialEq, Eq, gpui::Action)]
#[action(namespace = crosshook_shell, no_json)]
pub(super) enum PaletteMove {
    Up,
    Down,
    First,
    Last,
}

impl NavigateBack {
    /// Label for the header control and command palette.
    pub const LABEL: &str = "Go back";
}

impl NavigateForward {
    /// Label for the header control and command palette.
    pub const LABEL: &str = "Go forward";
}

/// Key context of the shell's root element.
pub const SHELL_CONTEXT: &str = "CrosshookShell";

/// Binds the shell keys. Call once per app, with the focus layer's [`crosshook_widgets::focus::bind_keys`].
pub fn bind_keys(cx: &mut App) {
    let shell = Some(SHELL_CONTEXT);
    // Match at the Kit input's depth as well as on a focused result row.
    let palette = Some("(CommandPalette > (Input || CrosshookFocusable)) || CommandPalette");
    cx.bind_keys([
        KeyBinding::new("alt-left", NavigateBack, shell),
        KeyBinding::new("alt-right", NavigateForward, shell),
        KeyBinding::new("ctrl-k", OpenCommandPalette, shell),
        KeyBinding::new("cmd-k", OpenCommandPalette, shell),
        KeyBinding::new("f2", RenameActiveProfile, shell),
        KeyBinding::new("up", PaletteMove::Up, palette),
        KeyBinding::new("down", PaletteMove::Down, palette),
        KeyBinding::new("home", PaletteMove::First, palette),
        KeyBinding::new("end", PaletteMove::Last, palette),
    ]);
}

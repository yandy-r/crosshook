//! The shell's actions and key bindings.

use gpui::{actions, App, KeyBinding};

actions!(
    crosshook_shell,
    [
        /// Alt+Left, mouse button 4, the header back button: the previous route.
        NavigateBack,
        /// Alt+Right, mouse button 5, the header forward button: the next route.
        NavigateForward,
        /// The gamepad B button, dispatched by the gamepad layer (M1-23). With an overlay open it
        /// closes the overlay; outside the content zone it returns focus to the content; at the
        /// content root it goes back.
        GamepadBack,
        /// Moves focus to the page's main control (replaces Classic's skip link; M1-41 adds the
        /// visible first Tab stop).
        SkipToContent,
        /// Collapses or expands the sidebar (persisted).
        ToggleSidebar,
    ]
);

/// Key context of the shell's root element.
pub const SHELL_CONTEXT: &str = "CrosshookShell";

/// Binds the shell keys. Call once per app, with the focus layer's [`crosshook_widgets::focus::bind_keys`].
pub fn bind_keys(cx: &mut App) {
    let shell = Some(SHELL_CONTEXT);
    cx.bind_keys([
        KeyBinding::new("alt-left", NavigateBack, shell),
        KeyBinding::new("alt-right", NavigateForward, shell),
    ]);
}

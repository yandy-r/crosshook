//! [`MultilineField`]: a multi-line text field with a label, help text, error and max length.
//!
//! Built on GPUI Kit's `Textarea` (text, caret, selection, undo, clipboard, IME composition and
//! the platform text-input protocol the Steam on-screen keyboard types through), framed by the
//! theme's input box and [`crate::form::Field`], and registered with the focus layer like every
//! other control. Data flow is that of the form primitives (see [`crate::form`]): the value lives
//! in the screen's form, is passed in every frame, and comes back through
//! [`MultilineField::on_change`].
//!
//! # Keys
//!
//! Call [`bind_keys`] once at startup, after `gpui_component::init` and
//! [`crate::focus::bind_keys`]. Inside the field:
//!
//! - Tab and Shift+Tab leave it, forward and backward (GPUI Kit would indent instead);
//! - Ctrl+Tab inserts a literal tab only with [`MultilineField::allow_tab`], and otherwise does
//!   nothing;
//! - Enter inserts a newline; the arrows, Home/End, selection, undo and the clipboard keys are
//!   GPUI Kit's. Up and Down move the caret between lines, so the D-pad leaves the field with
//!   Tab, not with Up and Down.

mod clip;
mod field;
mod state;

#[cfg(test)]
mod tests;

pub use field::MultilineField;
pub use state::MultilineState;

use gpui::{actions, App, KeyBinding};

use crate::focus::layer::{FocusNext, FocusPrev};

actions!(
    crosshook_multiline,
    [
        /// Ctrl+Tab in a [`MultilineField`]: a literal tab, where allowed.
        InsertTab,
    ]
);

/// Key context of the box around a [`MultilineField`]'s textarea.
pub const KEY_CONTEXT: &str = "CrosshookMultiline";

/// GPUI Kit's key context for its text inputs.
const KIT_INPUT_CONTEXT: &str = "Input";

/// The rows a [`MultilineField`] shows unless [`MultilineField::rows`] says otherwise.
pub const DEFAULT_ROWS: usize = 4;

/// Binds the field's keys (see the [module docs](self)). Call once per app, after
/// `gpui_component::init` and [`crate::focus::bind_keys`]: these bindings sit at the same depth
/// as GPUI Kit's `Input` ones and win only because they are bound later.
pub fn bind_keys(cx: &mut App) {
    let inside = format!("{KEY_CONTEXT} > {KIT_INPUT_CONTEXT}");
    let inside = Some(inside.as_str());
    cx.bind_keys([
        KeyBinding::new("tab", FocusNext, inside),
        KeyBinding::new("shift-tab", FocusPrev, inside),
        KeyBinding::new("ctrl-tab", InsertTab, inside),
    ]);
}

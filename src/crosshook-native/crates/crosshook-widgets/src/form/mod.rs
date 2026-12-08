//! Form primitives: [`Select`], [`Combobox`], [`NumberInput`], [`TabStrip`], [`KeyValueTable`],
//! [`SecretInput`], [`TextInput`] (with [`Suggestions`]), [`Checkbox`], the catalog
//! [`OptionGroup`], the [`Field`] wrapper and the [`AutosaveChip`].
//!
//! # Data flow
//!
//! The primitives hold no form data. A screen keeps its values in a
//! [`crosshook_view_model::Form`], passes the current value into each primitive every frame, and
//! turns the primitive's `on_change` callback into [`crosshook_view_model::Form::edit`]. Field
//! errors come from `Form::apply_errors` (a backend `Validation { field }` error) or from
//! `FormModel::validate` after a failed submit; [`FieldStatus::of`] reads them for one field and
//! [`Field`] shows them under the control.
//!
//! The only state a primitive keeps is ephemeral UI state: whether a list is open, the
//! highlighted option, the text being typed. Primitives that need it take a small gpui entity
//! (`SelectState`, `ComboboxState`, ...) that the screen creates once with `cx.new` and keeps;
//! the rest are stateless builders. Text editing (IME, selection, masking) uses GPUI Kit's
//! `InputState`.
//!
//! # Focus and keys
//!
//! Every primitive is built with the M1-15 focus layer ([`crate::focus::Focusable`]): it is a Tab
//! stop, draws the focus ring and carries an accessible role and label. Call [`bind_keys`] once
//! at startup, after [`crate::focus::bind_keys`]. Its bindings sit in deeper key contexts than
//! the focus layer's, so they win while their control is focused:
//!
//! - an open [`Select`] or [`Combobox`] list takes Up, Down, Home, End and Escape;
//! - a [`TabStrip`] takes the arrows along its orientation, plus Home and End;
//! - a [`NumberInput`] steps with Up and Down (and the wheel); in controller mode Left and Right
//!   (the D-pad) step instead, and Up and Down move focus like on any other control;
//! - a [`TextInput`] with [`Suggestions`] (GPUI Kit's own `<input list>` popup) opens its rows
//!   with Down while they are closed, moves the highlight with Up and Down, accepts with Enter or
//!   a click and closes with Escape while a row is highlighted; otherwise the keys stay the
//!   input's.
//!
//! In controller mode ([`crate::theme::ThemeOptions::controller_mode`]) select lists open as a
//! full-height list.
//!
//! Secrets: [`SecretInput`] reports a [`crosshook_view_model::Secret`], whose `Debug` is redacted,
//! and nothing in this module logs.

mod autosave;
mod checkbox;
mod combobox;
mod field;
#[cfg(any(test, feature = "gallery"))]
pub mod gallery;
mod key_value;
mod number;
mod option_group;
mod secret_input;
mod select;
mod status;
mod suggestions;
mod tabs;
mod text_input;

#[cfg(test)]
pub(crate) mod tests;

pub use autosave::{AutosaveChip, AutosaveStatus};
pub use checkbox::{check_mark, Checkbox};
pub use combobox::{Combobox, ComboboxState};
pub use field::Field;
pub use key_value::{
    row_errors, CellErrors, KeyValueBlur, KeyValueCell, KeyValueRow, KeyValueTable,
    KeyValueTableState, RowError,
};
pub use number::{NumberInput, NumberInputState, NumberSpec};
pub use option_group::{OptionGroup, OptionPill, OptionRow};
pub use secret_input::{SecretInput, SecretInputState};
pub use select::{filter_options, type_ahead_match, Select, SelectOption, SelectState};
pub use status::FieldStatus;
pub use suggestions::Suggestions;
pub use tabs::{Orientation, Tab, TabScroll, TabStrip};
pub use text_input::{TextInput, TextInputState};

use gpui::{App, Entity, Focusable as _, Window};
use gpui_component::input::InputState;

use crate::theme::Theme;

/// Binds the form primitives' keys (see the [module docs](self)). Call once per app, after
/// [`crate::focus::bind_keys`].
pub fn bind_keys(cx: &mut App) {
    select::bind_keys(cx);
    tabs::bind_keys(cx);
    number::bind_keys(cx);
}

/// The application's theme, or the default one when none is installed (tests, examples).
pub(crate) fn theme(cx: &App) -> Theme {
    cx.try_global::<Theme>().cloned().unwrap_or_default()
}

/// Makes a GPUI Kit input show `text`. A focused input (the user is typing in it) keeps its text
/// and caret when `text` is only an echo of the user's own edit, i.e. equals `known`, the value
/// the primitive last saw or reported; any other `text` is an outside change (a reset, a load)
/// and replaces the input's text even while it is focused.
pub(crate) fn show_text(
    input: &Entity<InputState>,
    text: &str,
    known: Option<&str>,
    window: &mut Window,
    cx: &mut App,
) {
    let state = input.read(cx);
    if state.value() == text {
        return;
    }
    if known == Some(text) && state.focus_handle(cx).is_focused(window) {
        return;
    }
    input.update(cx, |state, cx| state.set_value(text.to_owned(), window, cx));
}

//! Form primitives: [`Select`], [`Combobox`], [`NumberInput`], [`TabStrip`], [`KeyValueTable`],
//! [`SecretInput`], the [`Field`] wrapper and the [`AutosaveChip`].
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
//!   (the D-pad) step instead, and Up and Down move focus like on any other control.
//!
//! In controller mode ([`crate::theme::ThemeOptions::controller_mode`]) select lists open as a
//! full-height list.
//!
//! Secrets: [`SecretInput`] reports a [`crosshook_view_model::Secret`], whose `Debug` is redacted,
//! and nothing in this module logs.

mod autosave;
mod combobox;
mod field;
#[cfg(any(test, feature = "gallery"))]
pub mod gallery;
mod key_value;
mod number;
mod secret_input;
mod select;
mod status;
mod tabs;

#[cfg(test)]
mod tests;

pub use autosave::{AutosaveChip, AutosaveStatus};
pub use combobox::{Combobox, ComboboxState};
pub use field::Field;
pub use key_value::{row_errors, KeyValueRow, KeyValueTable, KeyValueTableState, RowError};
pub use number::{NumberInput, NumberInputState, NumberSpec};
pub use secret_input::{SecretInput, SecretInputState};
pub use select::{filter_options, type_ahead_match, Select, SelectOption, SelectState};
pub use status::FieldStatus;
pub use tabs::{Orientation, Tab, TabStrip};

use gpui::App;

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

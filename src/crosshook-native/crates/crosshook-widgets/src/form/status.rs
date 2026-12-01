//! [`FieldStatus`]: what one field of a [`Form`] shows.

use crosshook_view_model::{Form, FormModel};
use gpui::SharedString;

/// The validation state of one field, read from a [`Form`] each frame and handed to [`super::Field`]
/// (error text) and to the field's control (invalid border).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FieldStatus {
    /// The error to show, if any. Errors show only on touched fields: a failed submit touches
    /// every field, and a backend `Validation { field }` error touches its field.
    pub error: Option<SharedString>,
    /// Whether the value differs from the form's baseline.
    pub dirty: bool,
}

impl FieldStatus {
    /// The status of `field` in `form`.
    pub fn of<T: FormModel>(form: &Form<T>, field: T::Field) -> Self {
        let error = form
            .error(field)
            .filter(|_| form.is_touched(field))
            .map(|message| SharedString::from(message.to_owned()));
        Self {
            error,
            dirty: form.is_dirty(field),
        }
    }

    /// Whether the control should draw as invalid.
    pub fn invalid(&self) -> bool {
        self.error.is_some()
    }
}

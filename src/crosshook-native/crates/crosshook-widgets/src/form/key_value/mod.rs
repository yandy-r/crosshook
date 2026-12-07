//! [`KeyValueTable`]: an editable list of name/value rows (Classic's environment-variable table).

mod model;
pub(in crate::form) mod parts;
mod state;

use std::rc::Rc;

use gpui::{
    div, AnyElement, App, ElementId, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
};

pub use model::{row_errors, KeyValueBlur, KeyValueCell, KeyValueRow, RowError};
pub use state::KeyValueTableState;

use parts::{ghost_button, TextCell};
use state::{BlurFn, ChangeFn, PendingFocus};

use crate::focus::{A11y, FocusId, FocusLayer, Focusable, Role, Zone};
use crate::icons::Icon;
use crate::theme::styles::{self, IconSize, TextRole};
use crate::theme::{ColorToken, Theme};

/// The errors of one row as the screen validated it: the key cell's and the value cell's; `None`
/// means the cell is valid.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CellErrors {
    pub key: Option<SharedString>,
    pub value: Option<SharedString>,
}

impl CellErrors {
    /// The message shown under the row: the key cell's error, else the value cell's.
    pub(crate) fn message(&self) -> Option<SharedString> {
        self.key.clone().or_else(|| self.value.clone())
    }
}

/// An editable table of key/value rows: each row has a name input, a value input and a remove
/// button, and an add button closes the table.
///
/// The rows live in the screen's form: pass the current rows every frame and always turn
/// [`KeyValueTable::on_change`] (the full new list) into a form edit, or the next frame
/// resets the typed text. [`KeyValueTable::on_blur`] is the optional persistence hook on
/// top of that (save on blur, as Classic does), never a replacement for `on_change`. Each row shows one error message under it
/// (debug selector `kv-error:<id>:<row>`), and every cell with an error gets a danger border
/// (debug selector `kv-invalid:<id>:<row>.<cell>`). The errors are the table's own
/// [`row_errors`] unless the screen validates the rows itself and passes them with
/// [`KeyValueTable::cell_errors`].
///
/// Focus ids are stable per cell: `<id>.<row>.key`, `<id>.<row>.value`, `<id>.<row>.remove`
/// and `<id>.add`. Adding a row focuses its name input; removing one focuses the remove button
/// that takes its place (or the one above, or the add button).
///
/// By default an input's accessible name starts with its placeholder ("Name 2") and a remove
/// button is "Remove row 2". A screen that ports a Classic `<label>` sets its own with
/// [`KeyValueTable::key_label`], [`KeyValueTable::value_label`] and
/// [`KeyValueTable::remove_label`].
pub struct KeyValueTable {
    id: SharedString,
    state: Entity<KeyValueTableState>,
    rows: Vec<KeyValueRow>,
    label: SharedString,
    key_placeholder: SharedString,
    value_placeholder: SharedString,
    add_label: SharedString,
    /// Fixed accessible name of every name input, when the screen sets one.
    key_label: Option<SharedString>,
    /// Fixed accessible name of every value input, when the screen sets one.
    value_label: Option<SharedString>,
    /// Fixed accessible name of every remove button, when the screen sets one.
    remove_label: Option<SharedString>,
    /// Accessible description of every name and value input, when the screen sets one.
    description: Option<SharedString>,
    zone: Zone,
    disabled: bool,
    /// The screen's own validation, one entry per row in order (rows past the end are valid).
    cell_errors: Option<Vec<CellErrors>>,
    on_change: Option<ChangeFn>,
    on_blur: Option<BlurFn>,
}

impl KeyValueTable {
    /// A table with a stable `id` (the prefix of its focus ids) showing `rows`.
    pub fn new(
        id: impl Into<SharedString>,
        state: &Entity<KeyValueTableState>,
        rows: &[KeyValueRow],
    ) -> Self {
        Self {
            id: id.into(),
            state: state.clone(),
            rows: rows.to_vec(),
            label: "Variables".into(),
            key_placeholder: "Name".into(),
            value_placeholder: "Value".into(),
            add_label: "Add variable".into(),
            key_label: None,
            value_label: None,
            remove_label: None,
            description: None,
            zone: Zone::Content,
            disabled: false,
            cell_errors: None,
            on_change: None,
            on_blur: None,
        }
    }

    /// An accessible description of every name and value input (Classic's `aria-describedby`
    /// pointing at the table's help), spoken politely when one takes focus (see
    /// [`crate::a11y`]'s field descriptions). Fixed text, never a cell's value.
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// The table's accessible name.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = label.into();
        self
    }

    /// Placeholder of the name inputs, also the start of their accessible names ("Name 2").
    pub fn key_placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.key_placeholder = placeholder.into();
        self
    }

    /// Placeholder of the value inputs, also the start of their accessible names ("Value 2").
    pub fn value_placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.value_placeholder = placeholder.into();
        self
    }

    /// The add button's text.
    pub fn add_label(mut self, label: impl Into<SharedString>) -> Self {
        self.add_label = label.into();
        self
    }

    /// The accessible name of every name input (Classic's `<label>` for the column), instead
    /// of the placeholder followed by the row number.
    pub fn key_label(mut self, label: impl Into<SharedString>) -> Self {
        self.key_label = Some(label.into());
        self
    }

    /// The accessible name of every value input (Classic's `<label>` for the column).
    pub fn value_label(mut self, label: impl Into<SharedString>) -> Self {
        self.value_label = Some(label.into());
        self
    }

    /// The accessible name of every remove button (Classic's `aria-label`), instead of
    /// "Remove row N".
    pub fn remove_label(mut self, label: impl Into<SharedString>) -> Self {
        self.remove_label = Some(label.into());
        self
    }

    /// The focus zone of every control (default [`Zone::Content`]).
    pub fn zone(mut self, zone: Zone) -> Self {
        self.zone = zone;
        self
    }

    /// Draws every control disabled: nothing is focusable or editable.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Called with the full new row list after an edit, an add or a remove. Capture the screen
    /// weakly: the table's state keeps the callback.
    pub fn on_change(
        mut self,
        f: impl Fn(Vec<KeyValueRow>, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }

    /// Called when a key or value input loses focus, with the cell and the rows as they stand
    /// (its edit already reported through [`Self::on_change`]). Capture the screen weakly: the
    /// table's state keeps the callback.
    pub fn on_blur(mut self, f: impl Fn(KeyValueBlur, &mut Window, &mut App) + 'static) -> Self {
        self.on_blur = Some(Rc::new(f));
        self
    }

    /// Draws the screen's own validation instead of the table's [`row_errors`]: one entry per
    /// row, in order, each naming the key cell's error and the value cell's (`None` = valid).
    pub fn cell_errors(mut self, errors: Vec<CellErrors>) -> Self {
        self.cell_errors = Some(errors);
        self
    }

    /// The error drawn under each row, and which cells it marks invalid: the screen's
    /// ([`Self::cell_errors`]), else [`row_errors`], whose error always marks the name input.
    fn errors(&self) -> Vec<CellErrors> {
        match &self.cell_errors {
            // One entry per row: rows past the end are valid, extra entries ignored.
            Some(errors) => (0..self.rows.len())
                .map(|index| errors.get(index).cloned().unwrap_or_default())
                .collect(),
            None => row_errors(&self.rows)
                .into_iter()
                .map(|error| CellErrors {
                    key: error.map(|error| error.message().to_owned().into()),
                    value: None,
                })
                .collect(),
        }
    }

    /// Builds the table and registers its controls with `layer` for this frame.
    pub fn build(self, layer: &mut FocusLayer, window: &mut Window, cx: &mut App) -> AnyElement {
        let theme = super::theme(cx);
        let on_change = self.on_change.clone();
        let on_blur = self.on_blur.clone();
        let placeholders = [self.key_placeholder.clone(), self.value_placeholder.clone()];
        self.state.update(cx, |state, cx| {
            state.description = self.description.clone();
            state.sync(&self.rows, placeholders, on_change, on_blur, window, cx);
        });
        let rows: Vec<AnyElement> = self
            .errors()
            .into_iter()
            .enumerate()
            .map(|(index, errors)| self.row(index, errors, &theme, layer, window, cx))
            .collect();
        let add = self.add_button(&theme, layer, window, cx);
        self.apply_pending_focus(layer, window, cx);
        div()
            .id(ElementId::Name(self.id.clone()))
            .role(gpui::Role::Table)
            .aria_label(self.label.clone())
            .flex()
            .flex_col()
            .gap(theme.spacing(8.0))
            .children(rows)
            .child(div().flex().child(add))
            .into_any_element()
    }

    fn focus_id(&self, index: usize, cell: &str) -> FocusId {
        format!("{}.{index}.{cell}", self.id).into()
    }

    fn row(
        &self,
        index: usize,
        errors: CellErrors,
        theme: &Theme,
        layer: &mut FocusLayer,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let id = &self.id;
        let n = index + 1;
        let (key, value) = {
            let (key, value) = self.state.read(cx).inputs(index);
            (key.clone(), value.clone())
        };
        let key = TextCell {
            id: self.focus_id(index, "key"),
            input: &key,
            label: self
                .key_label
                .clone()
                .unwrap_or_else(|| format!("{} {n}", self.key_placeholder).into())
                .to_string(),
            suggestions: None,
            zone: self.zone,
            layer: 0,
            invalid: errors.key.is_some(),
            disabled: self.disabled,
            secret: false,
        }
        .build(theme, layer, window, cx);
        let value = TextCell {
            id: self.focus_id(index, "value"),
            input: &value,
            label: self
                .value_label
                .clone()
                .unwrap_or_else(|| format!("{} {n}", self.value_placeholder).into())
                .to_string(),
            suggestions: None,
            zone: self.zone,
            layer: 0,
            invalid: errors.value.is_some(),
            disabled: self.disabled,
            secret: false,
        }
        .build(theme, layer, window, cx);
        let remove = self.remove_button(index, theme, layer, window, cx);
        // The invalid selector is recorded only for a cell with an error, so a test can
        // ask whether the cell is marked invalid.
        let cell = |name: &str, invalid: bool, child: AnyElement| {
            let container = div()
                .id(ElementId::Name(format!("{id}.{index}.{name}-cell").into()))
                .role(gpui::Role::Cell)
                .flex_1();
            let container = if invalid {
                container.debug_selector(|| format!("kv-invalid:{id}:{index}.{name}"))
            } else {
                container
            };
            container.child(child)
        };
        let error = errors.message().map(|message| {
            styles::text(theme, TextRole::Caption)
                .apply(div())
                .id(ElementId::Name(format!("kv-error:{id}:{index}").into()))
                .text_color(theme.color(ColorToken::Danger))
                .role(gpui::Role::Alert)
                .debug_selector(|| format!("kv-error:{id}:{index}"))
                .child(message)
        });
        div()
            .id(ElementId::Name(format!("{id}.{index}.row").into()))
            .role(gpui::Role::Row)
            .flex()
            .flex_col()
            .gap(theme.spacing(4.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(theme.spacing(8.0))
                    .child(cell("key", errors.key.is_some(), key))
                    .child(cell("value", errors.value.is_some(), value))
                    .child(remove),
            )
            .children(error)
            .into_any_element()
    }

    fn remove_button(
        &self,
        index: usize,
        theme: &Theme,
        layer: &mut FocusLayer,
        window: &Window,
        cx: &mut App,
    ) -> AnyElement {
        let face = ghost_button(
            theme,
            ElementId::Name(format!("{}.{index}.remove-face", self.id).into()),
            !self.disabled,
            styles::icon(theme, Icon::X, IconSize::Sm, ColorToken::TextMuted),
        );
        let state = self.state.clone();
        let name = self
            .remove_label
            .clone()
            .unwrap_or_else(|| format!("Remove row {}", index + 1).into());
        Focusable::new(
            self.focus_id(index, "remove"),
            self.zone,
            A11y::new(Role::Button, name),
            face,
        )
        .disabled(self.disabled)
        .on_activate(move |window, cx| {
            let (rows, on_change) = state.update(cx, |state, _| state.remove_row(index));
            if let Some(on_change) = on_change {
                on_change(rows, window, cx);
            }
        })
        .build(layer, window, cx)
    }

    fn add_button(
        &self,
        theme: &Theme,
        layer: &mut FocusLayer,
        window: &Window,
        cx: &mut App,
    ) -> AnyElement {
        let face = ghost_button(
            theme,
            ElementId::Name(format!("{}.add-face", self.id).into()),
            !self.disabled,
            self.add_label.clone(),
        );
        let state = self.state.clone();
        Focusable::new(
            format!("{}.add", self.id),
            self.zone,
            A11y::new(Role::Button, self.add_label.to_string()),
            face,
        )
        .disabled(self.disabled)
        .on_activate(move |window, cx| {
            let (rows, on_change) = state.update(cx, |state, cx| state.add_row(window, cx));
            if let Some(on_change) = on_change {
                on_change(rows, window, cx);
            }
        })
        .build(layer, window, cx)
    }

    /// Focuses the control the last add or remove asked for, once this frame has drawn it (the
    /// focus layer only focuses controls of a drawn frame).
    fn apply_pending_focus(&self, layer: &mut FocusLayer, window: &mut Window, cx: &mut App) {
        let pending = self.state.update(cx, |state, _| state.take_pending_focus());
        let id = match pending {
            _ if self.disabled => return,
            Some(PendingFocus::Key(index)) if index < self.rows.len() => {
                self.focus_id(index, "key")
            }
            Some(PendingFocus::Remove(index)) if index < self.rows.len() => {
                self.focus_id(index, "remove")
            }
            Some(PendingFocus::Add) => format!("{}.add", self.id).into(),
            _ => return,
        };
        let handle = layer.handle(&id, cx);
        window.defer(cx, move |window, cx| {
            handle.focus(window, cx);
            window.refresh();
        });
    }
}

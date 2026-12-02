//! [`KeyValueTable`]: an editable list of name/value rows (Classic's environment-variable table).

mod model;
pub(in crate::form) mod parts;
mod state;

use std::rc::Rc;

use gpui::{
    div, AnyElement, App, ElementId, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
};

pub use model::{row_errors, KeyValueRow, RowError};
pub use state::KeyValueTableState;

use parts::{ghost_button, TextCell};
use state::{ChangeFn, PendingFocus};

use crate::focus::{A11y, FocusId, FocusLayer, Focusable, Role, Zone};
use crate::icons::Icon;
use crate::theme::styles::{self, IconSize, TextRole};
use crate::theme::{ColorToken, Theme};

/// An editable table of key/value rows: each row has a name input, a value input and a remove
/// button, and an add button closes the table.
///
/// The rows live in the screen's form: pass the current rows every frame and turn
/// [`KeyValueTable::on_change`] (the full new list) into a form edit. Each row shows its
/// [`row_errors`] message under it (debug selector `kv-error:<id>:<row>`) and a danger border on
/// its name input.
///
/// Focus ids are stable per cell: `<id>.<row>.key`, `<id>.<row>.value`, `<id>.<row>.remove`
/// and `<id>.add`. Adding a row focuses its name input; removing one focuses the remove button
/// that takes its place (or the one above, or the add button).
pub struct KeyValueTable {
    id: SharedString,
    state: Entity<KeyValueTableState>,
    rows: Vec<KeyValueRow>,
    label: SharedString,
    key_placeholder: SharedString,
    value_placeholder: SharedString,
    add_label: SharedString,
    zone: Zone,
    disabled: bool,
    on_change: Option<ChangeFn>,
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
            zone: Zone::Content,
            disabled: false,
            on_change: None,
        }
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

    /// Builds the table and registers its controls with `layer` for this frame.
    pub fn build(self, layer: &mut FocusLayer, window: &mut Window, cx: &mut App) -> AnyElement {
        let theme = super::theme(cx);
        let on_change = self.on_change.clone();
        let placeholders = [self.key_placeholder.clone(), self.value_placeholder.clone()];
        self.state.update(cx, |state, cx| {
            state.sync(&self.rows, placeholders, on_change, window, cx);
        });
        let rows: Vec<AnyElement> = row_errors(&self.rows)
            .into_iter()
            .enumerate()
            .map(|(index, error)| self.row(index, error, &theme, layer, window, cx))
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
        error: Option<RowError>,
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
            label: format!("{} {n}", self.key_placeholder),
            suggestions: None,
            zone: self.zone,
            layer: 0,
            invalid: error.is_some(),
            disabled: self.disabled,
            secret: false,
        }
        .build(theme, layer, window, cx);
        let value = TextCell {
            id: self.focus_id(index, "value"),
            input: &value,
            label: format!("{} {n}", self.value_placeholder),
            suggestions: None,
            zone: self.zone,
            layer: 0,
            invalid: false,
            disabled: self.disabled,
            secret: false,
        }
        .build(theme, layer, window, cx);
        let remove = self.remove_button(index, theme, layer, window, cx);
        let cell = |name: &str, child: AnyElement| {
            div()
                .id(ElementId::Name(format!("{id}.{index}.{name}-cell").into()))
                .role(gpui::Role::Cell)
                .flex_1()
                .child(child)
        };
        let error = error.map(|error| {
            styles::text(theme, TextRole::Caption)
                .apply(div())
                .id(ElementId::Name(format!("kv-error:{id}:{index}").into()))
                .text_color(theme.color(ColorToken::Danger))
                .role(gpui::Role::Alert)
                .debug_selector(|| format!("kv-error:{id}:{index}"))
                .child(error.message())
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
                    .child(cell("key", key))
                    .child(cell("value", value))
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
            styles::icon(theme, Icon::X, IconSize::Sm, ColorToken::TextMuted),
        );
        let state = self.state.clone();
        Focusable::new(
            self.focus_id(index, "remove"),
            self.zone,
            A11y::new(Role::Button, format!("Remove row {}", index + 1)),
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

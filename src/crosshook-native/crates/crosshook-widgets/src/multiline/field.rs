//! [`MultilineField`]: the builder a screen calls every frame.

use std::rc::Rc;

use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, App, Entity, Focusable as _,
    InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, StyledText, Window,
};
use gpui_component::input::Textarea;

use super::state::{ChangeFn, EventFn, Frame, MultilineState};
use super::{InsertTab, DEFAULT_ROWS, KEY_CONTEXT};
use crate::focus::{A11y, FocusId, FocusLayer, Focusable, Role, Zone};
use crate::form::{Field, FieldStatus};
use crate::ime::guard_composition;
use crate::theme::styles::{self, TextRole};
use crate::theme::ColorToken;

/// A multi-line text field showing a form value, with a label, help text, error and an optional
/// max length.
///
/// The value lives in the screen's form: pass it every frame and turn
/// [`MultilineField::on_change`] into a form edit. [`MultilineField::on_blur`] fires once when
/// focus leaves the field. Enter inserts a newline; Tab and Shift+Tab leave the field (see
/// [`super::bind_keys`]). Focus id: `<id>`; debug selectors: those of [`Field`] and
/// `multiline-count:<id>` for the "n / max" counter.
pub struct MultilineField {
    id: SharedString,
    state: Entity<MultilineState>,
    value: SharedString,
    label: SharedString,
    help: Option<SharedString>,
    required: bool,
    status: FieldStatus,
    rows: usize,
    max_length: Option<usize>,
    placeholder: Option<SharedString>,
    allow_tab: bool,
    disabled: bool,
    readonly: bool,
    zone: Zone,
    layer: u32,
    on_change: Option<ChangeFn>,
    on_blur: Option<EventFn>,
}

impl MultilineField {
    /// A field with a stable `id` showing `value`, the screen's current form value.
    pub fn new(
        id: impl Into<SharedString>,
        state: &Entity<MultilineState>,
        value: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            state: state.clone(),
            value: value.into(),
            label: SharedString::default(),
            help: None,
            required: false,
            status: FieldStatus::default(),
            rows: DEFAULT_ROWS,
            max_length: None,
            placeholder: None,
            allow_tab: false,
            disabled: false,
            readonly: false,
            zone: Zone::Content,
            layer: 0,
            on_change: None,
            on_blur: None,
        }
    }

    /// The visible label, also the accessible name (fixed text, never the value).
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = label.into();
        self
    }

    /// Help text under the field, hidden while an error shows. Also the accessible description.
    pub fn help(mut self, help: impl Into<SharedString>) -> Self {
        self.help = Some(help.into());
        self
    }

    /// Shows the required marker next to the label.
    pub fn required(mut self, required: bool) -> Self {
        self.required = required;
        self
    }

    /// The validation state, usually [`FieldStatus::of`]. An error replaces the help text,
    /// draws the danger border and becomes the accessible description.
    pub fn status(mut self, status: FieldStatus) -> Self {
        self.status = status;
        self
    }

    /// The visible height in text rows (default [`DEFAULT_ROWS`]); longer text scrolls.
    pub fn rows(mut self, rows: usize) -> Self {
        self.rows = rows.max(1);
        self
    }

    /// The most characters (Unicode scalar values, not bytes) the field takes. Typing at the
    /// limit adds nothing and a paste is cut; a counter shows "n / max". A longer value set from
    /// outside is shown whole, with the counter in the danger colour: edits never cut it, only
    /// insertions are refused until deletions bring it under the limit.
    pub fn max_length(mut self, max: Option<usize>) -> Self {
        self.max_length = max;
        self
    }

    /// Text shown while the field is empty.
    pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.placeholder = Some(placeholder.into());
        self
    }

    /// Lets Ctrl+Tab insert a literal tab (default `false`: Ctrl+Tab does nothing). Tab itself
    /// always moves focus.
    pub fn allow_tab(mut self, allow: bool) -> Self {
        self.allow_tab = allow;
        self
    }

    /// Greyed out, not editable and skipped by focus traversal.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Focusable, selectable and copyable, but not editable.
    pub fn readonly(mut self, readonly: bool) -> Self {
        self.readonly = readonly;
        self
    }

    /// The focus zone (default [`Zone::Content`]).
    pub fn zone(mut self, zone: Zone) -> Self {
        self.zone = zone;
        self
    }

    /// The modal layer when the field sits in a dialog ([`Zone::Overlay`]); pass the dialog's
    /// `ModalCx::layer`.
    pub fn layer(mut self, layer: u32) -> Self {
        self.layer = layer;
        self
    }

    /// Called with the new text after every edit (already cut to the max length). Capture the
    /// screen weakly: the state keeps the callback.
    pub fn on_change(mut self, f: impl Fn(String, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }

    /// Called once when focus leaves the field.
    pub fn on_blur(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_blur = Some(Rc::new(f));
        self
    }

    /// Builds the field and registers it with `layer` for this frame.
    pub fn build(self, layer: &mut FocusLayer, window: &mut Window, cx: &mut App) -> AnyElement {
        let theme = crate::form::theme(cx);
        self.state.update(cx, |state, cx| {
            let frame = Frame {
                value: &self.value,
                placeholder: self.placeholder.as_ref(),
                rows: self.rows,
                max_length: self.max_length,
                on_change: self.on_change.clone(),
                on_blur: self.on_blur.clone(),
            };
            state.sync(frame, window, cx);
        });
        let state = self.state.read(cx);
        let textarea = state.textarea.clone();
        let focused = state.is_focused(window, cx);
        let (used, handle) = {
            let textarea = textarea.read(cx);
            // Counted on the text rope: no copy of the text per frame.
            (textarea.text().len_chars(), textarea.focus_handle(cx))
        };

        let style = styles::input(&theme);
        let border = if self.status.invalid() {
            style.border_invalid
        } else if focused {
            style.border_focused
        } else {
            style.border
        };
        let editable = !self.disabled && !self.readonly;
        let tab_allowed = self.allow_tab && editable;
        let tab_state = self.state.clone();
        let edit_box = style
            .apply(div())
            .border_color(border)
            .py(theme.spacing(8.0))
            .key_context(KEY_CONTEXT)
            // Handled even when a tab is not allowed, so Ctrl+Tab never reaches anything else.
            .on_action(move |_: &InsertTab, window, cx| {
                if tab_allowed {
                    tab_state.update(cx, |state, cx| state.insert_tab(window, cx));
                }
            })
            .child(
                Textarea::new(&textarea)
                    .appearance(false)
                    .disabled(self.disabled)
                    .readonly(self.readonly)
                    .aria_label(self.label.clone()),
            );
        let edit_box = guard_composition(edit_box, &textarea);

        let description = self.status.error.clone().or_else(|| self.help.clone());
        let a11y = A11y::new(Role::TextInput, self.label.clone());
        let mut control = Focusable::new(
            FocusId::from(self.id.to_string()),
            self.zone,
            a11y,
            edit_box,
        )
        .layer(self.layer)
        .handle(handle)
        .disabled(self.disabled)
        // Applied after the role from `A11y`: a screen reader announces a multi-line
        // field.
        .aria(|el| el.role(gpui::Role::MultilineTextInput));
        if let Some(description) = description {
            control = control.description(description);
        }
        let control = control.build(layer, window, cx);

        let count = self.max_length.map(|max| {
            let (text, color) = counter(used, max);
            let id = self.id.clone();
            styles::text(&theme, TextRole::Caption)
                .apply(div())
                .self_end()
                .text_color(theme.color(color))
                .debug_selector(move || format!("multiline-count:{id}"))
                .child(StyledText::new(text))
        });
        let column = div()
            .flex()
            .flex_col()
            .gap(theme.spacing(4.0))
            .child(control)
            .children(count);

        Field::new(self.id, self.label)
            .required(self.required)
            .when_some(self.help, Field::help)
            .status(self.status)
            .child(column)
            .into_any_element()
    }
}

/// The counter's text ("n / max", with the real count even past the limit) and its colour: the
/// danger token when the text is over the limit, the subtle text token otherwise.
pub(super) fn counter(used: usize, max: usize) -> (String, ColorToken) {
    let color = if used > max {
        ColorToken::Danger
    } else {
        ColorToken::TextSubtle
    };
    (format!("{used} / {max}"), color)
}

//! Controls the key/value table shares with [`crate::form::SecretInput`]: a GPUI Kit text input
//! in the theme's input box, and a compact ghost button.

use gpui::{
    div, AnyElement, App, Div, ElementId, Entity, Focusable as _, InteractiveElement as _,
    IntoElement, ParentElement as _, Stateful, Styled as _, Window,
};
use gpui_component::input::{Input, InputContentType, InputState};

use crate::focus::{A11y, FocusId, FocusLayer, Focusable, Role, Zone};
use crate::form::Suggestions;
use crate::ime::guard_composition;
use crate::theme::styles::{self, ButtonSize, ButtonVariant};
use crate::theme::{ColorToken, Theme};

/// A Kit text input as a focus-layer text field.
pub(in crate::form) struct TextCell<'a> {
    pub id: FocusId,
    pub input: &'a Entity<InputState>,
    /// The accessible name. Fixed text, never the value.
    pub label: String,
    /// The rows offered under the input while it has focus, if any.
    pub suggestions: Option<&'a Suggestions>,
    pub zone: Zone,
    /// The modal layer for [`Zone::Overlay`] (0 outside a modal).
    pub layer: u32,
    pub invalid: bool,
    pub disabled: bool,
    /// Keep password semantics and suppress the accessible value even when visually revealed.
    pub secret: bool,
}

impl TextCell<'_> {
    /// Draws the input in the theme's input box (danger border when invalid, accent when
    /// focused), offers `suggestions` under it unless it is disabled, and registers it with
    /// `layer` under its own Kit focus handle. A disabled field draws [`Self::build_disabled`].
    pub fn build(
        self,
        theme: &Theme,
        layer: &mut FocusLayer,
        window: &Window,
        cx: &mut App,
    ) -> AnyElement {
        if self.disabled {
            return self.build_disabled(theme, layer, window, cx);
        }
        let style = styles::input(theme);
        let handle = self.input.read(cx).focus_handle(cx);
        let border = if self.invalid {
            style.border_invalid
        } else if handle.is_focused(window) {
            style.border_focused
        } else {
            style.border
        };
        let suggestions = self.suggestions.filter(|_| !self.disabled);
        let input = Input::new(self.input)
            .appearance(false)
            .disabled(self.disabled)
            .aria_label(self.label.clone());
        let input = if self.secret {
            input.content_type(InputContentType::Password)
        } else {
            input
        };
        // Kit's own popup (the HTML `<input list>` counterpart) draws the rows.
        let input = match suggestions {
            Some(suggestions) => input.list(suggestions.attached(&self.id, self.input, cx)),
            None => input,
        };
        let field = style
            .apply(div())
            .border_color(border)
            .flex()
            .items_center()
            .child(input);
        let field = guard_composition(field, self.input);
        #[cfg(any(test, feature = "test-support"))]
        {
            let input = self.input.read(cx);
            let value = (!self.secret && !input.presentation().is_masked())
                .then(|| input.value().to_string());
            crate::a11y::snapshot::record_text_input(
                &self.id,
                &self.label,
                value,
                handle.contains_focused(window, cx),
                cx,
            );
        }
        Focusable::new(
            self.id,
            self.zone,
            A11y::new(Role::TextInput, self.label),
            field,
        )
        .presentational()
        .layer(self.layer)
        .handle(handle)
        .disabled(self.disabled)
        .build(layer, window, cx)
    }
}

impl TextCell<'_> {
    /// A disabled field: its text, dimmed in the input box, under one text-entry node that is
    /// marked disabled. GPUI Kit's input never marks its own node disabled, so a screen reader
    /// would read it as editable (YAN-3235); Kit's input is not drawn while disabled. A secret
    /// or masked value is drawn as bullets and its node carries no value.
    fn build_disabled(
        self,
        theme: &Theme,
        layer: &mut FocusLayer,
        window: &Window,
        cx: &mut App,
    ) -> AnyElement {
        let input = self.input.read(cx);
        let masked = self.secret || input.presentation().is_masked();
        let value = input.value().to_string();
        let shown = if masked {
            "•".repeat(value.chars().count())
        } else {
            value.clone()
        };
        let style = styles::input(theme);
        let border = if self.invalid {
            style.border_invalid
        } else {
            style.border
        };
        // Kit's medium input: a 10 px inset and small text, dimmed while disabled.
        let text = div()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .whitespace_nowrap()
            .px(gpui::px(10.))
            .text_sm()
            .text_color(theme.color(ColorToken::TextSubtle))
            .child(shown);
        let face = style
            .apply(div())
            .border_color(border)
            .flex()
            .items_center()
            .child(text);
        let mut a11y = A11y::new(Role::TextInput, self.label);
        if !masked {
            a11y = a11y.value(value);
        }
        Focusable::new(self.id, self.zone, a11y, face)
            .layer(self.layer)
            .disabled(true)
            .build(layer, window, cx)
    }
}

/// A compact ghost button face. Wrap it in a [`Focusable`] for focus and activation.
pub(in crate::form) fn ghost_button(
    theme: &Theme,
    id: impl Into<ElementId>,
    enabled: bool,
    content: impl IntoElement,
) -> Stateful<Div> {
    // Controller mode needs full-size touch targets.
    let size = if theme.options().controller_mode {
        ButtonSize::Regular
    } else {
        ButtonSize::Compact
    };
    let style = styles::button(theme, ButtonVariant::Ghost, size);
    style
        .apply(div().id(id), enabled)
        .flex()
        .items_center()
        .justify_center()
        .gap(theme.spacing(6.0))
        .child(content)
}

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
use crate::theme::Theme;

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
    /// `layer` under its own Kit focus handle.
    pub fn build(
        self,
        theme: &Theme,
        layer: &mut FocusLayer,
        window: &Window,
        cx: &mut App,
    ) -> AnyElement {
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
                self.disabled,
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

/// A compact ghost button face with element id `id` (gpui needs one for hover). Wrap it in a
/// [`Focusable`] for focus and activation.
pub(in crate::form) fn ghost_button(
    theme: &Theme,
    id: impl Into<ElementId>,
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
        .apply(div())
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .gap(theme.spacing(6.0))
        .hover(move |el| {
            el.bg(style.background_hover)
                .text_color(style.foreground_hover)
        })
        .child(content)
}

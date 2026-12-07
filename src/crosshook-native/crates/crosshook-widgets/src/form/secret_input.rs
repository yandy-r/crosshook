//! [`SecretInput`]: a masked text field with a reveal toggle (the SteamGridDB API key field).

use std::fmt;
use std::rc::Rc;

use crosshook_view_model::Secret;
use gpui::{
    div, AnyElement, App, AppContext as _, Context, ElementId, Entity, Focusable as _, IntoElement,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _, Subscription,
    Window,
};
use gpui_component::input::{InputEvent, InputState};

use super::key_value::parts::{ghost_button, TextCell};
use crate::focus::{A11y, FocusId, FocusLayer, Focusable, Role, Zone};

type ChangeFn = Rc<dyn Fn(Secret, &mut Window, &mut App)>;

/// Ephemeral UI state of a [`SecretInput`]: the masked GPUI Kit input and whether the value is
/// revealed. A screen creates it once with `cx.new(|cx| SecretInputState::new(window, cx))`.
///
/// Its `Debug` never shows the value.
pub struct SecretInputState {
    pub(in crate::form) input: Entity<InputState>,
    revealed: bool,
    /// The placeholder last given to the input.
    placeholder: Option<SharedString>,
    /// This frame's accessible description, spoken when the input takes focus.
    description: Option<SharedString>,
    on_change: Option<ChangeFn>,
    /// Whether the input or the toggle had focus in the last frame.
    focused: bool,
    /// The value of the last frame, or the last one reported since.
    known: Secret,
    _subscription: Subscription,
}

impl SecretInputState {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).masked(true));
        let subscription = cx.subscribe_in(&input, window, Self::on_input);
        Self {
            input,
            revealed: false,
            placeholder: None,
            description: None,
            on_change: None,
            focused: false,
            known: Secret::default(),
            _subscription: subscription,
        }
    }

    /// Whether the value is shown in clear text.
    pub fn revealed(&self) -> bool {
        self.revealed
    }

    /// Shows or masks the value.
    pub fn set_revealed(&mut self, revealed: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.revealed = revealed;
        self.input
            .update(cx, |input, cx| input.set_masked(!revealed, window, cx));
        cx.notify();
    }

    /// Empties the field and masks it again: the GPUI Kit input's text, the last known value and
    /// the reveal state. A screen calls it when the field leaves the screen (a closed dialog, a
    /// route change) so the secret does not stay in a live text buffer. It does not report a
    /// change: the screen's form keeps its own value.
    ///
    /// The Kit input keeps its text in its own buffer, which frees its memory when replaced or
    /// released but cannot be zeroized from outside (Kit has no hook for it). The values this
    /// state keeps itself are [`Secret`]s, which are zeroized on drop.
    pub fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.input
            .update(cx, |input, cx| input.set_value(String::new(), window, cx));
        self.known = Secret::default();
        self.set_revealed(false, window, cx);
    }

    /// Takes this frame's callback, sets the input's text to `value` unless it already has it or
    /// is focused and `value` is only the echo of the user's typing (an outside change replaces
    /// it; see [`super::show_text`]), and masks a revealed value once focus has left both
    /// the input and the toggle (`toggle_focused` says whether the toggle has it).
    fn sync(
        &mut self,
        value: &Secret,
        placeholder: Option<&SharedString>,
        on_change: Option<ChangeFn>,
        toggle_focused: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.on_change = on_change;
        let focused = toggle_focused || self.input.read(cx).focus_handle(cx).is_focused(window);
        if self.focused && !focused && self.revealed {
            self.set_revealed(false, window, cx);
        }
        self.focused = focused;
        if self.placeholder.as_ref() != placeholder {
            self.placeholder = placeholder.cloned();
            let text = self.placeholder.clone().unwrap_or_default();
            self.input
                .update(cx, |input, cx| input.set_placeholder(text, window, cx));
        }
        let known = self.known.expose();
        super::show_text(&self.input, value.expose(), Some(known), window, cx);
        self.known = value.clone();
    }

    fn on_input(
        &mut self,
        input: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change => {}
            InputEvent::Focus => {
                crate::a11y::description::announce_focused(self.description.as_ref(), cx);
                return;
            }
            _ => return,
        }
        let value = Secret::new(input.read(cx).value().to_string());
        self.known = value.clone();
        if let Some(on_change) = self.on_change.clone() {
            // After this update, so the callback may read or update this state.
            window.defer(cx, move |window, cx| on_change(value, window, cx));
        }
    }
}

impl fmt::Debug for SecretInputState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SecretInputState")
            .field("revealed", &self.revealed)
            .field("value", &format_args!("<redacted>"))
            .finish()
    }
}

/// A masked text field for a [`Secret`], with a Show/Hide toggle after it.
///
/// The value lives in the screen's form: pass it every frame and turn
/// [`SecretInput::on_change`] into a form edit. The value never reaches an accessible name or
/// description, a debug selector or `Debug` output.
///
/// Focus ids: the input is `<id>`, the toggle `<id>.reveal`. The toggle keeps focus when
/// activated and reports its state as toggled. A revealed value is masked again once focus
/// leaves both the input and the toggle.
pub struct SecretInput {
    id: SharedString,
    state: Entity<SecretInputState>,
    value: Secret,
    label: SharedString,
    placeholder: Option<SharedString>,
    description: Option<SharedString>,
    zone: Zone,
    disabled: bool,
    invalid: bool,
    on_change: Option<ChangeFn>,
}

impl SecretInput {
    /// A field with a stable `id` showing `value`.
    pub fn new(
        id: impl Into<SharedString>,
        state: &Entity<SecretInputState>,
        value: &Secret,
    ) -> Self {
        Self {
            id: id.into(),
            state: state.clone(),
            value: value.clone(),
            label: "API key".into(),
            placeholder: None,
            description: None,
            zone: Zone::Content,
            disabled: false,
            invalid: false,
            on_change: None,
        }
    }

    /// The input's accessible name.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = label.into();
        self
    }

    /// Text shown while the input is empty.
    pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.placeholder = Some(placeholder.into());
        self
    }

    /// An accessible description (Classic's `aria-describedby`), spoken politely when the
    /// field takes focus (see [`crate::a11y`]'s field descriptions). Fixed text, never the value.
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// The focus zone of the input and the toggle (default [`Zone::Content`]).
    pub fn zone(mut self, zone: Zone) -> Self {
        self.zone = zone;
        self
    }

    /// Draws the input and the toggle disabled.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Draws the danger border (the field has an error).
    pub fn invalid(mut self, invalid: bool) -> Self {
        self.invalid = invalid;
        self
    }

    /// Called with the new value after every edit. Capture the screen weakly: the state keeps
    /// the callback.
    pub fn on_change(mut self, f: impl Fn(Secret, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }

    /// Builds the field and registers the input and the toggle with `layer` for this frame.
    pub fn build(self, layer: &mut FocusLayer, window: &mut Window, cx: &mut App) -> AnyElement {
        let theme = super::theme(cx);
        let on_change = self.on_change.clone();
        let toggle_id = FocusId::from(format!("{}.reveal", self.id));
        let toggle_focused = layer.handle(&toggle_id, cx).is_focused(window);
        self.state.update(cx, |state, cx| {
            state.description = self.description.clone();
            state.sync(
                &self.value,
                self.placeholder.as_ref(),
                on_change,
                toggle_focused,
                window,
                cx,
            );
        });
        let (input, revealed) = {
            let state = self.state.read(cx);
            (state.input.clone(), state.revealed)
        };
        let field = TextCell {
            id: FocusId::from(self.id.to_string()),
            input: &input,
            label: self.label.to_string(),
            suggestions: None,
            zone: self.zone,
            layer: 0,
            invalid: self.invalid,
            disabled: self.disabled,
            secret: true,
        }
        .build(&theme, layer, window, cx);
        let (text, label) = if revealed {
            ("Hide", "Hide key")
        } else {
            ("Show", "Show key")
        };
        let state = self.state.clone();
        let toggle = Focusable::new(
            toggle_id,
            self.zone,
            A11y::new(Role::Button, label),
            ghost_button(
                &theme,
                ElementId::Name(format!("{}.reveal-face", self.id).into()),
                !self.disabled,
                text,
            ),
        )
        .disabled(self.disabled)
        .aria(move |el| {
            el.aria_toggled(if revealed {
                gpui::Toggled::True
            } else {
                gpui::Toggled::False
            })
        })
        .on_activate(move |window, cx| {
            state.update(cx, |state, cx| {
                state.set_revealed(!state.revealed, window, cx);
            });
        })
        .build(layer, window, cx);
        div()
            .flex()
            .items_center()
            .gap(theme.spacing(8.0))
            .child(div().flex_1().child(field))
            .child(toggle)
            .into_any_element()
    }
}

impl fmt::Debug for SecretInput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SecretInput")
            .field("id", &self.id)
            .field("label", &self.label)
            .field("value", &self.value)
            .field("disabled", &self.disabled)
            .field("invalid", &self.invalid)
            .finish_non_exhaustive()
    }
}

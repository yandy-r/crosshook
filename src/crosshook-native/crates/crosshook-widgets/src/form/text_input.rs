//! [`TextInput`]: a single-line text field bound to a form value.

use std::rc::Rc;

use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, Focusable as _, SharedString, Subscription,
    Window,
};
use gpui_component::input::{InputEvent, InputState};

use super::key_value::parts::TextCell;
use super::Suggestions;
use crate::focus::{FocusId, FocusLayer, Zone};

type ChangeFn = Rc<dyn Fn(String, &mut Window, &mut App)>;
type EventFn = Rc<dyn Fn(&mut Window, &mut App)>;

/// Ephemeral UI state of a [`TextInput`]: the GPUI Kit input and this frame's callbacks. A
/// screen creates it once with `cx.new(|cx| TextInputState::new(window, cx))`.
pub struct TextInputState {
    pub(in crate::form) input: Entity<InputState>,
    placeholder: Option<SharedString>,
    /// This frame's accessible description, spoken when the input takes focus.
    description: Option<SharedString>,
    on_change: Option<ChangeFn>,
    on_blur: Option<EventFn>,
    on_submit: Option<EventFn>,
    /// The value of the last frame, or the last one reported since.
    known: String,
    _subscription: Subscription,
}

impl TextInputState {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx));
        let subscription = cx.subscribe_in(&input, window, Self::on_input);
        Self {
            input,
            placeholder: None,
            description: None,
            on_change: None,
            on_blur: None,
            on_submit: None,
            known: String::new(),
            _subscription: subscription,
        }
    }

    /// Whether keyboard focus is in this input.
    pub fn contains_focus(&self, window: &Window, cx: &App) -> bool {
        self.input
            .read(cx)
            .focus_handle(cx)
            .contains_focused(window, cx)
    }

    /// Takes this frame's callbacks and shows `value` unless it is only the echo of the user's
    /// typing (see [`super::show_text`]).
    fn sync(
        &mut self,
        value: &str,
        placeholder: Option<&SharedString>,
        callbacks: (Option<ChangeFn>, Option<EventFn>, Option<EventFn>),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        (self.on_change, self.on_blur, self.on_submit) = callbacks;
        if self.placeholder.as_ref() != placeholder {
            self.placeholder = placeholder.cloned();
            let text = self.placeholder.clone().unwrap_or_default();
            self.input
                .update(cx, |input, cx| input.set_placeholder(text, window, cx));
        }
        super::show_text(&self.input, value, Some(&self.known), window, cx);
        value.clone_into(&mut self.known);
    }

    fn on_input(
        &mut self,
        input: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The input's own events, so a blur is reported once, when it happens, even if the
        // field is not drawn in the next frame.
        let event_callback = match event {
            InputEvent::Change => None,
            InputEvent::Blur => Some(self.on_blur.clone()),
            InputEvent::PressEnter { .. } => Some(self.on_submit.clone()),
            InputEvent::Focus => {
                crate::a11y::description::announce_focused(self.description.as_ref(), cx);
                return;
            }
        };
        if let Some(callback) = event_callback {
            if let Some(callback) = callback {
                window.defer(cx, move |window, cx| callback(window, cx));
            }
            return;
        }
        let value = input.read(cx).value().to_string();
        value.clone_into(&mut self.known);
        if let Some(on_change) = self.on_change.clone() {
            // After this update, so the callback may read or update this state.
            window.defer(cx, move |window, cx| on_change(value, window, cx));
        }
    }
}

/// A single-line text field showing a form value.
///
/// The value lives in the screen's form: pass it every frame and turn [`TextInput::on_change`]
/// into a form edit. [`TextInput::on_blur`] fires once when focus leaves the field (for
/// touched state or work that must not run per keystroke) and [`TextInput::on_submit`] on
/// Enter. [`TextInput::suggestions`] offers rows under the field while the user types. Focus
/// id: `<id>`.
pub struct TextInput {
    id: SharedString,
    state: Entity<TextInputState>,
    value: SharedString,
    label: SharedString,
    placeholder: Option<SharedString>,
    description: Option<SharedString>,
    suggestions: Option<Suggestions>,
    zone: Zone,
    layer: u32,
    disabled: bool,
    invalid: bool,
    on_change: Option<ChangeFn>,
    on_blur: Option<EventFn>,
    on_submit: Option<EventFn>,
}

impl TextInput {
    /// A field with a stable `id` showing `value`.
    pub fn new(
        id: impl Into<SharedString>,
        state: &Entity<TextInputState>,
        value: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            state: state.clone(),
            value: value.into(),
            label: SharedString::default(),
            placeholder: None,
            description: None,
            suggestions: None,
            zone: Zone::Content,
            layer: 0,
            disabled: false,
            invalid: false,
            on_change: None,
            on_blur: None,
            on_submit: None,
        }
    }

    /// The input's accessible name (fixed text, never the value).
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

    /// Offers `suggestions` under the field while it has focus (see [`Suggestions`]). A disabled
    /// field offers none.
    pub fn suggestions(mut self, suggestions: &Suggestions) -> Self {
        self.suggestions = Some(suggestions.clone());
        self
    }

    /// The focus zone (default [`Zone::Content`]).
    pub fn zone(mut self, zone: Zone) -> Self {
        self.zone = zone;
        self
    }

    /// Read-only and skipped by focus traversal.
    /// The modal layer when the input sits in a dialog ([`Zone::Overlay`]); pass the dialog's
    /// `ModalCx::layer`.
    pub fn layer(mut self, layer: u32) -> Self {
        self.layer = layer;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Draws the danger border (the field has an error).
    pub fn invalid(mut self, invalid: bool) -> Self {
        self.invalid = invalid;
        self
    }

    /// Called with the new text after every edit. Capture the screen weakly: the state keeps
    /// the callback.
    pub fn on_change(mut self, f: impl Fn(String, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }

    /// Called once when focus leaves the field.
    pub fn on_blur(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_blur = Some(Rc::new(f));
        self
    }

    /// Called when Enter is pressed in the field.
    pub fn on_submit(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_submit = Some(Rc::new(f));
        self
    }

    /// Builds the field and registers it with `layer` for this frame.
    pub fn build(self, layer: &mut FocusLayer, window: &mut Window, cx: &mut App) -> AnyElement {
        let theme = super::theme(cx);
        let value = self.value.clone();
        self.state.update(cx, |state, cx| {
            state.description = self.description.clone();
            state.sync(
                &value,
                self.placeholder.as_ref(),
                (
                    self.on_change.clone(),
                    self.on_blur.clone(),
                    self.on_submit.clone(),
                ),
                window,
                cx,
            );
        });
        let input = self.state.read(cx).input.clone();
        TextCell {
            id: FocusId::from(self.id.to_string()),
            input: &input,
            label: self.label.to_string(),
            suggestions: self.suggestions.as_ref(),
            zone: self.zone,
            layer: self.layer,
            invalid: self.invalid,
            disabled: self.disabled,
            secret: false,
        }
        .build(&theme, layer, window, cx)
    }
}

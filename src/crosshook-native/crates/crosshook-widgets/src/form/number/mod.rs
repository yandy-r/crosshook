//! [`NumberInput`]: a text field for a number in a range, with Up/Down, wheel and −/+ stepping.
//!
//! The text is typed into a GPUI Kit input. Enter or leaving the field commits it: a parsable
//! text becomes the clamped value and is reported through `on_change`; anything else reverts to
//! the current value without a callback. Up and Down step (GPUI Kit binds them as `MoveUp` and
//! `MoveDown`, which the control captures), so does the wheel while the field is focused (a
//! page scrolled under the pointer never changes a value), and so do the click-only −/+ buttons;
//! Left and Right move the caret. In controller mode the D-pad works like a slider's: Left and
//! Right step, and Up and Down move focus to the control above or below. Every step is reported
//! at once.

mod spec;
mod state;

pub use spec::NumberSpec;
pub use state::NumberInputState;

use std::rc::Rc;

use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, App, Entity, Focusable as _,
    InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window,
};
use gpui_component::input::{Input, MoveDown, MoveLeft, MoveRight, MoveUp};

use crate::focus::layer::{FocusDown, FocusUp};
use crate::focus::{A11y, FocusLayer, Focusable, Role, Zone};
use crate::ime::guard_composition;
use crate::theme::styles::{self, TextRole};
use crate::theme::Theme;
use state::OnChange;

/// A number field. Build it each frame with the screen's current value and turn it into an
/// element with [`NumberInput::build`].
///
/// Debug selectors for tests: `number:<id>` (the field), `number-dec:<id>` and
/// `number-inc:<id>` (the −/+ buttons).
pub struct NumberInput {
    id: SharedString,
    state: Entity<NumberInputState>,
    value: f64,
    spec: NumberSpec,
    label: Option<SharedString>,
    zone: Zone,
    disabled: bool,
    invalid: bool,
    on_change: Option<OnChange>,
}

impl NumberInput {
    /// A field with focus id `id` showing `value` (from the screen's form) within `spec`.
    pub fn new(
        id: impl Into<SharedString>,
        state: &Entity<NumberInputState>,
        value: f64,
        spec: NumberSpec,
    ) -> Self {
        Self {
            id: id.into(),
            state: state.clone(),
            value,
            spec,
            label: None,
            zone: Zone::Content,
            disabled: false,
            invalid: false,
            on_change: None,
        }
    }

    /// The accessible label (defaults to the id). The visible label comes from [`super::Field`].
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// The focus zone (default [`Zone::Content`]).
    pub fn zone(mut self, zone: Zone) -> Self {
        self.zone = zone;
        self
    }

    /// A disabled field shows its value but takes no focus, typing or steps.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Draws the error border (the message comes from [`super::Field`]).
    pub fn invalid(mut self, invalid: bool) -> Self {
        self.invalid = invalid;
        self
    }

    /// Called with the new value after a commit or step that changed it. Capture the screen
    /// weakly (`cx.weak_entity()`): the state keeps the callback.
    pub fn on_change(mut self, f: impl Fn(f64, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(f));
        self
    }

    /// Builds the element and registers the field with `layer` for this frame.
    pub fn build(self, layer: &mut FocusLayer, window: &mut Window, cx: &mut App) -> AnyElement {
        debug_assert!(self.spec.is_valid(), "invalid number spec {:?}", self.spec);
        let theme = super::theme(cx);
        let (value, spec) = (self.value, self.spec);
        let on_change = self.on_change;
        self.state.update(cx, |state, cx| {
            state.sync(value, spec, on_change, window, cx);
        });
        let input = self.state.read(cx).input.clone();
        let handle = input.read(cx).focus_handle(cx);
        let id = self.id;
        let label = self.label.unwrap_or_else(|| id.clone());
        let enabled = !self.disabled;
        let style = styles::input(&theme);

        let field = Input::new(&input)
            .appearance(false)
            .disabled(self.disabled)
            .aria_label(label.clone());
        let row = style
            .apply(div().id(gpui::ElementId::Name(format!("number:{id}").into())))
            .debug_selector(|| format!("number:{id}"))
            .flex()
            .items_center()
            .gap(theme.spacing(4.0))
            .when(self.invalid, |row| row.border_color(style.border_invalid))
            .when(self.disabled, |row| row.opacity(0.5))
            .child(guard_composition(div().flex_1().child(field), &input))
            .child(step_button(&theme, &id, &self.state, -1, enabled))
            .child(step_button(&theme, &id, &self.state, 1, enabled));
        let row = if enabled {
            let controller = theme.options().controller_mode;
            let (up, down, left, right, wheel) = (
                self.state.clone(),
                self.state.clone(),
                self.state.clone(),
                self.state.clone(),
                self.state.clone(),
            );
            let wheel_focus = handle.clone();
            row.map(|row| {
                if controller {
                    // The D-pad: Left and Right step; Up and Down leave the field, which GPUI
                    // Kit would otherwise keep as caret moves.
                    row.capture_action(move |_: &MoveLeft, window, cx| {
                        captured_step(&left, -1, window, cx);
                    })
                    .capture_action(move |_: &MoveRight, window, cx| {
                        captured_step(&right, 1, window, cx);
                    })
                    .capture_action(|_: &MoveUp, window, cx| {
                        window.dispatch_action(Box::new(FocusUp), cx);
                        cx.stop_propagation();
                    })
                    .capture_action(|_: &MoveDown, window, cx| {
                        window.dispatch_action(Box::new(FocusDown), cx);
                        cx.stop_propagation();
                    })
                } else {
                    row.capture_action(move |_: &MoveUp, window, cx| {
                        captured_step(&up, 1, window, cx);
                    })
                    .capture_action(move |_: &MoveDown, window, cx| {
                        captured_step(&down, -1, window, cx);
                    })
                }
            })
            .on_scroll(move |event, window, cx| {
                if !wheel_focus.is_focused(window) {
                    return;
                }
                let steps = wheel.update(cx, |state, _| state.wheel_steps(event.delta));
                for _ in 0..steps.unsigned_abs() {
                    step(&wheel, steps.signum(), window, cx);
                }
                cx.stop_propagation();
            })
        } else {
            row
        };

        Focusable::new(
            id.to_string(),
            self.zone,
            A11y::new(Role::TextInput, label.to_string()),
            row,
        )
        .handle(handle)
        .disabled(self.disabled)
        .aria(move |el| {
            el.aria_numeric_value(value)
                .aria_min_numeric_value(spec.min)
                .aria_max_numeric_value(spec.max)
                .aria_numeric_value_step(spec.step)
        })
        .build(layer, window, cx)
    }
}

/// A click-only −/+ button: not a Tab stop, labelled for screen readers.
fn step_button(
    theme: &Theme,
    id: &SharedString,
    state: &Entity<NumberInputState>,
    dir: i32,
    enabled: bool,
) -> impl IntoElement {
    let (kind, glyph, label) = if dir < 0 {
        ("dec", "−", "Decrease")
    } else {
        ("inc", "+", "Increase")
    };
    let selector = format!("number-{kind}:{id}");
    let state = state.clone();
    styles::text(theme, TextRole::Muted)
        .apply(div().id(gpui::ElementId::Name(selector.clone().into())))
        .debug_selector(move || selector)
        .role(gpui::Role::Button)
        .aria_label(label)
        .px(theme.spacing(6.0))
        .cursor_pointer()
        .child(glyph)
        .when(enabled, |button| {
            button.on_click(move |_, window, cx| step(&state, dir, window, cx))
        })
}

/// Steps `state` by `dir` and reports a change to the screen.
fn step(state: &Entity<NumberInputState>, dir: i32, window: &mut Window, cx: &mut App) {
    if let Some((value, on_change)) = state.update(cx, |state, cx| state.step(dir, window, cx)) {
        on_change(value, window, cx);
    }
}

/// [`step`] for a key the GPUI Kit input would otherwise handle (its caret moves).
fn captured_step(state: &Entity<NumberInputState>, dir: i32, window: &mut Window, cx: &mut App) {
    step(state, dir, window, cx);
    cx.stop_propagation();
}

/// Number fields reuse GPUI Kit's input bindings (Up/Down/Left/Right are its `Move*` actions,
/// captured by the field) and the focus layer's moves, so there is nothing to bind.
pub(super) fn bind_keys(_: &mut App) {}

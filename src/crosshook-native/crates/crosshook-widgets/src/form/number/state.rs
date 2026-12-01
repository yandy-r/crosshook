//! [`NumberInputState`]: the typed text of a [`super::NumberInput`] and its commit and step rules.

use std::rc::Rc;

use gpui::{AppContext as _, Context, Entity, Focusable as _, Subscription, Window};
use gpui_component::input::{InputEvent, InputState};

use super::spec::NumberSpec;

/// Wheel movement, in pixels, that makes one step.
const WHEEL_STEP_PX: f32 = 20.0;

/// The screen's change callback.
pub(super) type OnChange = Rc<dyn Fn(f64, &mut gpui::Window, &mut gpui::App)>;

/// Ephemeral UI state of one [`super::NumberInput`]: the text being typed (a GPUI Kit
/// [`InputState`]) and what the last frame passed in. Create it once with
/// `cx.new(|cx| NumberInputState::new(window, cx))` and keep it; the value itself stays in the
/// screen's form.
pub struct NumberInputState {
    pub(super) input: Entity<InputState>,
    /// The value the screen passed in the last frame (or the last one reported to it).
    value: f64,
    spec: NumberSpec,
    on_change: Option<OnChange>,
    /// Wheel movement in pixels not yet turned into a step (touchpads scroll in small deltas).
    wheel: f32,
    /// Whether the field had focus in the last frame.
    focused: bool,
    _input_events: Subscription,
}

impl NumberInputState {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx));
        let input_events =
            cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    this.commit(window, cx);
                }
            });
        Self {
            input,
            value: 0.0,
            spec: NumberSpec::integer(0.0, 0.0),
            on_change: None,
            wheel: 0.0,
            focused: false,
            _input_events: input_events,
        }
    }

    /// The text currently in the field.
    pub fn text(&self, cx: &gpui::App) -> gpui::SharedString {
        self.input.read(cx).value()
    }

    /// Takes this frame's value, spec and callback. While the field is not focused, its text
    /// follows the value; the first frame after it lost focus commits the typed text instead.
    /// While it is focused the typed text stays, unless the value changed from outside (it
    /// differs from the last frame's or the last reported one), which replaces it.
    pub(super) fn sync(
        &mut self,
        value: f64,
        spec: NumberSpec,
        on_change: Option<OnChange>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let outside_change = value != self.value;
        self.value = value;
        self.spec = spec;
        self.on_change = on_change;
        let focused = self.input.read(cx).focus_handle(cx).is_focused(window);
        let left = self.focused && !focused;
        self.focused = focused;
        if left {
            // GPUI Kit reports the blur after this frame; commit before the text is replaced.
            self.commit(window, cx);
        } else if !focused || outside_change {
            self.show(value, window, cx);
        }
    }

    /// Enter or blur: a parsable text becomes the (clamped) value, anything else reverts to the
    /// current value. The callback runs after this update, only when the value changed.
    fn commit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.text(cx);
        let Some(value) = self.spec.parse(&text) else {
            self.show(self.value, window, cx);
            return;
        };
        if let Some((value, on_change)) = self.accept(value, window, cx) {
            window.defer(cx, move |window, cx| on_change(value, window, cx));
        }
    }

    /// Steps `dir` grid points from the typed value, unrounded so an off-grid one snaps on the
    /// stepping side (or from the current value when the text does not parse). Returns the new
    /// value and the callback to run when the value changed.
    pub(super) fn step(
        &mut self,
        dir: i32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(f64, OnChange)> {
        let text = self.text(cx);
        let from = self.spec.parse_unrounded(&text).unwrap_or(self.value);
        let value = self.spec.step(from, dir);
        self.accept(value, window, cx)
    }

    /// Shows `value` and records it. Returns the change to report, if it is one.
    fn accept(
        &mut self,
        value: f64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(f64, OnChange)> {
        self.show(value, window, cx);
        if value == self.value {
            return None;
        }
        self.value = value;
        self.on_change.clone().map(|on_change| (value, on_change))
    }

    /// Adds one wheel event and returns how many steps it completes (up is positive). A line
    /// is one step; pixel deltas (touchpads) add up until they make a step.
    pub(super) fn wheel_steps(&mut self, delta: gpui::ScrollDelta) -> i32 {
        self.wheel += match delta {
            gpui::ScrollDelta::Lines(lines) => lines.y * WHEEL_STEP_PX,
            gpui::ScrollDelta::Pixels(pixels) => pixels.y.as_f32(),
        };
        let steps = (self.wheel / WHEEL_STEP_PX).trunc();
        self.wheel -= steps * WHEEL_STEP_PX;
        steps as i32
    }

    /// Sets the text to `value` formatted, unless it already reads that way.
    fn show(&mut self, value: f64, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.spec.format(value);
        if self.text(cx).as_ref() != text {
            self.input
                .update(cx, |input, cx| input.set_value(text, window, cx));
        }
    }
}

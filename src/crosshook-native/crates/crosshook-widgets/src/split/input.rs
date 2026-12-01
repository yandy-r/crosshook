//! Input routing for [`super::Split`]: the [`Gestures`] that turn pointer, touch, keyboard and
//! screen-reader input into [`SplitState`] changes, the window-wide drag [`capture`], and the
//! container [`measure`] that keeps the sized pane within the split.

use std::rc::Rc;

use gpui::{
    canvas, App, CursorStyle, DispatchPhase, Entity, HitboxBehavior, IntoElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Styled as _, TouchDragEvent,
    TouchPhase, Window,
};

use super::model::{SplitChange, SplitModel};
use super::state::{Pointer, SplitState};
use super::view::Axis;

pub(super) type OnChange = Rc<dyn Fn(SplitChange, &mut Window, &mut App)>;

/// Routes gestures to the state entity and reports what changed.
#[derive(Clone)]
pub(super) struct Gestures {
    pub state: Entity<SplitState>,
    pub on_change: Option<OnChange>,
    pub axis: Axis,
    /// +1 when moving the handle toward the end grows the sized pane, -1 otherwise.
    pub growth: i32,
    /// Window pixels per logical pixel.
    pub scale: f32,
}

impl Gestures {
    fn report(&self, change: Option<SplitChange>, window: &mut Window, cx: &mut App) {
        if let (Some(change), Some(on_change)) = (change, &self.on_change) {
            on_change(change, window, cx);
        }
    }

    pub fn gesture(
        &self,
        gesture: fn(&mut SplitModel) -> SplitChange,
        window: &mut Window,
        cx: &mut App,
    ) {
        let change = self.state.update(cx, |state, cx| state.apply(gesture, cx));
        self.report(change, window, cx);
    }

    /// One step: `direction > 0` grows the sized pane.
    pub fn step(&self, direction: i32, window: &mut Window, cx: &mut App) {
        let change = self.state.update(cx, |state, cx| {
            state.apply(|model| model.step(direction), cx)
        });
        self.report(change, window, cx);
    }

    /// A left press on the handle: a double-click resets, a single press starts a drag.
    pub fn press(&self, event: &MouseDownEvent, window: &mut Window, cx: &mut App) {
        if event.click_count >= 2 {
            self.gesture(SplitModel::reset, window, cx);
            return;
        }
        let origin = self.axis.along(event.position);
        self.state
            .update(cx, |state, cx| state.begin_drag(origin, Pointer::Mouse, cx));
    }

    fn pointer(&self, cx: &App) -> Option<Pointer> {
        self.state.read(cx).drag_pointer()
    }

    fn drag_to(&self, position: Point<Pixels>, window: &mut Window, cx: &mut App) {
        let along = self.axis.along(position);
        let (growth, scale) = (self.growth as f32, self.scale);
        let change = self
            .state
            .update(cx, |state, cx| state.drag_move(along, growth, scale, cx));
        self.report(change, window, cx);
    }

    fn end(&self, window: &mut Window, cx: &mut App) {
        let change = self.state.update(cx, SplitState::end_drag);
        self.report(change, window, cx);
    }

    fn cancel(&self, window: &mut Window, cx: &mut App) {
        let change = self.state.update(cx, SplitState::cancel_drag);
        self.report(change, window, cx);
    }

    /// A touch drag: claimed when it starts on the handle, then followed until it ends.
    fn touch(&self, event: &TouchDragEvent, window: &mut Window, cx: &mut App) {
        let pointer = self.pointer(cx);
        match event.phase {
            TouchPhase::Started if pointer.is_none() => {
                let origin = self.axis.along(event.start_position);
                self.state
                    .update(cx, |state, cx| state.begin_drag(origin, Pointer::Touch, cx));
                // Claims the touch: it becomes a drag, not a tap or a scroll.
                window.prevent_default();
            }
            TouchPhase::Moved if pointer == Some(Pointer::Touch) => {
                self.drag_to(event.position, window, cx);
            }
            TouchPhase::Ended if pointer == Some(Pointer::Touch) => self.end(window, cx),
            TouchPhase::Cancelled if pointer == Some(Pointer::Touch) => self.cancel(window, cx),
            _ => {}
        }
    }
}

/// An invisible layer over the handle that, every frame, registers window-wide listeners for the
/// drag: pointer moves and the release are followed even outside the split, and a touch drag
/// that starts on the handle is claimed. While a mouse drag is in progress the resize cursor
/// stays on across the window. Listeners only act while a drag is in progress (or a touch starts
/// on the handle); there is no timer or polling.
///
/// The layer inserts its own hitbox, and a touch is claimed only when that hitbox is the one hit
/// where the touch started: an overlay drawn over the handle (a popover, a dialog) keeps it.
pub(super) fn capture(gestures: Gestures, cursor: CursorStyle) -> impl IntoElement {
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |_, hitbox, window, cx| {
            if gestures.pointer(cx) == Some(Pointer::Mouse) {
                window.set_window_cursor_style(cursor);
            }
            let moved = gestures.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if phase != DispatchPhase::Capture || moved.pointer(cx) != Some(Pointer::Mouse) {
                    return;
                }
                // The button was released outside the window: finish with the last value.
                if event.pressed_button != Some(MouseButton::Left) {
                    moved.end(window, cx);
                } else {
                    moved.drag_to(event.position, window, cx);
                }
            });
            let released = gestures.clone();
            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture
                    && event.button == MouseButton::Left
                    && released.pointer(cx) == Some(Pointer::Mouse)
                {
                    released.end(window, cx);
                }
            });
            let touched = gestures;
            window.on_mouse_event(move |event: &TouchDragEvent, phase, window, cx| {
                let wanted = match phase {
                    DispatchPhase::Bubble => {
                        event.phase == TouchPhase::Started
                            && hitbox.is_hovered_at(event.start_position, window)
                    }
                    DispatchPhase::Capture => event.phase != TouchPhase::Started,
                };
                if wanted {
                    touched.touch(event, window, cx);
                }
            });
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// An invisible layer over the whole split that measures it while it draws and records the room
/// left for the sized pane (the split's length minus the handle, in logical pixels) in the state.
/// A changed room is recorded after the frame and redraws once; an unchanged one does nothing.
pub(super) fn measure(
    state: Entity<SplitState>,
    axis: Axis,
    handle: f32,
    scale: f32,
) -> impl IntoElement {
    canvas(
        move |bounds, _, cx| {
            let length = match axis {
                Axis::Horizontal => f32::from(bounds.size.width),
                Axis::Vertical => f32::from(bounds.size.height),
            };
            let room = room(length / scale.max(f32::EPSILON), handle);
            if state.read(cx).model().room() != Some(room) {
                // Notifying while drawing schedules no frame; after it, it does.
                cx.defer(move |cx| state.update(cx, |state, cx| state.measure(room, cx)));
            }
        },
        |_, (), _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// The logical pixels a split `length` long leaves for its sized pane beside a `handle`-thick
/// handle, rounded down.
fn room(length: f32, handle: f32) -> u32 {
    let room = (length - handle).floor();
    if room.is_finite() && room > 0.0 {
        // Finite and positive; the cast saturates at `u32::MAX`.
        room as u32
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::room;

    #[test]
    fn the_room_is_the_length_minus_the_handle_rounded_down() {
        assert_eq!(room(400.0, 8.0), 392);
        assert_eq!(room(400.9, 8.0), 392);
        assert_eq!(room(4.0, 8.0), 0);
        assert_eq!(room(f32::NAN, 8.0), 0);
    }
}

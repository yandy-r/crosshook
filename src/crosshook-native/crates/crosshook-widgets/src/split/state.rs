//! [`SplitState`]: the gpui entity holding a split's [`SplitModel`] and the drag in progress.

use gpui::Context;

use super::model::{SplitChange, SplitModel};

/// What is dragging the handle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pointer {
    Mouse,
    /// A touch drag claimed through gpui's `TouchDragEvent`.
    Touch,
}

/// A drag in progress. Runtime-only: never persisted.
#[derive(Debug, Clone, Copy)]
struct Drag {
    /// Where the pointer went down, in window pixels along the split's axis.
    origin: f32,
    /// The drawn size when the drag began (0 for a collapsed pane, so it follows the pointer).
    start: u32,
    /// The model when the drag began, to tell whether the release commits anything.
    before: SplitModel,
    pointer: Pointer,
}

/// The state of one split: its [`SplitModel`] and the drag in progress. Create it once per
/// split with `cx.new(|_| SplitState::new(model))` and pass the entity to
/// [`super::Split::new`] every frame.
pub struct SplitState {
    model: SplitModel,
    drag: Option<Drag>,
}

impl SplitState {
    pub fn new(model: SplitModel) -> Self {
        Self { model, drag: None }
    }

    pub fn model(&self) -> &SplitModel {
        &self.model
    }

    /// Replaces the model (restored preferences, new limits) and drops any drag in progress. The
    /// measured room is kept.
    pub fn set_model(&mut self, mut model: SplitModel, cx: &mut Context<Self>) {
        model.set_room(self.model.room());
        self.model = model;
        self.drag = None;
        cx.notify();
    }

    /// Records the room the container leaves for the sized pane (logical pixels), measured by
    /// the view while it draws. Redraws only when the room changed.
    pub(crate) fn measure(&mut self, room: u32, cx: &mut Context<Self>) {
        if self.model.set_room(Some(room)) {
            cx.notify();
        }
    }

    /// Whether a pointer drag is in progress.
    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    pub(crate) fn drag_pointer(&self) -> Option<Pointer> {
        self.drag.map(|drag| drag.pointer)
    }

    /// Runs one committed gesture (a key, a double-click, a screen-reader step). Any drag in
    /// progress ends without its own commit: this change carries the final state. Returns the
    /// change, or `None` when nothing changed.
    pub(crate) fn apply(
        &mut self,
        gesture: impl FnOnce(&mut SplitModel) -> SplitChange,
        cx: &mut Context<Self>,
    ) -> Option<SplitChange> {
        let start = self.drag.take().map_or(self.model, |drag| drag.before);
        let change = gesture(&mut self.model);
        cx.notify();
        changed(&self.model, &start).then_some(change)
    }

    /// Starts a drag with the pointer at `origin` (window pixels along the axis).
    pub(crate) fn begin_drag(&mut self, origin: f32, pointer: Pointer, cx: &mut Context<Self>) {
        self.drag = Some(Drag {
            origin,
            start: self.model.drawn_size(),
            before: self.model,
            pointer,
        });
        cx.notify();
    }

    /// Moves the drag to `position` (window pixels along the axis). `growth` is +1 when moving
    /// toward the end grows the sized pane and -1 otherwise; `scale` is window pixels per logical
    /// pixel. Returns the live, uncommitted change, or `None` when nothing changed.
    pub(crate) fn drag_move(
        &mut self,
        position: f32,
        growth: f32,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> Option<SplitChange> {
        let drag = self.drag?;
        let before = self.model;
        let delta = (position - drag.origin) * growth / scale.max(f32::EPSILON);
        let change = self.model.drag_to(delta, drag.start);
        if !changed(&self.model, &before) {
            return None;
        }
        cx.notify();
        Some(change)
    }

    /// Ends the drag. Returns one committed change when the drag changed anything since it began,
    /// `None` otherwise (or when no drag was in progress).
    pub(crate) fn end_drag(&mut self, cx: &mut Context<Self>) -> Option<SplitChange> {
        let drag = self.drag.take()?;
        cx.notify();
        changed(&self.model, &drag.before).then_some(SplitChange {
            size: self.model.size(),
            collapsed: self.model.collapsed(),
            committed: true,
        })
    }

    /// Abandons the drag (the system cancelled a touch): restores the model from before the drag.
    /// Returns an uncommitted change back to that state when the drag had moved anything.
    pub(crate) fn cancel_drag(&mut self, cx: &mut Context<Self>) -> Option<SplitChange> {
        let drag = self.drag.take()?;
        cx.notify();
        if !changed(&self.model, &drag.before) {
            return None;
        }
        let room = self.model.room();
        self.model = drag.before;
        self.model.set_room(room);
        Some(SplitChange {
            size: self.model.size(),
            collapsed: self.model.collapsed(),
            committed: false,
        })
    }
}

/// Whether the persisted part of the model (size and collapsed flag) differs. The room is
/// runtime layout, not a change to report.
fn changed(now: &SplitModel, before: &SplitModel) -> bool {
    now.size() != before.size() || now.collapsed() != before.collapsed()
}

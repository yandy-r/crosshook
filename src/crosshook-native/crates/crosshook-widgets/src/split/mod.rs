//! [`Split`]: a resizable two-pane splitter with min/max sizes and a collapse threshold.
//!
//! # Parts
//!
//! - [`SplitModel`] (toolkit-free): the [`SplitLimits`] (logical pixels), the sized pane's size
//!   and whether it is collapsed. Every gesture is a pure method returning a [`SplitChange`].
//! - [`SplitState`] (a gpui entity): the model plus the drag in progress (runtime-only).
//! - [`Split`] (built every frame): the two panes along an [`Axis`] and a focusable handle
//!   between them. One pane is sized by the model ([`SizedPane`]); the other takes the rest.
//!
//! # Gestures
//!
//! | Input | Effect | Reported |
//! | --- | --- | --- |
//! | Drag the handle (mouse, or a touch drag claimed through gpui's `TouchDragEvent`) | Resizes live; below the collapse threshold the pane collapses | `committed: false` per move, then one `committed: true` on release if anything changed |
//! | Left/Right (horizontal) or Up/Down (vertical) on the focused handle | Moves the handle one `step` toward the start or end | `committed: true` |
//! | The arrows across the axis | Move focus as usual (not bound by the split) | — |
//! | Home / End | The sized pane's minimum / maximum | `committed: true` |
//! | Enter | Collapses or expands the pane (keeps its size) | `committed: true` |
//! | Double-click the handle | Resets to the default size, expanded | `committed: true` |
//! | Screen-reader increment / decrement | One step, growing / shrinking the sized pane | `committed: true` |
//! | Screen-reader expand / collapse (collapsible pane only) | Expands / collapses the pane, keeping its size | `committed: true` |
//!
//! A drag of a collapsed pane starts from 0, so the pane follows the pointer out of the edge and
//! expands once it passes the threshold. A cancelled touch drag restores the state from before
//! the drag. Gestures that change nothing report nothing.
//!
//! # Fitting the container
//!
//! The split measures its own length while it draws (no polling: a changed length is recorded
//! after the frame and redraws once). The room left for the sized pane, the length minus the
//! handle, lowers the effective maximum ([`SplitModel::effective_max`]): drags, arrows, End and
//! reset never set a size beyond it, so a reported size always fits. A stored size larger than
//! the room (restored from a larger window) is kept in the model and only drawn clamped, so it
//! comes back when the window grows. A touch drag is claimed only when the handle itself is hit
//! where the touch started, never through an overlay drawn over it.
//!
//! # Persistence
//!
//! The widget does no I/O. The host persists only `committed` changes, so a drag writes exactly
//! once, at its end, and restores with [`SplitModel::restore`] (which clamps a stale size).
//!
//! # Accessibility
//!
//! The handle is a `Splitter` node named by [`Split::label`], with the drawn size as its numeric
//! value (0 when collapsed), `min..=`effective maximum as its range (from 0 for a collapsible
//! pane), `expanded` plus the expand and collapse actions for a collapsible pane, and its
//! orientation (a vertical bar between side-by-side panes). It is a Tab stop in its [`Zone`].
//!
//! # Theme
//!
//! Sizes scale with the UI ([`crate::theme::Theme::scaled`]); the handle is wider in controller
//! mode. Colours are theme tokens only (the strong border at rest, the accent soft fill on hover,
//! the accent while dragging), so high contrast applies.
//!
//! # Example
//!
//! ```ignore
//! // Once, after `focus::bind_keys`:
//! split::bind_keys(cx);
//! // In the view's constructor:
//! let limits = SplitLimits { min: 200, max: 600, default: 320, collapse_threshold: 120, step: 16 };
//! let state = cx.new(|_| SplitState::new(SplitModel::restore(limits, saved.size, saved.collapsed)));
//! // In render:
//! Split::new("library.split", &self.split, Axis::Horizontal)
//!     .label("Library list width")
//!     .on_change(|change, _, cx| if change.committed { save_pane(change, cx) })
//!     .first(list)
//!     .second(detail)
//!     .build(&mut self.focus, window, cx)
//! ```
//!
//! `examples/split_gallery.rs` opens a live demo.
//!
//! [`Zone`]: crate::focus::Zone

use gpui::{actions, App, KeyBinding};

mod input;
mod model;
mod state;
mod view;

pub use model::{SplitChange, SplitLimits, SplitModel};
pub use state::SplitState;
pub use view::{Axis, SizedPane, Split};

#[cfg(test)]
mod tests;

actions!(
    crosshook_split,
    [
        /// Left (horizontal) or Up (vertical): the handle one step toward the start.
        TowardStart,
        /// Right (horizontal) or Down (vertical): the handle one step toward the end.
        TowardEnd,
        /// Home: the sized pane's minimum size.
        ToMin,
        /// End: the sized pane's maximum size.
        ToMax,
        /// Enter: collapse or expand the sized pane.
        ToggleCollapse,
    ]
);

/// Key context of the element wrapping a split's handle. It sits between the focus layer's root
/// and the handle, so its keys win over the layer's while the handle is focused.
const CONTEXT: &str = "CrosshookSplit";

/// Binds the split keys: the arrows along the axis, Home, End and Enter. Call once per app,
/// after [`crate::focus::bind_keys`] (later bindings win at the same depth).
pub fn bind_keys(cx: &mut App) {
    let horizontal = format!("{CONTEXT} && horizontal");
    let vertical = format!("{CONTEXT} && vertical");
    cx.bind_keys([
        KeyBinding::new("left", TowardStart, Some(horizontal.as_str())),
        KeyBinding::new("right", TowardEnd, Some(horizontal.as_str())),
        KeyBinding::new("up", TowardStart, Some(vertical.as_str())),
        KeyBinding::new("down", TowardEnd, Some(vertical.as_str())),
        KeyBinding::new("home", ToMin, Some(CONTEXT)),
        KeyBinding::new("end", ToMax, Some(CONTEXT)),
        KeyBinding::new("enter", ToggleCollapse, Some(CONTEXT)),
    ]);
}

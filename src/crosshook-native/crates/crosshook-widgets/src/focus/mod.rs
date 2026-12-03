//! The focus layer: focus on every control, zones with per-route memory, spatial (arrow / D-pad)
//! navigation and modal scoping, for keyboard and Steam Deck use.
//!
//! gpui already has real focus (`FocusHandle`, Tab stops, `focus_visible`). This layer adds what
//! gpui lacks, in two parts:
//!
//! - **The model, toolkit-free.** [`FocusZones`] works on [`FocusItem`] lists ([`geometry`],
//!   [`item`], [`zones`]). It handles:
//!   - Tab order and spatial moves, scored as distance along the key plus 2× the offset across (a tie-break when in line)
//!     it ([`geometry::score`]);
//!   - hand-off at zone edges and wrap within a zone;
//!   - Home and End, and F6 zone cycling;
//!   - focus memory per zone and route, and modal traps;
//!   - skipping disabled controls.
//! - **The gpui layer.** [`FocusLayer`], [`Focusable`] and the actions and [`bind_keys`]
//!   ([`layer`], [`focusable`]) do three things:
//!   - register each control's bounds during prepaint;
//!   - map keys to moves;
//!   - focus the matching gpui handle and draw the ring.
//!
//! The model never inspects styles or the element tree. Each control reports its own bounds once
//! per frame, so a move costs O(n) in the visible focusables with no layout work. A move among
//! 500 focusables takes well under a millisecond (`a_move_among_500_focusables_stays_under_a_millisecond`).
//!
//! [`Focusable`] is one generic wrapper; the control kind is its [`Role`]. A GPUI Kit widget that
//! owns a focus handle (a text input, a select) is wrapped with [`Focusable::handle`] and keeps
//! its own keys (a select's arrows, a slider's steps).
//!
//! Every [`Focusable`] carries an [`A11y`] role and label for the accessibility tree (M1-51).
//! Focus memory is runtime-only and never persisted.
//!
//! # Example
//!
//! ```ignore
//! fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
//!     self.focus.begin_frame(window, cx);
//!     let save = Focusable::new("profile.save", Zone::Content, A11y::new(Role::Button, "Save"), label("Save"))
//!         .on_activate(|_, _| save_profile())
//!         .build(&mut self.focus, window, cx);
//!     self.focus.install(div().child(save), |view: &mut Self| &mut view.focus, cx)
//! }
//! ```

pub mod focusable;
pub mod geometry;
pub mod item;
pub mod layer;
mod registry;
mod scroll;
pub mod zones;

pub use focusable::{FocusRing, Focusable};
pub use geometry::{Dir, Rect};
pub use item::{A11y, FocusId, FocusItem, ModalSection, ModalZone, Role, RouteKey, Zone};
pub use layer::{
    bind_keys, FocusDown, FocusLayer, FocusUp, Nav, ACTIVATE_CONTEXT, KEY_CONTEXT, STEP_CONTEXT,
};
pub use zones::FocusZones;

#[cfg(test)]
mod gpui_tests;
#[cfg(test)]
mod scroll_tests;

//! The accessibility layer (M1-51, ADR-0006 condition C4): what each widget reports to screen
//! readers through gpui's AccessKit integration (`accesskit_unix`, AT-SPI on Linux), and the
//! live-region [`Announcer`].
//!
//! - **Names, roles and state.** Every [`crate::focus::Focusable`] reports its
//!   [`A11y`](crate::focus::A11y) role and
//!   label, its [`A11yState`] (checked, expanded, selected, value, numeric range, description, list position)
//!   and, when disabled, a disabled node. gpui adds the actions: `Click` for a control that
//!   activates, `Focus` for one that takes focus, and the focusable adds `Increment` and
//!   `Decrement` for a stepper.
//! - **Field descriptions.** GPUI Kit's text input node takes no description, so a text field
//!   given one speaks it through the installed announcer when it takes focus (`description.rs`).
//! - **Toggles.** AccessKit's AT-SPI adapter maps no expanded state, so an activated control
//!   that reports one speaks its new state through the installed announcer ([`expanded`]).
//! - **Announcements.** One [`Announcer`] per window, with a polite and an assertive region, de-
//!   duplication and rate limiting ([`live`]). Announcing never moves focus. The overlay host's
//!   toasts and alerts speak through it (`Overlays::with_announcer`).
//! - **Containers.** Modal dialogs are marked modal; a [`crate::r#virtual::LogView`] is a named
//!   list whose drawn lines are its items, with the cursor line as the active descendant;
//!   [`LogA11y`] describes a static log as a `Role::Log` node with a row per visible line; cards
//!   are `Role::ListItem` focusables with a position.
//!
//! The tree is runtime-only and never persisted.

mod announcer;
#[cfg(any(test, feature = "test-support"))]
pub mod audit;
pub(crate) mod description;
pub mod expanded;
pub mod live;
mod log;
mod region;
pub(crate) mod state;

#[cfg(any(test, feature = "gallery"))]
pub mod gallery;
#[cfg(any(test, feature = "test-support"))]
pub mod snapshot;
#[cfg(test)]
mod tests;

pub use announcer::Announcer;
pub use expanded::install_expanded_announcer;
pub use live::{LiveConfig, LiveMessage, Outcome};
#[cfg(any(test, feature = "gallery"))]
pub(crate) use log::rect_from_bounds;
pub use log::{LogA11y, LogRow, MAX_ROW_CHARS};
pub use region::Region;
pub use state::{with_disabled, A11yState, Range};

#[cfg(all(any(test, feature = "test-support"), crosshook_gpui_legacy))]
use gpui::accesskit::Tree as TreeInfo;
#[cfg(all(any(test, feature = "test-support"), not(crosshook_gpui_legacy)))]
use gpui::accesskit::TreeInfo;

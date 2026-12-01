//! The triggers: wrappers a view puts around a control so an overlay opens for it. Unlike the
//! views in [`crate::overlay::view`], they talk to the host through [`crate::overlay::Overlays`].
//!
//! - [`context_menu`]: opens a menu on a right click, Shift+F10 or the Menu key.
//! - [`tooltip`]: shows a tooltip on hover (keyboard focus is handled by the host).

pub(super) mod context_menu;
pub(super) mod tooltip;

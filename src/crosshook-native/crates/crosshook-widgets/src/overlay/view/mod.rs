//! The overlay views: the gpui elements that draw the overlay models.
//!
//! - [`modal`]: the backdrop and centred surface of a modal, and the spec and content types a
//!   modal is opened with.
//! - [`dialog`]: the confirm and alert dialogs, the content of a modal.
//! - [`menu`]: the context-menu and popover surfaces.
//! - [`toast`]: the toast region.
//! - [`tooltip`]: the tooltip bubble.
//!
//! Views take plain data and report intent through callbacks; they never reach into the host. The
//! wrappers that do (context menu, tooltip) live in [`crate::overlay::triggers`].

pub mod dialog;
pub mod menu;
pub mod modal;
pub mod toast;
pub mod tooltip;

//! The overlay views: the gpui elements that draw the overlay models.
//!
//! - [`modal`]: the backdrop and centred surface of a modal, and the spec and content types a
//!   modal is opened with.
//! - [`dialog`]: the confirm and alert dialogs, the content of a modal.
//! - [`menu`]: the context-menu and popover surfaces.
//! - [`listbox`]: the specs of a list box, an open select's list on the menu surface.
//! - [`toast`]: the toast region.
//! - [`tooltip`]: the tooltip bubble.
//!
//! Views take plain data and report intent through callbacks; they never reach into the host. The
//! wrappers that do (context menu, tooltip) live in [`crate::overlay::triggers`].

pub(super) mod dialog;
pub(crate) mod listbox;
pub(super) mod menu;
pub(crate) mod menu_item;
mod menu_search;
pub(super) mod modal;
pub(super) mod toast;
pub(super) mod tooltip;

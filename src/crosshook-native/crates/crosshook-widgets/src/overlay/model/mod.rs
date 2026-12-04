//! The overlay models: pure state with no toolkit types.
//!
//! - [`stack`]: the stack of open modals, dialogs, popovers and menus ([`OverlayStack`]).
//! - [`toasts`]: the toast queue.
//! - [`tooltip`]: the tooltip delay and trigger model.
//!
//! Each model returns what changed, so the view applies it without diffing, and none of them
//! reads a clock: time is an explicit `Instant` input.

mod stack;
pub(super) mod toasts;
mod tooltip;

pub use stack::{
    Closed, DialogRole, DismissPolicy, DismissReason, ModalId, OverlayEntry, OverlayId,
    OverlayKind, OverlayStack, MAX_DEPTH,
};
pub use toasts::{Severity, ToastAction, ToastCloseReason, ToastId, ToastQueue, ToastSpec};
pub use tooltip::{TooltipModel, TooltipTrigger, TOOLTIP_DELAY};

#[cfg(test)]
mod tests;

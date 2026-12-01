#![forbid(unsafe_code)]
//! The overlay layer: a modal stack, toasts, popovers and context menus, a tooltip, and confirm
//! and alert dialogs, for keyboard, mouse and Steam Deck use.
//!
//! The layer follows the split of the focus layer ([`crate::focus`]), in two parts:
//!
//! - **The model, toolkit-free.** Pure state with explicit `Instant` inputs, tested without a
//!   window: [`placement`] (edge-collision placement of a popover or tooltip), [`keys`] (the
//!   action and context names), [`Confirmation`] and [`Resolver`] (the answer to a confirm), and
//!   [`Politeness`] and [`Announcer`] (the screen-reader seam).
//! - **The gpui layer.** Views and the host that draw the models: surfaces drawn with `deferred`
//!   from the root view, focus trap and restore through [`crate::focus::FocusLayer`], and [`motion`]
//!   for the one enter animation.
//!
//! # Layering
//!
//! Overlays are drawn with `deferred(child).with_priority(n)`; equal priorities paint in call
//! order. The bands are fixed:
//!
//! | Band | Priority | Holds |
//! | --- | --- | --- |
//! | Modals | `1 + i` | The `i`-th open modal, dialog, menu or popover, bottom to top |
//! | Toasts | `900` | The toast region, above every modal |
//! | Tooltip | `1000` | The tooltip bubble, above everything |
//!
//! # Wiring
//!
//! The root view owns a [`crate::focus::FocusLayer`] and an [`Overlays`], and:
//!
//! 1. calls [`Overlays::attach`] once when it is built;
//! 2. in `render`, builds the base UI and adds [`Overlays::render`] as its last child;
//! 3. wraps its root element with `FocusLayer::install` and then [`Overlays::install`] (the order
//!    matters: both set the key context, and the overlay one repeats the focus context).
//!
//! # Rules
//!
//! - **Top-only dismissal.** Escape, the gamepad's B and an outside click close only the topmost
//!   overlay. A lower overlay never reacts while another is above it.
//! - **Fail closed.** Every confirm resolves to a `bool`, and every path except an armed
//!   affirmative button resolves `false`: Escape, B, Cancel, a full stack, a dropped host and a
//!   closed window. An outside click does nothing on a confirm. Return never triggers a
//!   destructive action, and every confirm opens focused on Cancel.
//! - **No idle timers.** A toast, a tooltip delay or a confirm arming delay schedules one
//!   timer on gpui's executor clock and cancels it by dropping the task. Nothing ticks or polls
//!   while idle, and nothing reads `Instant::now()`.
//! - **Enter-only motion.** Modals, menus and popovers animate in through [`motion::enter`] and
//!   never out; toasts and tooltips appear at once. Under reduced motion everything draws its
//!   final state at once.
//! - **Path-free text.** Toast and alert text never contains a filesystem path or a raw error
//!   string; callers pass fixed, user-safe wording, and untrusted text goes through
//!   [`crate::text::one_line`].
//!
//! Overlay state is runtime-only and never persisted.

pub mod announcer;
pub mod confirmation;
#[cfg(test)]
mod gpui_tests;
mod host;
mod install;
pub mod keys;
pub mod model;
pub mod motion;
pub mod placement;
pub mod positioned;
pub mod view;

pub use announcer::{Announcer, Politeness, SilentAnnouncer};
pub use confirmation::{pair as confirmation_pair, Confirmation, Resolver};
pub use host::{Overlays, WeakOverlays};
pub use keys::{
    bind_keys, CloseMenu, DismissOverlay, DismissOverlayBack, OpenContextMenu,
    CONTEXT_MENU_CONTEXT, MENU_CONTEXT, OVERLAY_CONTEXT,
};
pub use model::{
    Closed, DialogRole, DismissPolicy, DismissReason, ModalId, OverlayEntry, OverlayId,
    OverlayKind, OverlayStack, MAX_DEPTH,
};
pub use model::{Severity, ToastAction, ToastId, ToastSpec, TooltipTrigger};
pub use placement::{AnchorTarget, Placement};
pub use view::context_menu::context_menu;
pub use view::dialog::{AlertSpec, ConfirmSpec};
pub use view::menu::{MenuItem, SelectFn};
pub use view::modal::{ContentFn, DismissFn, ModalCx, ModalSpec, BACKDROP, DEFAULT_MODAL_LABEL};
pub use view::tooltip::Tooltip;

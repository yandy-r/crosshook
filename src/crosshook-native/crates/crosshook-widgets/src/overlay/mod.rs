#![forbid(unsafe_code)]
//! The overlay layer: a modal stack, toasts, popovers and context menus, a tooltip, and confirm
//! and alert dialogs, for keyboard, mouse and Steam Deck use.
//!
//! The layer follows the split of the focus layer ([`crate::focus`]), in two parts:
//!
//! - **The model, toolkit-free.** Pure state with explicit `Instant` inputs, tested without a
//!   window: `model` ([`OverlayStack`], [`ToastQueue`], [`TooltipModel`]), `placement`
//!   (edge-collision placement of a popover or tooltip) and [`Confirmation`] / [`Resolver`] (the
//!   answer to a confirm).
//! - **The gpui layer.** The host (`host`, [`Overlays`]) and its root-view wiring (`install`),
//!   the views it draws with `deferred`, the triggers that open overlays for a control,
//!   `positioned` placement, the keys and their bindings, `motion` for the one enter
//!   animation, and the [`Announcer`] interface to the screen reader. Focus trap and restore
//!   go through [`crate::focus::FocusLayer`].
//!
//! # Layering
//!
//! Overlays are drawn with `deferred(child).with_priority(n)`; equal priorities paint in call
//! order. The bands are fixed:
//!
//! | Band | Priority | Holds |
//! | --- | --- | --- |
//! | Modals | `1 + i` | The `i`-th open modal, dialog, menu, list box or popover, bottom to top |
//! | Toasts | `900` without a modal | The toast region, between the topmost modal’s backdrop and surface when a modal is open |
//! | Tooltip | `1000` | The tooltip bubble, above everything |
//!
//! # Wiring
//!
//! The root view owns a [`crate::focus::FocusLayer`] and an [`Overlays`], and:
//!
//! 1. calls [`Overlays::attach`] once when it is built (this also records the overlays as the
//!    window's, so a widget can find them with [`Overlays::for_window`]: a
//!    [`crate::form::Select`] opens its list there);
//! 2. in `render`, builds the base UI and adds [`Overlays::render`] as its last child;
//! 3. calls [`crate::focus::FocusLayer::install`] and [`Overlays::install`] on the same root.
//!
//! # Rules
//!
//! - **Top-only dismissal.** Escape, the gamepad's B and an outside click close only the topmost
//!   overlay. A lower overlay never reacts while another is above it.
//! - **Owner-handled dismissal.** A modal opened with [`ModalSpec::on_dismiss_request`] does not
//!   close on Escape, the gamepad's B or an outside click its policy honours: the hook runs
//!   (deferred) and the owner closes the modal or changes its content. Programmatic, action and
//!   cancel dismissals still close it.
//! - **Fail closed.** Every confirm resolves to a `bool`, and every path except an armed
//!   affirmative button resolves `false`: Escape, B, Cancel, a full stack, a dropped host and a
//!   closed window. An outside click does nothing on a confirm. Every confirm opens focused on
//!   Cancel, so Return answers `false` unless the user moved to an armed Confirm.
//! - **No idle timers.** The toasts and the tooltip delay each schedule one timer on gpui's
//!   executor clock and cancel it by dropping the task. Each confirm schedules one redraw when
//!   its arming delay elapses. Nothing ticks or polls while idle.
//! - **Enter-only motion.** Modals, menus and popovers animate in through `motion::enter` and
//!   never out; toasts and tooltips appear at once. Under reduced motion everything draws its
//!   final state at once.
//! - **Path-free text.** Toast and alert text never contains a filesystem path or a raw error
//!   string; callers pass fixed, user-safe wording, and untrusted text goes through
//!   [`crate::text::one_line`].
//!
//! Overlay state is runtime-only and never persisted.

mod announcer;
mod confirmation;
#[cfg(test)]
mod gpui_tests;
mod host;
mod install;
mod keys;
mod model;
mod motion;
mod placement;
mod positioned;
mod triggers;
mod view;

const MAX_TITLE_CHARS: usize = 120;

pub use announcer::{Announcer, Politeness, SilentAnnouncer};
pub use confirmation::{pair as confirmation_pair, Confirmation, DialogOutcome, Resolver};
pub use host::{Overlays, WeakOverlays};
pub use keys::{
    bind_keys, CloseMenu, DismissOverlay, DismissOverlayBack, OpenContextMenu,
    CONTEXT_MENU_CONTEXT, MENU_CONTEXT, OVERLAY_CONTEXT,
};
pub use model::{
    Closed, DialogRole, DismissPolicy, DismissReason, ModalId, OverlayEntry, OverlayId,
    OverlayKind, OverlayStack, TooltipModel, MAX_DEPTH,
};
pub use model::{
    Severity, ToastAction, ToastCloseReason, ToastId, ToastQueue, ToastSpec, TooltipTrigger,
    TOOLTIP_DELAY,
};
pub use placement::{Align, AnchorTarget, Placement, Side};
pub use triggers::context_menu::context_menu;
pub use triggers::tooltip::Tooltip;
pub use view::dialog::{AlertSpec, ConfirmSpec, CONFIRM_ARM_DELAY};
pub use view::listbox::{ListboxOption, ListboxSpec};
pub use view::menu::{SelectFn, MENU_SURFACE};
pub use view::menu_item::{MenuItem, MAX_MENU_ITEMS};
pub use view::modal::{
    ContentFn, DismissFn, DismissRequestFn, ModalCx, ModalSpec, BACKDROP, DEFAULT_MODAL_LABEL,
    MODAL_SURFACE,
};

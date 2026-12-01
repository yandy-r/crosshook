//! The [`Overlays`] handle: the consumer API for modals, confirms and alerts, menus and popovers.
//! Toast and tooltip calls live in `timers.rs` next to their timers.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{AnyElement, App, AppContext as _, Entity, WeakEntity, Window};

use super::{Ask, OverlayHost, ResultFn, ThenFn};
use crate::focus::FocusLayer;
use crate::overlay::announcer::Announcer;
use crate::overlay::confirmation::{pair as confirmation_pair, Confirmation, Resolver};
use crate::overlay::model::{DismissReason, ModalId, OverlayId, ToastQueue};
use crate::overlay::placement::{AnchorTarget, Placement};
use crate::overlay::view::dialog::{alert_content, confirm_content, AlertSpec, ConfirmSpec};
use crate::overlay::view::menu::{focusable_ids, MenuItem, SelectFn};
use crate::overlay::view::modal::{ContentFn, ModalCx, ModalSpec};

/// The handle to one window's overlays: modals, confirms and alerts, menus and popovers, toasts
/// and tooltips. It is cheap to clone, so the root view holds one and passes it to child views.
///
/// # Wiring
///
/// The root view owns a [`FocusLayer`] and an `Overlays`, and:
///
/// 1. calls [`Overlays::attach`] once when it is built, to keep the focus layer in lockstep;
/// 2. in `render`, builds the base UI, then adds [`Overlays::render`] as a last child;
/// 3. wraps its root with [`FocusLayer::install`] and then [`Overlays::install`]. The overlay
///    context joins the focus context, so the order matters: `FocusLayer::install` sets the
///    context, and `Overlays::install` replaces it with both.
///
/// Open every modal through `Overlays`, never directly on the [`FocusLayer`]: the layer's modal
/// depth must equal the stack depth, and a debug build asserts it.
///
/// Text passed to toasts and alerts must be path-free. Every spec is flattened to one line again
/// when it reaches `Overlays`, so a field set directly is sanitized too.
///
/// A closure stored in the host (`on_toast_action`, a menu's `on_select`, `confirm_then`'s
/// `then`, `ModalSpec::on_dismiss`, and the `content` of `open_modal` and `open_popover`) must
/// not capture an `Overlays`: that is a cycle that keeps the host alive and its pending confirms
/// unresolved. Capture [`Overlays::downgrade`] instead. Likewise, a task that awaits a confirm
/// should hold only the [`Confirmation`]: call [`Overlays::confirm`] first, then move the
/// `Confirmation` into the task, so closing the window still answers it `false`.
#[derive(Clone)]
pub struct Overlays(pub(in crate::overlay) Entity<OverlayHost>);

/// A handle to a window's overlays that does not keep them alive; see [`Overlays::downgrade`].
#[derive(Clone)]
pub struct WeakOverlays(WeakEntity<OverlayHost>);

impl WeakOverlays {
    /// The strong handle, or `None` once the host is gone.
    pub fn upgrade(&self) -> Option<Overlays> {
        self.0.upgrade().map(Overlays)
    }
}

impl Overlays {
    /// A handle that does not keep the host alive, for closures the host stores.
    pub fn downgrade(&self) -> WeakOverlays {
        WeakOverlays(self.0.downgrade())
    }

    /// Creates the host for one window.
    pub fn new(cx: &mut App) -> Self {
        Self(cx.new(|_| OverlayHost::new()))
    }

    /// Announces toasts and alerts through `announcer` instead of the silent default.
    #[must_use]
    pub fn with_announcer(self, announcer: impl Announcer + 'static, cx: &mut App) -> Self {
        self.0
            .update(cx, |host, _| host.announcer = Rc::new(announcer));
        self
    }

    /// Shows at most `max` toasts at once (at least one). Call before the first toast: it starts
    /// an empty queue.
    #[must_use]
    pub fn with_max_toasts(self, max: usize, cx: &mut App) -> Self {
        self.0
            .update(cx, |host, _| host.toasts = ToastQueue::new(max));
        self
    }

    /// Opens a modal on top and returns its id, or `None` (opening nothing) when the stack is full.
    ///
    /// `content` runs inside the root view's `render` on every frame, with the modal's
    /// [`ModalCx`] and the frame's [`FocusLayer`]; build controls with [`ModalCx::focusable`].
    #[must_use = "`None` means the stack was full and nothing opened"]
    pub fn open_modal(
        &self,
        spec: ModalSpec,
        content: impl Fn(&ModalCx, &mut FocusLayer, &mut Window, &mut App) -> AnyElement + 'static,
        cx: &mut App,
    ) -> Option<ModalId> {
        let content: ContentFn = Rc::new(content);
        let spec = spec.sanitized();
        self.0
            .update(cx, |host, cx| host.open_modal(spec, content, None, cx))
    }

    /// Closes `id` and everything above it, top first, each resolving `false`. An unknown or
    /// closed id does nothing.
    pub fn close(&self, id: OverlayId, cx: &mut App) {
        self.0.update(cx, |host, cx| {
            host.close_with(id, DismissReason::Programmatic, cx);
        });
    }

    /// Closes the topmost overlay for `reason` when its policy honours it. Returns whether it
    /// closed.
    pub fn dismiss_top(&self, reason: DismissReason, cx: &mut App) -> bool {
        self.0.update(cx, |host, cx| host.dismiss_top(reason, cx))
    }

    /// Whether `id` is open.
    pub fn is_open(&self, id: OverlayId, cx: &App) -> bool {
        self.0.read(cx).stack.contains(id)
    }

    /// How many overlays are open.
    pub fn depth(&self, cx: &App) -> usize {
        self.0.read(cx).stack.depth()
    }

    /// Opens a confirm dialog, focused on Cancel. The future resolves `true` only when an armed
    /// Confirm is activated; Escape, Cancel, [`Overlays::close`], a full stack and a dropped host
    /// all resolve `false`.
    pub fn confirm(&self, spec: ConfirmSpec, cx: &mut App) -> Confirmation {
        let (confirmation, resolver) = confirmation_pair();
        self.open_ask(spec, Some(resolver), None, cx);
        confirmation
    }

    /// Opens a confirm dialog and runs `then` with its answer once it has closed and focus is
    /// restored. Returns the dialog's id, or `None` when the stack is full (`then` never runs).
    /// `then` is also dropped without running when the host is dropped while the dialog is open,
    /// so do not rely on it for cleanup; await [`Overlays::confirm`] for an answer on every path.
    #[must_use = "`None` means the stack was full and nothing opened"]
    pub fn confirm_then(
        &self,
        spec: ConfirmSpec,
        cx: &mut App,
        then: impl FnOnce(bool, &mut Window, &mut App) + 'static,
    ) -> Option<ModalId> {
        self.open_ask(spec, None, Some(Box::new(then)), cx)
    }

    /// Opens an alert dialog with one OK button. The future resolves `true` when OK is activated
    /// and `false` for every other way it closes.
    pub fn alert(&self, spec: AlertSpec, cx: &mut App) -> Confirmation {
        let (confirmation, resolver) = confirmation_pair();
        let spec = spec.sanitized();
        let modal = spec.modal_spec();
        let ask = Ask {
            resolver: Some(resolver),
            then: None,
            answer: false,
        };
        self.open_dialog(modal, ask, cx, |on_result| alert_content(spec, on_result));
        confirmation
    }

    /// Opens a popover on the `placement` side of `anchor`, or `None` when the stack is full. A
    /// press outside closes it when `spec.dismiss` allows.
    #[must_use = "`None` means the stack was full and nothing opened"]
    pub fn open_popover(
        &self,
        anchor: AnchorTarget,
        placement: Placement,
        spec: ModalSpec,
        content: impl Fn(&ModalCx, &mut FocusLayer, &mut Window, &mut App) -> AnyElement + 'static,
        cx: &mut App,
    ) -> Option<OverlayId> {
        let content: ContentFn = Rc::new(content);
        let spec = spec.sanitized();
        self.0.update(cx, |host, cx| {
            host.open_popover(anchor, placement, spec, content, cx)
        })
    }

    /// Opens a menu at `anchor`, replacing any menu on top, or `None` (opening nothing) when the
    /// stack is full or no item is enabled. `on_select` runs with the chosen item's id after the
    /// menu has closed and focus is restored to the opener.
    #[must_use = "`None` means nothing opened: a full stack, or no enabled item"]
    pub fn open_menu(
        &self,
        anchor: AnchorTarget,
        items: Vec<MenuItem>,
        on_select: impl Fn(&str, &mut Window, &mut App) + 'static,
        cx: &mut App,
    ) -> Option<OverlayId> {
        let on_select: SelectFn = Rc::new(on_select);
        let items: Vec<MenuItem> = items.into_iter().map(MenuItem::sanitized).collect();
        // A menu with nothing to choose would hold no focus, so Tab could not close it.
        if focusable_ids(&items).is_empty() {
            return None;
        }
        self.0.update(cx, |host, cx| {
            host.open_menu(anchor, Rc::from(items), on_select, cx)
        })
    }

    fn open_ask(
        &self,
        spec: ConfirmSpec,
        resolver: Option<Resolver>,
        then: Option<ThenFn>,
        cx: &mut App,
    ) -> Option<ModalId> {
        let opened_at = cx.background_executor().now();
        let spec = spec.sanitized();
        let modal = spec.modal_spec();
        let ask = Ask {
            resolver,
            then,
            answer: false,
        };
        self.open_dialog(modal, ask, cx, |on_result| {
            confirm_content(spec, opened_at, on_result)
        })
    }

    /// Opens `modal` with the content `build` makes from the dialog's result callback. The
    /// callback holds a weak handle: the content lives in the host.
    fn open_dialog(
        &self,
        modal: ModalSpec,
        ask: Ask,
        cx: &mut App,
        build: impl FnOnce(ResultFn) -> ContentFn,
    ) -> Option<ModalId> {
        let id = Rc::new(Cell::new(None::<OverlayId>));
        let host = self.0.downgrade();
        let slot = Rc::clone(&id);
        let on_result: ResultFn = Rc::new(move |answer, _window, cx| {
            let (Some(id), Some(host)) = (slot.get(), host.upgrade()) else {
                return;
            };
            host.update(cx, |host, cx| host.answer(id, answer, cx));
        });
        let content = build(on_result);
        let opened = self.0.update(cx, |host, cx| {
            host.open_modal(modal, content, Some(ask), cx)
        });
        id.set(opened);
        opened
    }
}

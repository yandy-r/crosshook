//! The [`Overlays`] handle: the consumer API for modals, confirms and alerts, menus and popovers.
//! Toast and tooltip calls live in `notifications.rs` next to their timers.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{AnyElement, App, AppContext as _, Entity, SharedString, WeakEntity, Window};

use super::{Ask, OverlayHost, ThenFn};
use crate::focus::FocusLayer;
use crate::overlay::announcer::Announcer;
use crate::overlay::confirmation::{
    pair as confirmation_pair, Confirmation, DialogOutcome, Resolver,
};
use crate::overlay::model::{DismissReason, ModalId, OverlayId};
use crate::overlay::placement::{AnchorTarget, Placement};
use crate::overlay::view::dialog::{
    alert_content, confirm_content, AlertSpec, ConfirmSpec, ResultFn, CONFIRM_ARM_DELAY,
};
use crate::overlay::view::listbox::{option_index, ListboxSpec, LISTBOX_LABEL};
use crate::overlay::view::menu::MENU_LABEL;
use crate::overlay::view::modal::{ContentFn, ModalCx, ModalSpec};
use crate::overlay::{MenuItem, MAX_MENU_ITEMS, MAX_TITLE_CHARS};

/// The handle to one window's overlays: modals, confirms and alerts, menus and popovers, toasts
/// and tooltips. It is cheap to clone, so the root view holds one and passes it to child views.
///
/// See the [overlay module](crate::overlay) for root-view wiring.
///
/// Host callbacks and content builders that need to use overlays should capture
/// [`Overlays::downgrade`] to avoid keeping their own host alive. Likewise, a task that awaits a confirm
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
    /// with an empty queue.
    #[must_use]
    pub fn with_max_toasts(self, max: usize, cx: &mut App) -> Self {
        self.0
            .update(cx, |host, _| host.toasts.configure_limit(max));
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
    /// closed. A modal with a [`ModalSpec::on_dismiss_request`] hook stays open and the hook runs
    /// instead, so this returns `false`.
    pub fn dismiss_top(&self, reason: DismissReason, cx: &mut App) -> bool {
        self.0.update(cx, |host, cx| host.dismiss_top(reason, cx))
    }

    /// Whether `id` is open.
    pub fn is_open(&self, id: OverlayId, cx: &App) -> bool {
        self.0.read(cx).stack.contains(id)
    }

    /// Whether `id` is the topmost open overlay, so [`Overlays::close`] on it closes nothing else.
    pub fn is_top(&self, id: OverlayId, cx: &App) -> bool {
        self.0
            .read(cx)
            .stack
            .top()
            .is_some_and(|entry| entry.id == id)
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
        self.confirm_then_with_reason(spec, cx, move |outcome, window, cx| {
            then(outcome.answer, window, cx);
        })
    }

    /// Like [Self::confirm_then], with the reason the dialog closed alongside its answer.
    #[must_use = "`None` means the stack was full and nothing opened"]
    pub fn confirm_then_with_reason(
        &self,
        spec: ConfirmSpec,
        cx: &mut App,
        then: impl FnOnce(DialogOutcome, &mut Window, &mut App) + 'static,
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
            arm_timer: None,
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
    /// stack is full, the menu exceeds [MAX_MENU_ITEMS], or no item is enabled. `on_select` runs with the chosen item's id after the
    /// menu has closed and focus is restored to the opener.
    #[must_use = "`None` means nothing opened: a full stack, or no enabled item"]
    pub fn open_menu(
        &self,
        anchor: AnchorTarget,
        items: Vec<MenuItem>,
        on_select: impl Fn(&str, &mut Window, &mut App) + 'static,
        cx: &mut App,
    ) -> Option<OverlayId> {
        self.open_menu_named(anchor, MENU_LABEL, items, on_select, cx)
    }

    /// Opens a menu with an accessible name that identifies its target.
    #[must_use = "`None` means nothing opened: a full stack, or no enabled item"]
    pub fn open_menu_named(
        &self,
        anchor: AnchorTarget,
        label: impl Into<SharedString>,
        items: Vec<MenuItem>,
        on_select: impl Fn(&str, &mut Window, &mut App) + 'static,
        cx: &mut App,
    ) -> Option<OverlayId> {
        // A menu with nothing to choose would hold no focus, so Tab could not close it.
        if items.len() > MAX_MENU_ITEMS || !items.iter().any(MenuItem::is_enabled) {
            return None;
        }
        let label = label.into();
        let label = crate::text::one_line(&label, MAX_TITLE_CHARS);
        let label = if label.is_empty() {
            SharedString::new_static(MENU_LABEL)
        } else {
            label.into()
        };
        self.0.update(cx, |host, cx| {
            host.open_menu(anchor, label, items, Rc::new(on_select), cx)
        })
    }

    /// Opens a list box (an open select's list) at `anchor`, replacing any menu on top, or `None`
    /// (opening nothing) when the stack is full, it has more than [MAX_MENU_ITEMS] options, or no
    /// option is enabled.
    ///
    /// Focus moves into the overlay zone on `spec.highlighted` (else the first enabled option)
    /// and returns to the opener when the list closes. Arrows, Home, End and letters move between
    /// the enabled options; Enter, Space or the gamepad's A picks; Tab, Escape, B and a press
    /// outside close without a pick. `on_pick` runs with the picked option's index after the list
    /// has closed and focus is restored. Unlike a menu's, its closes are not reported to
    /// [`Overlays::on_menu_closed`].
    #[must_use = "`None` means nothing opened: a full stack, too many options, or none enabled"]
    pub fn open_listbox(
        &self,
        anchor: AnchorTarget,
        spec: ListboxSpec,
        on_pick: impl Fn(usize, &mut Window, &mut App) + 'static,
        cx: &mut App,
    ) -> Option<OverlayId> {
        if spec.options.len() > MAX_MENU_ITEMS || spec.options.iter().all(|o| o.disabled) {
            return None;
        }
        let label = crate::text::one_line(&spec.label, MAX_TITLE_CHARS);
        let label = if label.is_empty() {
            SharedString::new_static(LISTBOX_LABEL)
        } else {
            label.into()
        };
        let spec = ListboxSpec { label, ..spec };
        let on_select = move |item: &str, window: &mut Window, cx: &mut App| {
            if let Some(index) = option_index(item) {
                on_pick(index, window, cx);
            }
        };
        self.0.update(cx, |host, cx| {
            host.open_listbox(anchor, spec, Rc::new(on_select), cx)
        })
    }

    /// Reports each menu close with its overlay id and reason, after its focus scope closes.
    /// Replaces the previous handler.
    pub fn on_menu_closed(
        &self,
        handler: impl Fn(OverlayId, DismissReason, &mut Window, &mut App) + 'static,
        cx: &mut App,
    ) {
        self.0
            .update(cx, |host, _| host.on_menu_closed = Some(Rc::new(handler)));
    }

    #[cfg(test)]
    pub(crate) fn menu_bounds(&self, id: OverlayId, cx: &App) -> gpui::Bounds<gpui::Pixels> {
        match self.0.read(cx).entries.get(&id) {
            Some(super::EntryContent::Menu { view, .. }) => view.scroll.bounds(),
            _ => panic!("expected an open menu"),
        }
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
            arm_timer: None,
        };
        let id = self.open_dialog(modal, ask, cx, |on_result| {
            confirm_content(spec, opened_at, on_result)
        })?;
        self.0.update(cx, |host, cx| {
            host.arm_confirm(id, opened_at + CONFIRM_ARM_DELAY, cx);
        });
        Some(id)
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

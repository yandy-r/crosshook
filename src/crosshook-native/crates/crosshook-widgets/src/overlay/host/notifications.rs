//! Toasts and tooltips on the host: the models' timers, and the `Overlays` calls that drive them.
//!
//! Both timers are one-shot tasks on gpui's executor clock. The toast timer sleeps until the
//! queue's `next_deadline` and the tooltip timer until the model's `due`; each is replaced
//! whenever that instant changes and dropped (cancelled) when there is none, so nothing ticks or
//! polls while idle. Nothing here reads the system clock: time comes from
//! `background_executor().now()`, which follows the fake clock in tests.

use std::{borrow::Cow, rc::Rc, time::Instant};

use gpui::{App, Context, SharedString, Task, Window};

use super::{Effect, OverlayHost, Overlays, ToastActionFn, TooltipAnchor};
use crate::focus::geometry::Rect;
use crate::focus::FocusId;
use crate::overlay::model::{ToastCloseReason, ToastId, ToastSpec, TooltipTrigger};
use crate::overlay::placement::Placement;
use crate::overlay::view::toast::{politeness, toast_id_from_control};

/// Schedules one host update on the executor clock. Dropping the task cancels it.
pub(super) fn at_deadline(
    deadline: Instant,
    cx: &mut Context<OverlayHost>,
    run: fn(&mut OverlayHost, &mut Context<OverlayHost>),
) -> Task<()> {
    let executor = cx.background_executor();
    let timer = executor.timer(deadline.saturating_duration_since(executor.now()));
    cx.spawn(async move |host, cx| {
        timer.await;
        host.update(cx, run).ok();
    })
}

impl OverlayHost {
    fn push_toast(
        &mut self,
        spec: ToastSpec,
        handler: Option<ToastActionFn>,
        cx: &mut Context<Self>,
    ) -> ToastId {
        let now = cx.background_executor().now();
        let (title, politeness) = (spec.title.clone(), politeness(spec.severity));
        let (id, evicted) = self.toasts.push_tracked(spec, now);
        if let Some(evicted) = evicted {
            self.toast_closed(evicted, ToastCloseReason::Evicted);
        }
        // A full queue can drop the new toast at once; never announce one that is not kept.
        if self.toasts.contains(id) {
            if let Some(handler) = handler {
                self.toast_actions.insert(id, handler);
            }
            self.announce(&title, politeness);
        }
        self.rearm_toasts(cx);
        cx.notify();
        id
    }

    fn toast_closed(&mut self, id: ToastId, reason: ToastCloseReason) {
        self.toast_actions.remove(&id);
        if let Some(handler) = self.on_toast_closed.clone() {
            self.effects
                .push_back(Effect::Run(Box::new(move |window, cx| {
                    handler(id, reason, window, cx);
                })));
        }
    }

    fn remove_toast(&mut self, id: ToastId, reason: ToastCloseReason, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        if self.toasts.dismiss(id, now) {
            self.toast_closed(id, reason);
            self.rearm_toasts(cx);
            cx.notify();
        }
    }

    fn set_hover(&mut self, id: ToastId, hovered: bool, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        self.toasts.set_hover(id, hovered, now);
        self.rearm_toasts(cx);
    }

    /// Pauses the toast that holds focus (one of its buttons), and resumes the one that lost it.
    /// It acts only when the owner changes, so rendering never mutates the queue on every frame.
    pub(super) fn sync_toast_focus(&mut self, focused: Option<&FocusId>, cx: &mut Context<Self>) {
        let owner = focused
            .and_then(toast_id_from_control)
            .filter(|id| self.toasts.visible().iter().any(|toast| toast.id == *id));
        if owner == self.toast_focus {
            return;
        }
        self.toast_focus = owner;
        let now = cx.background_executor().now();
        self.toasts.set_focus(owner, now);
        self.rearm_toasts(cx);
    }

    /// Replaces the toast timer with one for the next deadline, or drops it when there is none.
    /// When it fires it expires the due toasts, re-arms for the next deadline and notifies.
    fn rearm_toasts(&mut self, cx: &mut Context<Self>) {
        self.toast_timer = self.toasts.next_deadline().map(|deadline| {
            at_deadline(deadline, cx, |host, cx| {
                let now = cx.background_executor().now();
                for id in host.toasts.expire(now) {
                    host.toast_closed(id, ToastCloseReason::Expired);
                }
                host.rearm_toasts(cx);
                cx.notify();
            })
        });
    }

    /// Records where a tooltip target was drawn. Called every frame from the target's prepaint.
    fn register_anchor(
        &mut self,
        key: FocusId,
        rect: Rect,
        text: SharedString,
        placement: Placement,
    ) -> bool {
        let frame = self.frame;
        // The bubble was built before prepaint measured this frame's target.
        let moved = self.tooltip.shown() == Some(&key)
            && self.anchors.get(&key).is_some_and(|previous| {
                previous.rect != rect || previous.text != text || previous.placement != placement
            });
        match self.anchors.get_mut(&key) {
            Some(anchor) if anchor.text == text => {
                anchor.rect = rect;
                anchor.placement = placement;
                anchor.frame = frame;
            }
            _ => {
                self.anchors.insert(
                    key,
                    TooltipAnchor {
                        rect,
                        text,
                        placement,
                        frame,
                    },
                );
            }
        }
        moved
    }

    fn request_tooltip(
        &mut self,
        key: FocusId,
        trigger: TooltipTrigger,
        suppressed: bool,
        cx: &mut Context<Self>,
    ) {
        let now = cx.background_executor().now();
        self.tooltip.request(key, trigger, now, suppressed);
        self.arm_tooltip(cx);
    }

    /// A pointer leave withdraws the pending tooltip of `key` and hides it when shown; a stale
    /// leave for another key or trigger changes nothing.
    fn cancel_tooltip(&mut self, key: &FocusId, trigger: TooltipTrigger, cx: &mut Context<Self>) {
        self.tooltip.cancel(key, trigger);
        // Leaving with the pointer hides only a tooltip the pointer showed; one that keyboard focus
        // showed stays while focus does.
        if trigger == TooltipTrigger::Pointer && self.tooltip.shown_by(key, trigger) {
            self.tooltip.hide();
            cx.notify();
        }
        self.arm_tooltip(cx);
    }

    /// Hides the shown tooltip and drops any pending one, with its timer. Returns whether there
    /// was anything to hide.
    pub(super) fn hide_tooltip_now(&mut self) -> bool {
        let active = self.tooltip.shown().is_some() || self.tooltip.due().is_some();
        self.tooltip.hide();
        self.tooltip_timer = None;
        active
    }

    fn hide_tooltip(&mut self, cx: &mut Context<Self>) {
        if self.hide_tooltip_now() {
            cx.notify();
        }
    }

    /// Requests the tooltip of the focused target when keyboard or D-pad moved focus to it, and
    /// withdraws the one of the target focus left. A target is requested once per focus, so a
    /// tooltip dismissed with a key stays dismissed until focus moves.
    pub(super) fn sync_keyboard_tooltip(
        &mut self,
        focused: Option<&FocusId>,
        nav_moved: bool,
        suppressed: bool,
        cx: &mut Context<Self>,
    ) {
        let wanted = focused
            .filter(|key| nav_moved && !suppressed && self.anchors.contains_key(*key))
            .cloned();
        if wanted == self.keyboard_tooltip {
            return;
        }
        if let Some(previous) = std::mem::replace(&mut self.keyboard_tooltip, wanted.clone()) {
            self.tooltip.cancel(&previous, TooltipTrigger::Focus);
            // Hide only the tooltip focus showed; a pending pointer request for another target
            // survives the focus move.
            if self.tooltip.shown_by(&previous, TooltipTrigger::Focus) {
                self.tooltip.hide_shown();
            }
        }
        if let Some(key) = wanted {
            let now = cx.background_executor().now();
            self.tooltip.request(key, TooltipTrigger::Focus, now, false);
        }
        self.arm_tooltip(cx);
    }

    /// Replaces the tooltip timer with one for the pending request's due time, or drops it when
    /// nothing is pending.
    fn arm_tooltip(&mut self, cx: &mut Context<Self>) {
        self.tooltip_timer = self.tooltip.due().map(|deadline| {
            at_deadline(deadline, cx, |host, cx| {
                let now = cx.background_executor().now();
                if host.tooltip.fire(now).is_some() {
                    cx.notify();
                }
                // Still pending when the timer woke early; nothing pending drops the timer.
                host.arm_tooltip(cx);
            })
        });
    }
}

impl Overlays {
    /// Shows a toast and announces its title (assertively for warnings and errors). It is visible
    /// at once when there is room and waits in the queue otherwise.
    pub fn toast(&self, spec: ToastSpec, cx: &mut App) -> ToastId {
        let spec = spec.sanitized();
        self.0
            .update(cx, |host, cx| host.push_toast(spec, None, cx))
    }

    /// Shows a toast with an action button and a one-shot callback for its activation.
    /// The callback runs after the toast is dismissed by its action button. Any other
    /// removal drops the callback. Capture a weak entity reference for a view-owned action.
    pub fn toast_with_action(
        &self,
        spec: ToastSpec,
        action_id: impl Into<Cow<'static, str>>,
        label: impl Into<Cow<'static, str>>,
        handler: impl FnOnce(ToastId, &str, &mut Window, &mut App) + 'static,
        cx: &mut App,
    ) -> ToastId {
        let spec = spec.action(action_id, label).sanitized();
        self.0.update(cx, |host, cx| {
            host.push_toast(spec, Some(Box::new(handler)), cx)
        })
    }

    /// Removes a toast, visible or queued. An unknown id does nothing.
    pub fn dismiss_toast(&self, id: ToastId, cx: &mut App) {
        self.0.update(cx, |host, cx| {
            host.remove_toast(id, ToastCloseReason::Dismissed, cx);
        });
    }

    /// Reports each toast removal with its id and reason, after the queue is updated.
    /// Replaces the previous handler.
    pub fn on_toast_closed(
        &self,
        handler: impl Fn(ToastId, ToastCloseReason, &mut Window, &mut App) + 'static,
        cx: &mut App,
    ) {
        self.0
            .update(cx, |host, _| host.on_toast_closed = Some(Rc::new(handler)));
    }

    /// Consumes the live toast before calling back into the owner.
    pub(crate) fn run_toast_action(
        &self,
        id: ToastId,
        action: &str,
        window: &mut Window,
        cx: &mut App,
    ) {
        // A click delivered from the last painted frame may arrive after the toast left.
        let handler = self.0.update(cx, |host, cx| {
            let live = host.toasts.visible().iter().any(|toast| {
                toast.id == id
                    && toast
                        .spec
                        .action
                        .as_ref()
                        .is_some_and(|known| known.id == action)
            });
            if !live {
                return None;
            }
            let handler = host.toast_actions.remove(&id);
            host.remove_toast(id, ToastCloseReason::Action, cx);
            handler
        });
        if let Some(handler) = handler {
            handler(id, action, window, cx);
        }
    }

    /// Pauses (`true`) or resumes (`false`) a toast's timer for the pointer.
    pub(crate) fn set_toast_hover(&self, id: ToastId, hovered: bool, cx: &mut App) {
        self.0
            .update(cx, |host, cx| host.set_hover(id, hovered, cx));
    }

    /// Registers where the tooltip target `key` was drawn, with its sanitized text. Call it every
    /// frame from the target's prepaint; targets not re-registered for a frame or two are
    /// forgotten.
    pub(crate) fn register_tooltip(
        &self,
        key: FocusId,
        anchor: Rect,
        text: SharedString,
        placement: Placement,
        window: &mut Window,
        cx: &mut App,
    ) {
        let moved = self.0.update(cx, |host, _| {
            host.register_anchor(key, anchor, text, placement)
        });
        if moved {
            window.defer(cx, |window, _| window.refresh());
        }
    }

    /// Asks for the tooltip of `key`, due after the trigger's delay. Does nothing when
    /// `suppressed` (see [`Overlays::tooltips_suppressed`]).
    pub(crate) fn request_tooltip(
        &self,
        key: FocusId,
        trigger: TooltipTrigger,
        suppressed: bool,
        cx: &mut App,
    ) {
        self.0.update(cx, |host, cx| {
            host.request_tooltip(key, trigger, suppressed, cx);
        });
    }

    /// Withdraws the pending tooltip of `key` from `trigger`, and hides it when the pointer left.
    pub(crate) fn cancel_tooltip(&self, key: &FocusId, trigger: TooltipTrigger, cx: &mut App) {
        self.0
            .update(cx, |host, cx| host.cancel_tooltip(key, trigger, cx));
    }

    /// Hides the shown tooltip and drops the pending one.
    pub(crate) fn hide_tooltip(&self, cx: &mut App) {
        self.0.update(cx, OverlayHost::hide_tooltip);
    }

    /// Whether tooltips are off: controller mode is on or a menu is open.
    pub(crate) fn tooltips_suppressed(&self, cx: &App) -> bool {
        crate::theme::Theme::global(cx).options().controller_mode || self.0.read(cx).menu_open()
    }

    /// The target whose tooltip is showing.
    #[cfg(test)]
    pub(crate) fn tooltip_shown(&self, cx: &App) -> Option<FocusId> {
        self.0.read(cx).tooltip.shown().cloned()
    }

    /// How many toasts are visible.
    #[cfg(test)]
    pub(crate) fn visible_toasts(&self, cx: &App) -> usize {
        self.0.read(cx).toasts.visible().len()
    }
}

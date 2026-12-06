//! Opening and closing overlays on the host: pushing onto the stack, the content of each kind,
//! and the cascade that closes an overlay with everything above it.
//!
//! Every operation queues [`Effect`]s for the root view to apply, in the order they happened, and
//! notifies the host so the root observes it.

use std::{rc::Rc, time::Instant};

use gpui::Context;

use super::notifications::at_deadline;
use super::{Ask, Effect, EntryContent, OverlayHost};
use crate::overlay::announcer::Politeness;
use crate::overlay::confirmation::DialogOutcome;
use crate::overlay::model::{
    Closed, DialogRole, DismissPolicy, DismissReason, OverlayEntry, OverlayId, OverlayKind,
};
use crate::overlay::placement::{AnchorTarget, Placement};
use crate::overlay::view::listbox::ListboxSpec;
use crate::overlay::view::menu::SelectFn;
use crate::overlay::view::menu_item::{MenuItem, MenuView};
use crate::overlay::view::modal::{ContentFn, DismissRequestFn, ModalCx, ModalSpec};

impl OverlayHost {
    /// Pushes an overlay and queues its focus scope. `initial` is the suffix of the control it
    /// opens focused on, namespaced as `overlay.<id>.<suffix>`.
    fn push(
        &mut self,
        kind: OverlayKind,
        dismiss: DismissPolicy,
        initial: Option<&str>,
        sections: Vec<crate::focus::ModalSection>,
    ) -> Option<OverlayEntry> {
        let entry = self.stack.push(kind, dismiss)?;
        self.rendered_layers.take();
        // A new layer covers whatever the tooltip pointed at.
        self.hide_tooltip_now();
        let ids = ModalCx {
            layer: entry.layer,
            id: entry.id,
        };
        self.effects.push_back(Effect::Open {
            layer: entry.layer,
            initial: initial.map(|suffix| ids.focus_id(suffix)),
            sections,
        });
        Some(entry)
    }

    pub(super) fn open_modal(
        &mut self,
        spec: ModalSpec,
        content: ContentFn,
        ask: Option<Ask>,
        cx: &mut Context<Self>,
    ) -> Option<OverlayId> {
        let entry = self.push(
            OverlayKind::Modal,
            spec.dismiss,
            spec.initial_focus.as_deref(),
            spec.sections.clone(),
        )?;
        cx.notify();
        if spec.role == DialogRole::AlertDialog {
            self.announce(&spec.label, Politeness::Assertive);
        }
        self.entries
            .insert(entry.id, EntryContent::Modal { spec, content, ask });
        Some(entry.id)
    }

    pub(super) fn open_popover(
        &mut self,
        anchor: AnchorTarget,
        placement: Placement,
        spec: ModalSpec,
        content: ContentFn,
        cx: &mut Context<Self>,
    ) -> Option<OverlayId> {
        let entry = self.push(
            OverlayKind::Popover,
            spec.dismiss,
            spec.initial_focus.as_deref(),
            spec.sections.clone(),
        )?;
        cx.notify();
        self.entries.insert(
            entry.id,
            EntryContent::Popover {
                spec,
                anchor,
                placement,
                content,
            },
        );
        Some(entry.id)
    }

    /// Opens a menu. Menus already open on top close first, so a second right click replaces the
    /// first menu instead of stacking on it. A popover stays open, so a context menu inside a
    /// popover keeps its anchor and returns focus to it.
    pub(super) fn open_menu(
        &mut self,
        anchor: AnchorTarget,
        label: gpui::SharedString,
        items: Vec<MenuItem>,
        on_select: SelectFn,
        cx: &mut Context<Self>,
    ) -> Option<OverlayId> {
        let view = move |ids: &ModalCx| MenuView::new(ids, items);
        self.open_menu_view(anchor, label, view, None, on_select, cx)
    }

    /// Opens a list box: a menu drawn with the list box role that opens focused on
    /// `spec.initial()`. It stacks and closes like a menu.
    pub(super) fn open_listbox(
        &mut self,
        anchor: AnchorTarget,
        spec: ListboxSpec,
        on_select: SelectFn,
        cx: &mut Context<Self>,
    ) -> Option<OverlayId> {
        let initial = spec.initial();
        let label = spec.label.clone();
        let view = move |ids: &ModalCx| {
            MenuView::new(ids, spec.items()).styled_as_listbox(spec.style(ids))
        };
        self.open_menu_view(anchor, label, view, initial.as_deref(), on_select, cx)
    }

    fn open_menu_view(
        &mut self,
        anchor: AnchorTarget,
        label: gpui::SharedString,
        view: impl FnOnce(&ModalCx) -> MenuView,
        initial: Option<&str>,
        on_select: SelectFn,
        cx: &mut Context<Self>,
    ) -> Option<OverlayId> {
        let closed = self.stack.close_kind_above(&[OverlayKind::Menu]);
        self.release_all(closed);
        self.hide_tooltip_now();
        let opened = self.push(OverlayKind::Menu, DismissPolicy::MODAL, initial, Vec::new());
        cx.notify();
        let entry = opened?;
        let ids = ModalCx {
            id: entry.id,
            layer: entry.layer,
        };
        let view = Rc::new(view(&ids));
        self.entries.insert(
            entry.id,
            EntryContent::Menu {
                anchor,
                label,
                view,
                on_select,
                chosen: None,
            },
        );
        Some(entry.id)
    }

    pub(super) fn arm_confirm(&mut self, id: OverlayId, deadline: Instant, cx: &mut Context<Self>) {
        let Some(EntryContent::Modal { ask: Some(ask), .. }) = self.entries.get_mut(&id) else {
            return;
        };
        ask.arm_timer = Some(at_deadline(deadline, cx, |_, cx| cx.notify()));
    }

    /// Records the item a menu's user chose; the menu runs `on_select` once it has closed.
    pub(in crate::overlay) fn choose(&mut self, id: OverlayId, item: &str, cx: &mut Context<Self>) {
        if self.stack.top().is_none_or(|entry| entry.id != id) {
            return;
        }
        if let Some(EntryContent::Menu { chosen, .. }) = self.entries.get_mut(&id) {
            *chosen = Some(item.to_owned());
            self.dismiss_top(DismissReason::Action, cx);
        }
    }

    /// Answers the topmost confirm or alert and closes it.
    pub(super) fn answer(&mut self, id: OverlayId, answer: bool, cx: &mut Context<Self>) {
        if self.stack.top().is_none_or(|entry| entry.id != id) {
            return;
        }
        let Some(EntryContent::Modal { ask: Some(ask), .. }) = self.entries.get_mut(&id) else {
            return;
        };
        ask.answer = answer;
        let reason = if answer {
            DismissReason::Action
        } else {
            DismissReason::Cancel
        };
        self.close_with(id, reason, cx);
    }

    /// Closes `id` and everything above it, top first.
    pub(in crate::overlay) fn close_with(
        &mut self,
        id: OverlayId,
        reason: DismissReason,
        cx: &mut Context<Self>,
    ) {
        let closed = self.stack.close(id, reason);
        self.finish_closed(closed, cx);
    }

    /// The topmost overlay's id and `on_dismiss_request` hook when it is a modal that takes
    /// `reason` itself: a user dismissal its policy honours.
    fn dismiss_request_hook(&self, reason: DismissReason) -> Option<(OverlayId, DismissRequestFn)> {
        let top = self.stack.top()?;
        if !reason.is_user_dismissal() || !top.dismiss.allows(reason) {
            return None;
        }
        match self.entries.get(&top.id) {
            Some(EntryContent::Modal { spec, .. }) => {
                spec.on_dismiss_request.clone().map(|hook| (top.id, hook))
            }
            _ => None,
        }
    }

    /// Closes the topmost overlay for `reason`; whether it closed. A modal with an
    /// `on_dismiss_request` hook stays open instead: the hook is queued to run deferred (once
    /// while a call for that modal is still queued, and not at all if the modal closed by then),
    /// and this returns `false`.
    pub(in crate::overlay) fn dismiss_top(
        &mut self,
        reason: DismissReason,
        cx: &mut Context<Self>,
    ) -> bool {
        if let Some((id, hook)) = self.dismiss_request_hook(reason) {
            if self.pending_dismiss_requests.insert(id) {
                let host = cx.weak_entity();
                self.effects
                    .push_back(Effect::Run(Box::new(move |window, cx| {
                        let still_open = host
                            .update(cx, |host, _| {
                                host.pending_dismiss_requests.remove(&id);
                                host.stack.contains(id)
                            })
                            .unwrap_or(false);
                        if still_open {
                            hook(reason, window, cx);
                        }
                    })));
                cx.notify();
            }
            return false;
        }
        let Some(closed) = self.stack.dismiss_top(reason) else {
            return false;
        };
        self.finish_closed(vec![closed], cx);
        true
    }

    /// Dismisses `id` only while it is the topmost overlay.
    pub(in crate::overlay) fn dismiss_if_top(
        &mut self,
        id: OverlayId,
        reason: DismissReason,
        cx: &mut Context<Self>,
    ) -> bool {
        self.stack.top().is_some_and(|top| top.id == id) && self.dismiss_top(reason, cx)
    }

    fn finish_closed(&mut self, closed: Vec<Closed>, cx: &mut Context<Self>) {
        if closed.is_empty() {
            return;
        }
        self.release_all(closed);
        cx.notify();
    }

    fn release_all(&mut self, closed: Vec<Closed>) {
        for closed in closed {
            self.release(closed);
        }
    }

    /// Queues the focus close and the callbacks of one closed overlay, and drops its content.
    /// A pending [`Resolver`](crate::overlay::Resolver) drops with the entry and resolves `false`.
    fn release(&mut self, closed: Closed) {
        self.rendered_layers.take();
        self.owners.remove(&closed.id);
        let reason = closed.reason;
        self.effects.push_back(Effect::Close {
            outside_click: reason == DismissReason::OutsideClick,
        });
        let on_dismiss = match self.entries.remove(&closed.id) {
            Some(EntryContent::Modal { spec, ask, .. }) => {
                if let Some(Ask {
                    resolver,
                    then,
                    answer,
                    ..
                }) = ask
                {
                    let outcome = DialogOutcome { answer, reason };
                    if let Some(resolver) = resolver {
                        resolver.resolve_with_reason(outcome);
                    }
                    if let Some(then) = then {
                        self.effects
                            .push_back(Effect::Run(Box::new(move |window, cx| {
                                then(outcome, window, cx);
                            })));
                    }
                }
                spec.on_dismiss
            }
            Some(EntryContent::Popover { spec, .. }) => spec.on_dismiss,
            Some(EntryContent::Menu {
                view,
                on_select,
                chosen,
                ..
            }) => {
                if let (DismissReason::Action, Some(item)) = (reason, chosen) {
                    self.effects
                        .push_back(Effect::Run(Box::new(move |window, cx| {
                            on_select(&item, window, cx);
                        })));
                }
                // A list box is a select's list, not a menu: its owner tracks it itself.
                if view.listbox.is_some() {
                    None
                } else {
                    self.on_menu_closed.clone()
                }
            }
            None => None,
        };
        if let Some(on_dismiss) = on_dismiss {
            self.effects
                .push_back(Effect::Run(Box::new(move |window, cx| {
                    on_dismiss(closed.id, reason, window, cx);
                })));
        }
    }
}

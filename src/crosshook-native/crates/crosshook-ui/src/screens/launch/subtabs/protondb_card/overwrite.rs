//! The overwrite confirmation of "Apply Suggested Env Vars": a modal that lists
//! the conflicting variables with the profile's value and ProtonDB's, with a
//! per-key choice, Cancel and "Apply selected changes".
//!
//! Parity oracle: React `ProtonDbOverwriteConfirmation.tsx`. The body is the
//! widgets crate's `OverwriteDialog`; this module owns the modal.
//!
//! - **Owner-synced.** The view-model's `pending_overwrite()` is the one
//!   source of truth. [`LaunchSubTabs::sync_protondb_modal`] runs whenever the
//!   card changes: it opens the modal while a confirmation is pending and
//!   closes it when none is (confirmed, cancelled, the profile switched, the
//!   card hidden, or the sub-tabs released). The modal's content reads the
//!   state every frame, so choices relabel at once.
//! - **Dismissing is cancelling.** Escape and the gamepad's B (the dialog
//!   policy has no outside-click dismissal) run the card's cancel, so nothing
//!   is applied and the profile is untouched. The modal opens on Cancel, so a
//!   stray Enter cannot overwrite. A modal found closed while the confirmation
//!   is still pending (the dismissal raced a card change) counts as dismissed
//!   too, so a second modal is never opened over a dismissal.
//! - **Closing is polite.** `Overlays::close` also closes everything above
//!   the id, so the modal is closed only while it is the top overlay; under
//!   another overlay it is left to its own dismissal (its content is empty by
//!   then) rather than taking the other overlay with it.
//! - **No modal, no overwrite.** Without the host's overlays (or with a full
//!   overlay stack) the confirmation cannot be shown, so it is declined at
//!   once: nothing is applied and the card's status line says so. A group
//!   without conflicts never needs the modal and applies as before.

use crosshook_view_model::launch::options::protondb::{
    OverwriteResolution, ProtonDbIntent, OVERWRITE_TITLE,
};
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::overlay::{
    DismissPolicy, ModalCx, ModalSpec, OverlayId, Overlays, WeakOverlays,
};
use crosshook_widgets::protondb::{OverwriteDialog, CANCEL};
use gpui::{div, AnyElement, App, Context, IntoElement as _, ScrollHandle, WeakEntity, Window};

use crate::screens::launch::subtabs::LaunchSubTabs;

/// The status line when the confirmation cannot be shown.
pub const NOT_CONFIRMED: &str =
    "Conflicting environment variables need your confirmation, which could not be shown. Nothing was applied.";

/// Element id prefix of the dialog body.
const DIALOG_ID: &str = "launch.options.protondb.overwrite";

/// Width of the dialog in logical pixels.
const WIDTH: f32 = 640.0;

impl LaunchSubTabs {
    /// Opens the confirmation modal while one is pending and closes it when
    /// none is. Idempotent: runs on every change of the card.
    pub(in crate::screens::launch::subtabs) fn sync_protondb_modal(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        let Some(card) = self.protondb.clone() else {
            return;
        };
        let (pending, modal) = {
            let card = card.read(cx);
            (
                card.state().pending_overwrite().is_some(),
                card.overwrite_modal,
            )
        };
        let Some(overlays) = self.host.overlays.clone() else {
            if pending {
                self.decline_overwrite(cx);
            }
            return;
        };
        if pending {
            match modal {
                Some(id) if overlays.is_open(id, cx) => {}
                Some(_) => {
                    // Closed under us before its dismiss handler ran: a
                    // dismissal, which cancels (the handler then finds the
                    // handle gone and does nothing).
                    card.update(cx, |card, _| card.overwrite_modal = None);
                    self.protondb_cancel(cx);
                }
                None => {
                    let opened = self.open_overwrite_modal(&overlays, cx);
                    if opened.is_none() {
                        self.decline_overwrite(cx);
                    }
                    card.update(cx, |card, _| card.overwrite_modal = opened);
                }
            }
        } else if modal.is_some() {
            self.close_overwrite_modal(cx);
        } else {
            // Nothing is shown and nothing changed.
            return;
        }
        // The host draws the modal from this entity's state, so it must
        // redraw while a confirmation is pending (a choice relabels its
        // buttons) and when the modal went away.
        cx.notify();
    }

    /// Closes the modal if it is still open, and forgets it. Also runs when
    /// the sub-tabs are released.
    pub(in crate::screens::launch::subtabs) fn close_overwrite_modal(&mut self, cx: &mut App) {
        let (Some(card), Some(overlays)) = (self.protondb.clone(), self.host.overlays.clone())
        else {
            return;
        };
        let Some(id) = card.update(cx, |card, _| card.overwrite_modal.take()) else {
            return;
        };
        // Closing a modal closes the overlays above it too: only a modal that
        // is on top can go without taking another overlay with it.
        if overlays.is_top(id, cx) {
            // Deferred: closing runs the modal's dismiss handler.
            cx.defer(move |cx| {
                if overlays.is_top(id, cx) {
                    overlays.close(id, cx);
                }
            });
        }
    }

    fn open_overwrite_modal(
        &mut self,
        overlays: &Overlays,
        cx: &mut Context<Self>,
    ) -> Option<OverlayId> {
        // A fresh handle per modal: it opens scrolled to the first conflict.
        let scroll = ScrollHandle::new();
        let (me, on_close) = (cx.weak_entity(), cx.weak_entity());
        let stack = overlays.downgrade();
        let spec = ModalSpec::new(OVERWRITE_TITLE)
            .dismiss(DismissPolicy::DIALOG)
            .width(WIDTH)
            .initial_focus(CANCEL)
            .on_dismiss(move |closed, _, _, cx| {
                on_close
                    .update(cx, |tabs, cx| tabs.protondb_modal_closed(closed, cx))
                    .ok();
            });
        overlays.open_modal(
            spec,
            move |mcx, focus, window, cx| content(&me, &stack, &scroll, mcx, focus, window, cx),
            cx,
        )
    }

    /// The confirmation cannot be shown: nothing is applied.
    fn decline_overwrite(&mut self, cx: &mut Context<Self>) {
        let Some(card) = self.protondb.clone() else {
            return;
        };
        let session = card.read(cx).state().session();
        card.update(cx, |card, cx| {
            card.dispatch(
                ProtonDbIntent::Applied {
                    session,
                    message: NOT_CONFIRMED.to_owned(),
                },
                cx,
            );
        });
    }

    /// The modal `closed` is gone. A dismissal while the confirmation is
    /// still pending (Escape, B, an outside click) cancels it.
    fn protondb_modal_closed(&mut self, closed: OverlayId, cx: &mut Context<Self>) {
        let Some(card) = self.protondb.clone() else {
            return;
        };
        let ours = card.update(cx, |card, _| {
            let ours = card.overwrite_modal == Some(closed);
            if ours {
                card.overwrite_modal = None;
            }
            ours
        });
        if ours && card.read(cx).state().pending_overwrite().is_some() {
            self.protondb_cancel(cx);
        }
    }
}

/// The modal's body, drawn from the card's current state.
fn content(
    tabs: &WeakEntity<LaunchSubTabs>,
    stack: &WeakOverlays,
    scroll: &ScrollHandle,
    mcx: &ModalCx,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let Some(entity) = tabs.upgrade() else {
        close_when_orphaned(stack, mcx.id, cx);
        return div().into_any_element();
    };
    let orphaned = entity
        .read(cx)
        .protondb()
        .is_none_or(|card| card.read(cx).overwrite_modal != Some(mcx.id));
    if orphaned {
        // Forgotten while another overlay covered it (profile switch, card
        // hidden, release): it goes as soon as it is on top again.
        close_when_orphaned(stack, mcx.id, cx);
        return div().into_any_element();
    }
    let (pending, editable) = {
        let this = entity.read(cx);
        let Some(card) = this.protondb() else {
            return div().into_any_element();
        };
        (
            card.read(cx).state().pending_overwrite().cloned(),
            this.protondb_editable(cx),
        )
    };
    // Resolved or cancelled: the next sync closes the modal.
    let Some(pending) = pending else {
        return div().into_any_element();
    };
    let (resolve, confirm, cancel) = (tabs.clone(), tabs.clone(), tabs.clone());
    OverwriteDialog::new(DIALOG_ID, &pending)
        .confirm_enabled(editable)
        .scroll(scroll)
        .on_resolve(
            move |key: &str, resolution: OverwriteResolution, _: &mut Window, cx: &mut App| {
                let key = key.to_owned();
                resolve
                    .update(cx, |tabs, cx| tabs.protondb_resolve(&key, resolution, cx))
                    .ok();
            },
        )
        .on_confirm(move |_, cx| {
            confirm.update(cx, LaunchSubTabs::protondb_confirm).ok();
        })
        .on_cancel(move |_, cx| {
            cancel.update(cx, LaunchSubTabs::protondb_cancel).ok();
        })
        .build(mcx, focus, window, cx)
}

/// Closes the forgotten confirmation `id` once it is the top overlay, so it
/// never takes an overlay above it along. Deferred: closing runs its dismiss
/// handler, which finds the handle gone and does nothing.
fn close_when_orphaned(stack: &WeakOverlays, id: OverlayId, cx: &mut App) {
    let Some(overlays) = stack.upgrade() else {
        return;
    };
    if overlays.is_top(id, cx) {
        cx.defer(move |cx| {
            if overlays.is_top(id, cx) {
                overlays.close(id, cx);
            }
        });
    }
}

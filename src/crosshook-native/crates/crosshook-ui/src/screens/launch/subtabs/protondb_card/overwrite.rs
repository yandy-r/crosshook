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
//!   closes it when none is (confirmed, cancelled, or the profile switched).
//!   The modal's content reads the state every frame, so choices relabel at
//!   once.
//! - **Dismissing is cancelling.** Escape, the gamepad's B and a click outside
//!   run the card's cancel, so nothing is applied and the profile is
//!   untouched. The modal opens on Cancel, so a stray Enter cannot overwrite.
//! - **No modal, no overwrite.** Without the host's overlays (or with a full
//!   overlay stack) the confirmation cannot be shown, so it is declined at
//!   once: nothing is applied and the card's status line says so. A group
//!   without conflicts never needs the modal and applies as before.

use crosshook_view_model::launch::options::protondb::{
    OverwriteResolution, ProtonDbIntent, OVERWRITE_TITLE,
};
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::overlay::{DismissPolicy, ModalCx, ModalSpec, OverlayId, Overlays};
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
        let overlays = self.host.overlays.clone();
        match (pending, overlays) {
            (true, Some(overlays)) => {
                if modal.is_some_and(|id| overlays.is_open(id, cx)) {
                    return;
                }
                let opened = self.open_overwrite_modal(&overlays, cx);
                if opened.is_none() {
                    self.decline_overwrite(cx);
                }
                card.update(cx, |card, _| card.overwrite_modal = opened);
            }
            (true, None) => self.decline_overwrite(cx),
            (false, Some(overlays)) => {
                if let Some(id) = card.update(cx, |card, _| card.overwrite_modal.take()) {
                    // Deferred: closing runs the modal's dismiss handler.
                    cx.defer(move |cx| overlays.close(id, cx));
                }
            }
            (false, None) => {}
        }
        // The host draws the modal and the card from this entity.
        cx.notify();
    }

    fn open_overwrite_modal(
        &mut self,
        overlays: &Overlays,
        cx: &mut Context<Self>,
    ) -> Option<OverlayId> {
        let scroll = self.protondb.as_ref()?.read(cx).overwrite_scroll.clone();
        let (me, on_close) = (cx.weak_entity(), cx.weak_entity());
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
            move |mcx, focus, window, cx| content(&me, &scroll, mcx, focus, window, cx),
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
    scroll: &ScrollHandle,
    mcx: &ModalCx,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let Some(entity) = tabs.upgrade() else {
        return div().into_any_element();
    };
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

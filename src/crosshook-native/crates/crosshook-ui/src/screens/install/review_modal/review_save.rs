//! The install review's save (Classic `handleSaveProfileReview`): the live
//! review base, the embedded editor's edits and the review draft, written
//! through `ProfileWriter`; only the session's latest attempt may finish.

use super::*;

impl InstallScreen {
    /// Enter or Save: writes the profile through `ProfileWriter` and, on
    /// success, closes the review and reports the profile to the shell.
    /// Saves the retained review through its normal port (tests).
    #[cfg(any(test, feature = "test-support"))]
    pub fn save_review_for_test(&mut self, cx: &mut Context<Self>) {
        self.review_save(cx);
    }

    pub(in crate::screens::install) fn review_save(&mut self, cx: &mut Context<Self>) {
        let Some(generated) = self.install.generated.clone() else {
            return;
        };
        let slot = &mut self.install.review;
        let attempt = slot.next_save_attempt();
        let (name, profile, attempt) = {
            let mut state = slot.state.borrow_mut();
            let Some(session) = state.as_mut() else {
                return;
            };
            if session.saving {
                return;
            }
            let name = session.name.trim().to_owned();
            if name.is_empty() || !session.draft.can_save() {
                session.save_error = Some(if name.is_empty() {
                    MISSING_NAME.to_owned()
                } else {
                    MISSING_EXECUTABLE.to_owned()
                });
                drop(state);
                cx.notify();
                return;
            }
            session.saving = true;
            session.save_attempt = Some(attempt);
            session.save_error = None;
            // The live form and launch draft, merged only once the save is
            // going ahead.
            let mut base = review_base(
                self.install.model.form(),
                self.install.launch.launch(),
                &generated,
            );
            if let Some((seed, draft)) = session.editor.as_ref().and_then(|e| e.edits(cx)) {
                base = review_with_edits(&base, &seed, &draft);
            }
            (
                name,
                apply_review_draft(&base, session.draft.draft()),
                attempt,
            )
        };
        let save = self.host.review.save(name.clone(), profile);
        cx.notify();
        call(cx, save, move |screen, result, cx| {
            screen.review_saved(attempt, name, result, cx);
        })
        .detach();
    }

    fn review_saved(
        &mut self,
        attempt: u64,
        name: String,
        result: Result<(), crosshook_view_model::ServiceError>,
        cx: &mut Context<Self>,
    ) {
        let slot = &self.install.review;
        // An edit or a replacement after this save started owns the session
        // now. The write may have reached disk, but its completion must not
        // discard the newer draft or report the wrong profile to the shell.
        if slot
            .state
            .borrow()
            .as_ref()
            .is_none_or(|session| session.save_attempt != Some(attempt))
        {
            return;
        }
        match result {
            Ok(()) => {
                // The session is done: close the modal, drop the draft, hand
                // the profile to the shell (it opens the page once the
                // Library lists it). The modal id is cloned out first: the
                // close runs the dismiss hook, which borrows the session.
                let modal = slot
                    .state
                    .borrow()
                    .as_ref()
                    .and_then(|session| session.modal);
                if let Some(modal) = modal {
                    self.overlays.close(modal, cx);
                }
                *slot.state.borrow_mut() = None;
                if let Some(on_saved) = self.host.on_saved.clone() {
                    on_saved(name, cx);
                }
            }
            Err(error) => {
                if let Some(session) = slot.state.borrow_mut().as_mut() {
                    session.saving = false;
                    session.save_attempt = None;
                    session.save_error = Some(one_line(&error.message, 200));
                }
            }
        }
        cx.notify();
    }
}

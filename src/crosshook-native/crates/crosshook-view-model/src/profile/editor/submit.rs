//! Save handling of [`ProfileEditor`]: client validation, the save effect,
//! the result (focus, announcements, post-save reload) and opens deferred
//! while a save runs.

use std::fmt::Debug;

use super::intents::{EditorEffect, EditorSignal, SaveProfileRequest};
use super::reduce::{LoadState, ProfileEditor, SAVED_MESSAGE};
use super::state::ProfileDraft;
use crate::error::{ServiceError, ServiceErrorKind};
use crate::form::{FormModel, SubmitId, SubmitState};
use crate::profile::launch_draft::LaunchDraft;

impl<B: Clone + Debug + PartialEq> ProfileEditor<B> {
    /// Starts a save. `launch` is stamped onto a new profile only
    /// ([`super::intents::EditorIntent::SaveWithLaunch`]).
    pub(super) fn save(&mut self, launch: Option<LaunchDraft>) -> Vec<EditorEffect<B>> {
        let Some(opened) = self.opened.clone() else {
            return Vec::new();
        };
        if self.load != LoadState::Ready {
            return Vec::new();
        }
        let in_flight = matches!(self.form.submit_state(), SubmitState::Submitting(_));
        let Some((id, draft)) = self.form.begin_submit() else {
            if !in_flight {
                self.report_invalid();
            }
            return Vec::new();
        };
        let name = draft.identity.name.trim().to_owned();
        let is_new = opened.name.is_none();
        vec![EditorEffect::Save {
            id,
            request: Box::new(SaveProfileRequest {
                is_new,
                name,
                base: opened.base,
                draft,
                launch: launch.filter(|_| is_new),
            }),
        }]
    }

    /// Focuses the first field with an error (switching to its section) and
    /// announces its message; announces a form-level error otherwise.
    pub(super) fn report_invalid(&mut self) {
        let first = ProfileDraft::FIELDS
            .iter()
            .copied()
            .find_map(|field| self.form.error(field).map(|m| (field, m.to_owned())));
        if let Some((field, message)) = first {
            // A field the method hides cannot take focus; its error shows in
            // the banner (`hidden_field_errors`).
            if field.visible(self.method()) {
                self.section = field.section();
                self.signal(EditorSignal::Focus(field));
            }
            self.signal(EditorSignal::Announce {
                message: format!("{}: {message}", field.label()),
                assertive: true,
            });
        } else if let Some(error) = self.form.form_error() {
            let message = error.message.clone();
            self.signal(EditorSignal::Announce {
                message,
                assertive: true,
            });
        }
    }

    pub(super) fn save_finished(
        &mut self,
        id: SubmitId,
        result: Result<(), ServiceError>,
    ) -> Vec<EditorEffect<B>> {
        if self.form.submit_state() != SubmitState::Submitting(id) {
            return Vec::new();
        }
        match result {
            Ok(()) => {
                self.form.finish_submit(id, Ok(()));
                let saved = self.form.baseline().identity.name.trim().to_owned();
                if let Some(opened) = self.opened.as_mut() {
                    opened.name = Some(saved.clone());
                }
                self.signal(EditorSignal::Announce {
                    message: SAVED_MESSAGE.to_owned(),
                    assertive: false,
                });
                if let Some(target) = self.pending_open.take() {
                    return self.open(target);
                }
                // Reload so the editor shows what the writer normalized.
                let request = self.request_id();
                self.load_request = Some(request);
                self.reload_after_save = Some(request);
                vec![EditorEffect::LoadProfile {
                    request,
                    name: saved,
                }]
            }
            Err(error) => {
                let cancelled = error.kind == ServiceErrorKind::Cancelled;
                self.form.finish_submit(id, Err(&error));
                if !cancelled {
                    self.report_invalid();
                }
                match self.pending_open.take() {
                    Some(target) => self.open(target),
                    None => Vec::new(),
                }
            }
        }
    }
}

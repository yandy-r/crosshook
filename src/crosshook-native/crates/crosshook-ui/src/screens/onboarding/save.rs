//! The wizard's save: the editor saves its draft (through `ProfileWriter`), with the Review
//! stage's launch draft stamped on the new profile when it holds anything, and the outcome goes
//! back to the view-model exactly once.

use crosshook_view_model::onboarding::OnboardingIntent;
use crosshook_view_model::profile::editor::ALL_FIELDS;
use crosshook_view_model::profile::launch_draft::LaunchDraft;
use crosshook_view_model::{ServiceError, ServiceErrorKind};
use gpui::Context;

use super::OnboardingWizardView;
use crate::bridge::{ProfileEditorIntent, ProfileEditorModel};

impl OnboardingWizardView {
    /// Drops the save-error banner once the draft is no longer the one the save failed on.
    pub(super) fn clear_stale_save_error(&mut self, cx: &mut Context<Self>) {
        let edited = self
            .error_draft
            .as_ref()
            .is_some_and(|failed| failed != self.model(cx).draft());
        if edited {
            self.error_draft = None;
            self.send(OnboardingIntent::DraftEdited, cx);
        }
    }

    /// Asks the editor to save its draft, with the Review stage's launch draft stamped on the
    /// new profile when it holds anything; the outcome is reported by [`Self::settle_save`].
    pub(super) fn save_draft(&mut self, cx: &mut Context<Self>) {
        self.save_pending = true;
        self.error_draft = None;
        let launch = self.vm.launch().launch().clone();
        let intent = if launch == LaunchDraft::default() {
            ProfileEditorIntent::Save
        } else {
            ProfileEditorIntent::SaveWithLaunch(Box::new(launch))
        };
        self.editor.update(cx, |editor, cx| editor.send(intent, cx));
        self.settle_save(cx);
    }

    /// Reports the editor's save to the view-model once it is no longer in flight, exactly once.
    pub(super) fn settle_save(&mut self, cx: &mut Context<Self>) {
        if !self.save_pending {
            return;
        }
        let model = self.model(cx);
        if model.is_saving() {
            return;
        }
        let result = match model.saved_name() {
            Some(name) => Ok(name.to_owned()),
            None => Err(ServiceError::new(
                ServiceErrorKind::Internal,
                save_error(model),
            )),
        };
        let failed_draft = result.is_err().then(|| model.draft().clone());
        self.save_pending = false;
        self.error_draft = failed_draft;
        self.send(OnboardingIntent::SaveFinished(result), cx);
    }
}

/// Why the editor did not save: its form error, else the first field error as `Label: message`
/// (the editor's messages are path-free). Empty when it gave none; the view-model then shows its
/// own fixed text.
fn save_error(model: &ProfileEditorModel) -> String {
    if let Some(error) = model.form_error() {
        return error.message.clone();
    }
    ALL_FIELDS
        .iter()
        .find_map(|field| {
            model
                .form()
                .error(*field)
                .map(|message| format!("{}: {message}", field.label()))
        })
        .unwrap_or_default()
}

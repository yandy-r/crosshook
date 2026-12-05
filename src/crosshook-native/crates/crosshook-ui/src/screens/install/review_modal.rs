//! The install review (Classic `ProfileReviewModal` over the install page's
//! review session): the generated profile's final executable, its
//! candidates, and the name the profile is saved under. Focus is trapped by
//! the overlay layer; Escape, B and Cancel ask before hiding a dirty draft,
//! a newer install result asks before replacing one, and a failed save
//! stays in the dialog. The session outlives the modal ("Open Review"
//! reopens it) until it is saved, replaced or discarded.

mod review_content;
#[cfg(all(test, feature = "test-support"))]
pub(super) use review_content::REVIEW_ENV_ID;
mod review_editor;

use std::cell::{RefCell, RefMut};
use std::rc::Rc;

use crosshook_view_model::install::review::candidate_label;
use crosshook_view_model::install::{
    InstallField, InstallIntent, InstallReview, InstallReviewPayload, InstallReviewSource,
};
use crosshook_widgets::focus::{A11y, FocusLayer, Role, Zone};
use crosshook_widgets::form::{Field, FieldStatus, TextInput, TextInputState};
use crosshook_widgets::overlay::{DialogRole, DismissPolicy, ModalCx, ModalId, ModalSpec};
use crosshook_widgets::text::one_line;
use crosshook_widgets::theme::styles::{self, ButtonSize, ButtonVariant, TextRole, Tone};
use crosshook_widgets::theme::{ColorToken, LengthToken, Theme};
use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, App, AppContext as _, Context, Entity,
    InteractiveElement as _, IntoElement as _, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, WeakEntity, Window,
};

use super::InstallScreen;
use crate::bridge::{apply_review_draft, call, review_base, review_with_edits};
use crate::screens::profiles::dialogs;

/// Dialog title.
pub const TITLE: &str = "Profile review";
/// Focus suffix of the name field.
pub const NAME_FIELD: &str = "name";
/// Focus suffix of the final executable field.
pub const EXECUTABLE_FIELD: &str = "executable";
/// Focus suffix of the Save button.
pub const SAVE: &str = "save";
/// Focus suffix of the Cancel button.
pub const CANCEL: &str = "cancel";
/// Shown for a final executable that is still missing.
const MISSING_EXECUTABLE: &str = "Select the final executable before saving the review draft.";
/// Shown for a profile name that is still missing.
const MISSING_NAME: &str = "Profile name is required before saving the review draft.";

/// The page's one review session: its inputs and, while it exists, its state.
pub(super) struct ReviewSlot {
    pub(super) name_input: Entity<TextInputState>,
    /// The review's own widget over the launch draft's environment table.
    env_table: Entity<crosshook_widgets::form::KeyValueTableState>,
    executable_input: Entity<TextInputState>,
    state: Rc<RefCell<Option<ReviewSession>>>,
    next_save: u64,
}

/// One review session (Classic `ProfileReviewSession`).
pub(super) struct ReviewSession {
    pub(super) draft: InstallReview,
    modal: Option<ModalId>,
    /// Whether the modal is shown; the session itself outlives it.
    is_open: bool,
    name: String,
    original_name: String,
    helper_log_path: String,
    message: String,
    save_error: Option<String>,
    saving: bool,
    save_attempt: Option<u64>,
    /// The embedded profile editor, built on first draw.
    editor: Option<review_editor::ReviewEditor>,
}

impl ReviewSession {
    /// Classic `isProfileReviewSessionDirty`: the name or the profile
    /// differs from what the install produced.
    fn dirty(&self) -> bool {
        self.name.trim() != self.original_name.trim()
            || self.draft.is_dirty()
            || self.editor.as_ref().is_some_and(|editor| editor.dirty)
    }

    /// The name field's live error (the store's name rules); an empty name
    /// is reported by Save, like Classic.
    fn name_error(&self) -> Option<String> {
        if self.name.trim().is_empty() {
            return None;
        }
        crate::bridge::validate_profile_name(&self.name).err()
    }

    fn can_save(&self) -> bool {
        !self.saving
            && !self.name.trim().is_empty()
            && self.draft.can_save()
            && self.name_error().is_none()
    }

    /// Every edit supersedes a pending save. Its eventual result must not
    /// close the dialog or clear the error state of this newer draft.
    fn edited(&mut self) {
        self.saving = false;
        self.save_attempt = None;
        self.save_error = None;
    }

    pub(super) fn edit_name(&mut self, value: String) {
        if self.name == value {
            return;
        }
        self.name = value;
        self.edited();
    }

    pub(super) fn edit_draft(&mut self, edit: impl FnOnce(&mut InstallReview)) {
        let previous = self.draft.clone();
        edit(&mut self.draft);
        if self.draft != previous {
            self.edited();
        }
    }
}

impl ReviewSlot {
    /// A launch-draft edit (preset, environment rows) changes what the
    /// save writes: like any review edit, it supersedes a pending save.
    pub(super) fn launch_edited(&self) {
        if let Some(session) = self.state.borrow_mut().as_mut() {
            session.edited();
        }
    }

    pub fn new(window: &mut Window, cx: &mut Context<InstallScreen>) -> Self {
        Self {
            name_input: cx.new(|cx| TextInputState::new(window, cx)),
            env_table: cx.new(|cx| crosshook_widgets::form::KeyValueTableState::new(window, cx)),
            executable_input: cx.new(|cx| TextInputState::new(window, cx)),
            state: Rc::default(),
            next_save: 0,
        }
    }

    /// Whether a session with unsaved edits exists.
    pub fn is_dirty(&self) -> bool {
        self.state
            .borrow()
            .as_ref()
            .is_some_and(ReviewSession::dirty)
    }

    /// The retained session, for a page-side edit of its draft.
    pub(super) fn session_mut(&mut self) -> Option<std::cell::RefMut<'_, ReviewSession>> {
        RefMut::filter_map(self.state.borrow_mut(), Option::as_mut).ok()
    }

    /// A save can finish only while it is still the session's latest attempt.
    /// Ids live on the slot, not the session, so a replaced session cannot
    /// accidentally accept the previous session's completion.
    fn next_save_attempt(&mut self) -> u64 {
        self.next_save += 1;
        self.next_save
    }

    /// The review's embedded editor, once drawn (tests).
    #[cfg(all(test, feature = "test-support"))]
    pub(crate) fn editor_view(
        &self,
    ) -> Option<Entity<crate::screens::profiles::editor::ProfileEditorView>> {
        self.state
            .borrow()
            .as_ref()
            .and_then(|session| session.editor.as_ref().map(|editor| editor.view.clone()))
    }

    /// Whether the review modal is shown (tests).
    #[cfg(test)]
    pub(crate) fn is_open(&self) -> bool {
        self.state
            .borrow()
            .as_ref()
            .is_some_and(|session| session.is_open)
    }
}

impl InstallScreen {
    /// Opens the review for a finished install (once per result) or from
    /// "Open Review" (reopening the retained draft).
    pub(super) fn open_review(
        &mut self,
        source: InstallReviewSource,
        payload: InstallReviewPayload,
        cx: &mut Context<Self>,
    ) {
        let state = self.install.review.state.clone();
        let (dirty, same_result) = {
            let borrow = state.borrow();
            match borrow.as_ref() {
                None => (false, false),
                Some(session) => (
                    session.dirty(),
                    session.helper_log_path == payload.helper_log_path,
                ),
            }
        };
        if dirty {
            // Classic: a dirty session asks before a newer result replaces
            // it, or before a different result is opened; reopening the same
            // result just shows it.
            let ask: Option<(&str, String, &str, bool)> = match source {
                InstallReviewSource::InstallComplete => Some((
                    "Replace the current review draft?",
                    format!(
                        "A newer install result is ready for {}. Replacing it will discard the unsaved review draft that is open now.",
                        payload.profile_name
                    ),
                    "Replace draft",
                    false,
                )),
                InstallReviewSource::ManualVerify if !same_result => Some((
                    "Open the latest review draft?",
                    format!(
                        "A newer install result is ready for {}. Opening it will discard the unsaved review draft that is currently loaded.",
                        payload.profile_name
                    ),
                    "Open latest draft",
                    true,
                )),
                InstallReviewSource::ManualVerify => None,
            };
            if let Some((title, body, confirm, keep_opens)) = ask {
                let spec = crosshook_widgets::overlay::ConfirmSpec::new(title, &body)
                    .confirm_label(confirm)
                    .cancel_label("Keep current draft");
                let weak = cx.weak_entity();
                let payload = Rc::new(payload);
                if self
                    .overlays
                    .confirm_then(spec, cx, move |confirmed, _, cx| {
                        let payload = payload.clone();
                        weak.update(cx, |screen, cx| {
                            if confirmed {
                                screen.replace_review((*payload).clone(), cx);
                            } else if keep_opens {
                                screen.show_review(cx);
                            } else {
                                screen.keep_review_in_model(cx);
                            }
                        })
                        .ok();
                    })
                    .is_none()
                {
                    // The stack is full: keep the current draft rather than
                    // replacing it unasked.
                    self.keep_review_in_model(cx);
                }
                return;
            }
            self.show_review(cx);
            return;
        }
        // A new result replaces a clean (or absent) session; the same result
        // reopens the retained one.
        if source == InstallReviewSource::InstallComplete || !same_result {
            self.replace_review(payload, cx);
        } else {
            self.show_review(cx);
        }
    }

    /// A new session from the latest result, opened at once. The pure model
    /// owns the review baseline and any page edits made since that result, so
    /// a fresh manual review must clone it rather than restart from the
    /// installer response.
    fn replace_review(&mut self, payload: InstallReviewPayload, cx: &mut Context<Self>) {
        if self.install.model.result().is_none() {
            return;
        }
        let draft = self.install.model.review().clone();
        let previous_modal = self
            .install
            .review
            .state
            .borrow_mut()
            .replace(ReviewSession {
                modal: None,
                is_open: false,
                name: payload.profile_name.clone(),
                original_name: payload.profile_name.clone(),
                draft,
                helper_log_path: payload.helper_log_path.clone(),
                message: payload.message.clone(),
                save_error: None,
                saving: false,
                save_attempt: None,
                editor: None,
            })
            .and_then(|session| session.modal);
        if let Some(modal) = previous_modal {
            self.overlays.close(modal, cx);
        }
        self.show_review(cx);
    }

    /// Shows the retained session's modal.
    fn show_review(&mut self, cx: &mut Context<Self>) {
        let slot = &self.install.review;
        {
            let mut state = slot.state.borrow_mut();
            let Some(session) = state.as_mut() else {
                return;
            };
            session.is_open = true;
            session.save_error = None;
            if session
                .modal
                .is_some_and(|id| self.overlays.is_open(id, cx))
            {
                drop(state);
                cx.notify();
                return;
            }
        }
        let dismiss_state = slot.state.clone();
        let request_weak = cx.weak_entity();
        let spec = ModalSpec::new(TITLE)
            .role(DialogRole::Dialog)
            .dismiss(DismissPolicy::DIALOG)
            .initial_focus(NAME_FIELD)
            .on_dismiss(move |_, _, _, _| {
                if let Some(session) = dismiss_state.borrow_mut().as_mut() {
                    session.is_open = false;
                }
            })
            .on_dismiss_request(move |_, _window, cx| {
                // Deferred by the host: ask before hiding a dirty draft.
                request_weak
                    .update(cx, super::InstallScreen::review_close_requested)
                    .ok();
            });
        let content_state = slot.state.clone();
        let env_table = slot.env_table.clone();
        let name_input = slot.name_input.clone();
        let executable_input = slot.executable_input.clone();
        let content_weak = cx.weak_entity();
        let modal = self.overlays.open_modal(
            spec,
            move |mcx, focus, window, cx| {
                review_content::review_content(
                    mcx,
                    focus,
                    window,
                    cx,
                    &content_state,
                    &env_table,
                    &name_input,
                    &executable_input,
                    &content_weak,
                )
            },
            cx,
        );
        if let Some(session) = slot.state.borrow_mut().as_mut() {
            session.modal = modal;
            if modal.is_none() {
                session.is_open = false;
            }
        }
        cx.notify();
    }

    /// Escape, B, Cancel or an outside click: a dirty draft asks first
    /// (Classic "Hide the review?").
    fn review_close_requested(&mut self, cx: &mut Context<Self>) {
        if !self.install.review.is_dirty() {
            self.hide_review(cx);
            return;
        }
        let spec = crosshook_widgets::overlay::ConfirmSpec::new(
            "Hide the review?",
            "Your review draft has unsaved edits. Hide the modal and reopen it later from Verify if you want to continue editing.",
        )
        .confirm_label("Hide review")
        .cancel_label("Keep editing");
        let weak = cx.weak_entity();
        let _ = self
            .overlays
            .confirm_then(spec, cx, move |confirmed, _, cx| {
                if confirmed {
                    weak.update(cx, super::InstallScreen::hide_review).ok();
                }
            });
    }

    /// Closes the modal; the session (the draft) is retained.
    fn hide_review(&mut self, cx: &mut Context<Self>) {
        let slot = &self.install.review;
        let modal = slot
            .state
            .borrow()
            .as_ref()
            .and_then(|session| session.modal);
        if let Some(modal) = modal {
            self.overlays.close(modal, cx);
        }
        if let Some(session) = slot.state.borrow_mut().as_mut() {
            session.is_open = false;
        }
        cx.notify();
    }

    /// Closes the modal and drops the session (a retry or a reset).
    pub(super) fn discard_review(&mut self, cx: &mut Context<Self>) {
        let slot = &self.install.review;
        let modal = slot
            .state
            .borrow()
            .as_ref()
            .and_then(|session| session.modal);
        if let Some(modal) = modal {
            self.overlays.close(modal, cx);
        }
        *slot.state.borrow_mut() = None;
        cx.notify();
    }

    /// "Keep current draft" after a newer result: the page's final
    /// executable follows the kept draft again.
    fn keep_review_in_model(&mut self, cx: &mut Context<Self>) {
        let Some(draft) = self
            .install
            .review
            .state
            .borrow()
            .as_ref()
            .map(|session| session.draft.draft().clone())
        else {
            return;
        };
        for intent in [
            InstallIntent::SetField {
                field: InstallField::InstalledGameExecutablePath,
                value: draft.executable_path,
            },
            InstallIntent::SetField {
                field: InstallField::WorkingDirectory,
                value: draft.working_directory,
            },
        ] {
            self.send_install(intent, cx);
        }
    }

    /// Enter or Save: writes the profile through `ProfileWriter` and, on
    /// success, closes the review and reports the profile to the shell.
    /// Saves the retained review through its normal port (tests).
    #[cfg(any(test, feature = "test-support"))]
    pub fn save_review_for_test(&mut self, cx: &mut Context<Self>) {
        self.review_save(cx);
    }

    fn review_save(&mut self, cx: &mut Context<Self>) {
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

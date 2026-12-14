//! The Update flow's state machine ([`UpdateGameModel`]), the native
//! counterpart of Classic `useUpdateGame.ts` (parity oracle, with
//! `UpdateGamePanel.tsx`).
//!
//! ```text
//! Idle ─Apply─▶ confirm ─▶ Preparing{Validating} ─ok─▶ Preparing{Starting} ─started─▶ Running ─exit 0─▶ Complete
//!     ▲                      │ issue                      │ error                            │ exit≠0 / signal / error
//!     │                      ▼                            ▼                                  ▼
//!     └── Reset ── Idle (field error)            Idle | Busy | Cancelled | Failed   Cancelling ─end─▶ Cancelled | Failed
//! ```
//!
//! - **Profiles.** The select lists the `proton_run` profiles; choosing one
//!   loads it and fills the profile name, Proton and prefix paths (Classic
//!   `populateFromProfile`). Only the newest list and the newest chosen
//!   profile apply.
//! - **Apply Update** may be pressed once a profile is selected and the
//!   updater path holds text (Classic `canStart`); the backend stays
//!   authoritative.
//! - **Generation.** Every start and every reset bumps it; a result of an
//!   older generation never applies, and a run that started after a reset is
//!   cancelled by the model (see the Run model).
//! - **One tracked run.** Output and the end of any other run are ignored.
//! - **Completion** carries the exit code or signal; the start response
//!   carries the run id, log path and message, which stay visible after a
//!   failure together with the stage and the output.
//!
//! All state is runtime-only; nothing persists.

mod reducer;
mod types;

#[cfg(feature = "app")]
mod app;
#[cfg(test)]
mod tests;

#[cfg(feature = "app")]
pub use app::{update_start_error, update_validation_outcome};

pub use super::validation::{UpdateField, UpdateValidationError};
pub use types::{
    update_start_failure, update_validation_failure, UpdateCompletion, UpdateCoverSource,
    UpdateEffect, UpdateGameForm, UpdateIntent, UpdateProfileList, UpdateProfileSource,
    UpdateResult, UpdateStage, UpdateStartError, UpdateValidationOutcome, NO_COMPLETION,
};

use crate::profile::editor::PICKER_FALLBACK;
use crate::ServiceErrorKind;

use super::review::file_name_from_path;
use super::validation::{update_validation_target, ValidationState};
use types::UpdateStage as S;

/// Fallback status text of a completion without a service message.
const COMPLETED_STATUS: &str = "Update complete.";
/// Fallback status text of a failure without a message.
const FAILED_STATUS: &str = "Update failed.";
/// Status text of a cancelled run.
const CANCELLED_STATUS: &str = "Update cancelled.";

/// A step of a start in flight.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Step {
    Validating(UpdateGameForm),
    Starting(UpdateGameForm),
}

/// Where the profile list stands.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
enum Profiles {
    /// Not requested yet.
    #[default]
    Idle,
    /// A list is in flight (the previous one, if any, stays shown).
    Loading(Vec<String>),
    /// The `proton_run` profiles.
    Loaded(Vec<String>),
    /// The list itself failed; nothing is shown (sanitized message).
    Failed(String),
}

/// The Update flow: the form, the profile list and selection, and the run
/// it tracks.
#[derive(Debug, Clone)]
pub struct UpdateGameModel {
    form: UpdateGameForm,
    validation: ValidationState<UpdateField>,
    profiles: Profiles,
    /// Whether some profiles of the last list could not be loaded.
    profiles_error: Option<String>,
    profiles_request: Option<u64>,
    /// The profile whose fields fill the form (Classic `selectedProfile`).
    selected_profile: String,
    /// The chosen profile being loaded, if any.
    profile_request: Option<(u64, String)>,
    cover: Option<UpdateCoverSource>,
    stage: UpdateStage,
    result: Option<UpdateResult>,
    error: Option<String>,
    /// The run whose output and end apply; kept after it ended.
    run_id: Option<String>,
    /// Whether output of the current or the last run arrived.
    has_output: bool,
    /// The start in flight: its generation and step.
    pending: Option<(u64, Step)>,
    /// The request shown in the confirmation, before any later load or edit.
    confirmation: Option<UpdateGameForm>,
    generation: u64,
    /// Monotonic id of the chooser, list and profile requests.
    next_request: u64,
    /// The chooser request in flight and the field that asked.
    pick_request: Option<(u64, UpdateField)>,
}

impl Default for UpdateGameModel {
    fn default() -> Self {
        Self::new()
    }
}

impl UpdateGameModel {
    /// An idle flow with an empty form.
    #[must_use]
    pub fn new() -> Self {
        Self {
            form: UpdateGameForm::default(),
            validation: ValidationState::default(),
            profiles: Profiles::Idle,
            profiles_error: None,
            profiles_request: None,
            selected_profile: String::new(),
            profile_request: None,
            cover: None,
            stage: UpdateStage::Idle,
            result: None,
            error: None,
            run_id: None,
            has_output: false,
            pending: None,
            confirmation: None,
            generation: 0,
            next_request: 0,
            pick_request: None,
        }
    }

    /// The form.
    #[must_use]
    pub fn form(&self) -> &UpdateGameForm {
        &self.form
    }

    /// The field's text.
    #[must_use]
    pub fn field_text(&self, field: UpdateField) -> &str {
        self.form.text(field)
    }

    /// The field's validation error, if any.
    #[must_use]
    pub fn field_error(&self, field: UpdateField) -> Option<&str> {
        self.validation.field_error(field)
    }

    /// The validation error that belongs to no field.
    #[must_use]
    pub fn general_error(&self) -> Option<&str> {
        self.validation.general_error()
    }

    /// The profiles the select shows (the `proton_run` ones).
    #[must_use]
    pub fn profiles(&self) -> &[String] {
        match &self.profiles {
            Profiles::Loading(names) | Profiles::Loaded(names) => names,
            Profiles::Idle | Profiles::Failed(_) => &[],
        }
    }

    #[cfg(test)]
    /// Whether the profile list is being loaded.
    #[must_use]
    pub const fn is_loading_profiles(&self) -> bool {
        matches!(self.profiles, Profiles::Loading(_))
    }

    /// Why the profile list is incomplete or failed (Classic
    /// `profilesError`).
    #[must_use]
    pub fn profiles_error(&self) -> Option<&str> {
        match (&self.profiles, &self.profiles_error) {
            (Profiles::Failed(message), _) => Some(message),
            (_, Some(message)) => Some(message),
            _ => None,
        }
    }

    /// The select's placeholder (Classic `UpdateGamePanel`).
    #[must_use]
    pub fn profile_placeholder(&self) -> &'static str {
        match &self.profiles {
            Profiles::Loading(_) => "Loading profiles...",
            Profiles::Loaded(names) if names.is_empty() => "No proton_run profiles found",
            _ => "Select a profile",
        }
    }

    /// The profile whose fields fill the form; empty until one loaded.
    #[must_use]
    pub fn selected_profile(&self) -> &str {
        &self.selected_profile
    }

    #[cfg(test)]
    /// The profile being loaded, if any.
    #[must_use]
    pub fn loading_profile(&self) -> Option<&str> {
        self.profile_request.as_ref().map(|(_, name)| name.as_str())
    }

    /// The hero's cover source of the selected profile.
    #[must_use]
    pub fn cover_source(&self) -> Option<&UpdateCoverSource> {
        self.cover.as_ref()
    }

    /// The current stage.
    #[must_use]
    pub const fn stage(&self) -> UpdateStage {
        self.stage
    }

    /// The start acknowledgement of the current or the last run, with its
    /// message and log path (kept after a failure).
    #[must_use]
    pub fn result(&self) -> Option<&UpdateResult> {
        self.result.as_ref()
    }

    /// The run's log path, once a run started.
    #[must_use]
    pub fn helper_log_path(&self) -> Option<&str> {
        self.result.as_ref().map(|r| r.helper_log_path.as_str())
    }

    /// The id of the run the model tracks, once a run started.
    #[must_use]
    pub fn run_id(&self) -> Option<&str> {
        self.run_id.as_deref()
    }

    /// Why the start or the run failed (the danger banner).
    #[must_use]
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Whether Apply Update may be pressed: nothing is starting or running,
    /// a profile is selected, and the updater path holds something other
    /// than whitespace (Classic `canStart`). The backend stays authoritative.
    #[must_use]
    pub fn can_start(&self) -> bool {
        matches!(self.stage, S::Idle | S::Cancelled | S::Complete | S::Failed)
            && self.profile_request.is_none()
            && !self.form.updater_path.trim().is_empty()
            && !self.selected_profile.is_empty()
    }

    /// Whether a start or a run is in flight, cancel included.
    #[must_use]
    pub const fn is_running(&self) -> bool {
        matches!(self.stage, S::Preparing | S::Running | S::Cancelling)
    }

    /// Whether Cancel applies: before or during a run, or to the window's
    /// earlier run behind [`S::Busy`]. A repeated Cancel is a no-op.
    #[must_use]
    pub const fn can_cancel(&self) -> bool {
        matches!(self.stage, S::Preparing | S::Running | S::Busy)
    }

    /// Whether deferred form callbacks may still edit values.
    #[must_use]
    pub const fn form_editable(&self) -> bool {
        !self.is_running()
    }

    /// Whether the output region shows: while a run is in flight, or once
    /// output of the last run arrived (kept after a failure).
    #[must_use]
    pub const fn log_visible(&self) -> bool {
        self.is_running() || self.has_output
    }

    /// Whether output of the current or the last run arrived.
    #[must_use]
    pub const fn has_output(&self) -> bool {
        self.has_output
    }

    /// The status line under the form (Classic `statusText`). A failure's
    /// detail lives in [`Self::error`]; the line repeats it there because
    /// Classic does.
    #[must_use]
    pub fn status_text(&self) -> String {
        match self.stage {
            S::Preparing => "Validating...".to_owned(),
            S::Running => "Running update...".to_owned(),
            S::Cancelling => "Cancelling...".to_owned(),
            S::Complete => self
                .result
                .as_ref()
                .map(|r| r.message.clone())
                .filter(|message| !message.is_empty())
                .unwrap_or_else(|| COMPLETED_STATUS.to_owned()),
            S::Failed => self
                .error
                .clone()
                .unwrap_or_else(|| FAILED_STATUS.to_owned()),
            S::Cancelled => CANCELLED_STATUS.to_owned(),
            S::Busy => "An update started earlier in this window is still active.".to_owned(),
            S::Idle => String::new(),
        }
    }

    /// The hint under the status line (Classic `hintText`).
    #[must_use]
    pub const fn hint_text(&self) -> &'static str {
        match self.stage {
            S::Preparing => "",
            S::Running => "Check the console for live output.",
            S::Cancelling => "Waiting for the updater to exit.",
            S::Complete => "The update was applied successfully.",
            S::Failed => "Check the console log for details.",
            S::Cancelled => "Review the output below and the run log for details.",
            S::Busy => "Cancel it to start a new update.",
            S::Idle => "Select a profile and update executable.",
        }
    }

    /// The Apply Update button's label (Classic `actionLabel`).
    #[must_use]
    pub const fn action_label(&self) -> &'static str {
        match self.stage {
            S::Preparing => "Validating...",
            S::Running => "Running...",
            S::Cancelling => "Cancelling...",
            S::Idle | S::Cancelled | S::Busy | S::Complete | S::Failed => "Apply Update",
        }
    }

    /// The stage badge (Classic `stageLabel`).
    #[must_use]
    pub const fn stage_label(&self) -> &'static str {
        match self.stage {
            S::Idle => "Idle",
            S::Preparing => "Preparing",
            S::Running => "Running updater",
            S::Cancelling => "Cancelling",
            S::Cancelled => "Cancelled",
            S::Busy => "Busy",
            S::Complete => "Complete",
            S::Failed => "Failed",
        }
    }

    /// The confirmation's title (Classic `update-game-confirm-title`).
    #[must_use]
    pub fn confirm_title(&self) -> String {
        format!("Apply update to {}?", self.selected_profile)
    }

    /// The confirmation's body (Classic `update-game-confirm-body`).
    #[must_use]
    pub fn confirm_body(&self) -> String {
        format!(
            "This will run {} inside the Proton prefix. This action cannot be automatically undone.",
            file_name_from_path(&self.form.updater_path, "update executable")
        )
    }

    /// Whether the model waits for `run_id`'s events.
    fn tracks(&self, run_id: &str) -> bool {
        self.run_id.as_deref() == Some(run_id)
    }

    /// Whether Cancel was asked and the run has not ended yet.
    const fn end_requested(&self) -> bool {
        matches!(self.stage, S::Cancelling)
    }
}

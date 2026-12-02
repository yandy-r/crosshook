//! The Install flow's state machine ([`InstallGameModel`]), the native
//! counterpart of Classic `useInstallGame.ts` (parity oracle, with
//! `InstallGamePanel.tsx`, `installStatusText.ts`, `installLabels.ts` and
//! `InstallReviewSummary.tsx`).
//!
//! ```text
//! Idle ─Install─▶ confirm ─▶ Preparing{ResolvingPrefix?} ─▶ Preparing{Validating} ─ok─▶ Preparing{Starting} ─started─▶ Running ─result─▶ ReviewRequired | ReadyToSave
//!                           │                         │ issue                 │ error                               │ Cancel / error
//!                           ▼                         ▼                       ▼                                     ▼
//!                        Idle                    Idle (field error)   Idle | Busy | Cancelled | Failed          Cancelling ─end─▶ Cancelled | Failed
//! ```
//!
//! - **Required-field gate.** Install may be pressed once the form's
//!   required inputs hold text (profile name, game name, installer, and the
//!   runner's Proton/prefix or Steam fields) and no default prefix is being
//!   resolved; the backend stays authoritative (Classic `isReady`).
//! - **Default prefix.** Every edit of the profile name asks for the
//!   suggested prefix (the screen debounces, 250 ms). Only the newest
//!   answer applies: it fills the prefix while the form's prefix is empty
//!   or still the previous suggestion, and never overwrites a value the
//!   user typed. A start with an empty prefix resolves its own first, then
//!   validates whatever came back (Classic `startInstall`).
//! - **Generation.** Every start and every reset bumps it; a result of an
//!   older generation never applies, and a run that started after a reset
//!   is cancelled by the model (see the Run model).
//! - **One tracked run.** Output and the end of any other run are ignored.
//! - **Review.** A successful installer opens the review once
//!   ([`InstallEffect::OpenReview`]); the final executable is confirmed
//!   there, and the stage follows it (ReviewRequired until it holds text).
//! - **Logs** live in the view's ring; the model records that output
//!   arrived and keeps it, the stage and the result's log path after a
//!   failure until the next start or reset.
//!
//! All state is runtime-only; nothing persists.

mod reducer;
mod types;

#[cfg(feature = "app")]
mod app;
#[cfg(test)]
mod tests;

#[cfg(feature = "app")]
pub use app::{install_start_error, install_validation_outcome};

pub use super::review::{InstallCandidate, InstallReview, ReviewDraft};
pub use super::validation::{InstallField, InstallValidationError, RequiredFields};
pub use types::{
    install_start_failure, install_validation_failure, DefaultPrefixState, InstallCompletion,
    InstallEffect, InstallGameForm, InstallIntent, InstallResult, InstallReviewPayload,
    InstallReviewSource, InstallStage, InstallStart, InstallStartError, InstallValidationOutcome,
    NO_COMPLETION, OWNER_BUSY_MESSAGE,
};

use crate::profile::editor::PICKER_FALLBACK;
use crate::ServiceErrorKind;

use super::review::file_name_from_path;
use super::validation::{install_validation_target, ValidationState};
use types::InstallStage as S;

/// The confirmation's prefix when the form's prefix is blank.
const SUGGESTED_PREFIX_HINT: &str = "the suggested default prefix";
/// Fallback status text of a failure without a message.
const FAILED_STATUS: &str = "Install failed. Review the errors and try again.";
/// Status text of a cancelled run.
const CANCELLED_STATUS: &str = "Install cancelled.";

/// A step of a start in flight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    /// The start's own default-prefix resolution (`request`).
    ResolvingPrefix(u64),
    Validating,
    Starting,
}

/// The Install flow: the form, the suggested default prefix, the run it
/// tracks and the review of its result.
#[derive(Debug, Clone)]
pub struct InstallGameModel {
    form: InstallGameForm,
    validation: ValidationState<InstallField>,
    /// The required-field gate, recomputed on every form change.
    required: RequiredFields,
    stage: InstallStage,
    result: Option<InstallResult>,
    error: Option<String>,
    /// The run whose output and end apply; kept after it ended.
    run_id: Option<String>,
    /// Whether output of the current or the last run arrived.
    has_output: bool,
    /// The start in flight: its generation and step.
    pending: Option<(u64, Step)>,
    generation: u64,
    /// Monotonic id of the chooser and default-prefix requests.
    next_request: u64,
    /// The chooser request in flight and the field that asked.
    pick_request: Option<(u64, InstallField)>,
    /// The latest profile-name suggestion request (Classic
    /// `prefixResolutionRequestIdRef`).
    prefix_request: Option<u64>,
    default_prefix_path: String,
    default_prefix_state: DefaultPrefixState,
    default_prefix_error: Option<String>,
    /// The last prefix the service suggested (Classic
    /// `lastAutoSuggestedPrefixRef`).
    last_auto_prefix: String,
    review: InstallReview,
}

impl Default for InstallGameModel {
    fn default() -> Self {
        Self::new()
    }
}

impl InstallGameModel {
    /// An idle flow with an empty form.
    #[must_use]
    pub fn new() -> Self {
        let form = InstallGameForm::default();
        Self {
            required: form.required_fields(),
            form,
            validation: ValidationState::default(),
            stage: InstallStage::Idle,
            result: None,
            error: None,
            run_id: None,
            has_output: false,
            pending: None,
            generation: 0,
            next_request: 0,
            pick_request: None,
            prefix_request: None,
            default_prefix_path: String::new(),
            default_prefix_state: DefaultPrefixState::Idle,
            default_prefix_error: None,
            last_auto_prefix: String::new(),
            review: InstallReview::empty(),
        }
    }

    /// The form.
    #[must_use]
    pub fn form(&self) -> &InstallGameForm {
        &self.form
    }

    /// The field's text.
    #[must_use]
    pub fn field_text(&self, field: InstallField) -> &str {
        self.form.text(field)
    }

    /// The field's validation error, if any.
    #[must_use]
    pub fn field_error(&self, field: InstallField) -> Option<&str> {
        self.validation.field_error(field)
    }

    /// The validation error that belongs to no field.
    #[must_use]
    pub fn general_error(&self) -> Option<&str> {
        self.validation.general_error()
    }

    /// The required-field gate of the current form (cached).
    #[must_use]
    pub fn required_fields(&self) -> &RequiredFields {
        &self.required
    }

    /// The current stage.
    #[must_use]
    pub const fn stage(&self) -> InstallStage {
        self.stage
    }

    /// The result of the current or the last install, once it finished.
    #[must_use]
    pub fn result(&self) -> Option<&InstallResult> {
        self.result.as_ref()
    }

    /// The installer's log path, once a result arrived (the install's log
    /// path is reported only with the result, not at the start).
    #[must_use]
    pub fn helper_log_path(&self) -> Option<&str> {
        self.result.as_ref().map(|r| r.helper_log_path.as_str())
    }

    /// The id of the run the model tracks, once an installer started.
    #[must_use]
    pub fn run_id(&self) -> Option<&str> {
        self.run_id.as_deref()
    }

    /// Why the start or the installer failed (the danger banner).
    #[must_use]
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Whether Install may be pressed: nothing is starting or running, no
    /// default prefix is being resolved, and every required input holds
    /// something other than whitespace (Classic's disabled button). The
    /// backend stays authoritative.
    #[must_use]
    pub fn can_start(&self) -> bool {
        matches!(
            self.stage,
            S::Idle | S::Cancelled | S::ReviewRequired | S::ReadyToSave | S::Failed
        ) && !self.is_resolving_default_prefix()
            && self.required.is_ready()
    }

    /// Whether a start or an installer is in flight, cancel included.
    #[must_use]
    pub const fn is_running(&self) -> bool {
        matches!(self.stage, S::Preparing | S::Running | S::Cancelling)
    }

    /// Whether Cancel applies: before or during an install, or to the
    /// window's earlier install behind [`S::Busy`]. A repeated Cancel is a
    /// no-op.
    #[must_use]
    pub const fn can_cancel(&self) -> bool {
        matches!(self.stage, S::Preparing | S::Running | S::Busy)
    }

    /// Whether deferred form callbacks may still edit values.
    #[must_use]
    pub const fn form_editable(&self) -> bool {
        !self.is_running()
    }

    /// Whether the output region shows: while an install is in flight, or
    /// once output of the last one arrived (kept after a failure).
    #[must_use]
    pub const fn log_visible(&self) -> bool {
        self.is_running() || self.has_output
    }

    /// Whether output of the current or the last install arrived.
    #[must_use]
    pub const fn has_output(&self) -> bool {
        self.has_output
    }

    /// The suggested default prefix path, once resolved.
    #[must_use]
    pub fn default_prefix_path(&self) -> &str {
        &self.default_prefix_path
    }

    /// Where the suggested default prefix stands.
    #[must_use]
    pub const fn default_prefix_state(&self) -> DefaultPrefixState {
        self.default_prefix_state
    }

    /// Why the last default-prefix resolution failed.
    #[must_use]
    pub fn default_prefix_error(&self) -> Option<&str> {
        self.default_prefix_error.as_deref()
    }

    /// Whether a default prefix is being resolved (Classic
    /// `isResolvingDefaultPrefixPath`).
    #[must_use]
    pub const fn is_resolving_default_prefix(&self) -> bool {
        matches!(self.default_prefix_state, DefaultPrefixState::Loading)
    }

    /// The prefix-state pill (Classic `prefixStateLabel`).
    #[must_use]
    pub const fn prefix_state_label(&self) -> &'static str {
        match self.default_prefix_state {
            DefaultPrefixState::Loading => "Resolving default prefix...",
            DefaultPrefixState::Ready => "Default prefix resolved",
            DefaultPrefixState::Failed => "Default prefix unavailable",
            DefaultPrefixState::Idle => "Awaiting profile name",
        }
    }

    /// The review of a successful install (empty before one).
    #[must_use]
    pub fn review(&self) -> &InstallReview {
        &self.review
    }

    /// The final executable shown in the review step: after a successful
    /// install the review's draft, before it the form's field.
    #[must_use]
    pub fn final_executable_path(&self) -> &str {
        &self.form.installed_game_executable_path
    }

    /// Whether the result may be handed to the review step: the last
    /// install succeeded.
    #[must_use]
    pub fn can_review(&self) -> bool {
        self.result.as_ref().is_some_and(|r| r.succeeded)
    }

    /// What the review handoff needs (Classic `openReviewPayload`); the
    /// bridge attaches the generated profile from the result it kept.
    #[must_use]
    pub fn review_payload(&self) -> Option<InstallReviewPayload> {
        let result = self.result.as_ref().filter(|r| r.succeeded)?;
        let profile_name = result.profile_name.trim();
        Some(InstallReviewPayload {
            profile_name: if profile_name.is_empty() {
                self.form.resolved_profile_name().to_owned()
            } else {
                profile_name.to_owned()
            },
            candidates: self.review.candidates().to_vec(),
            helper_log_path: result.helper_log_path.clone(),
            message: result.message.clone(),
        })
    }

    /// The status line under the form (Classic `deriveStatusText`). A
    /// failure's detail lives in [`Self::error`]; the line repeats it there
    /// because Classic shows the result's message in the status.
    #[must_use]
    pub fn status_text(&self) -> String {
        if self.is_resolving_default_prefix() {
            return "Resolving the default prefix path from the current profile name.".to_owned();
        }
        match self.stage {
            S::Preparing => {
                "Validating install inputs and preparing to launch the installer.".to_owned()
            }
            S::Running => "Installer execution is in progress through Proton.".to_owned(),
            S::Cancelling => "Cancelling the installer...".to_owned(),
            S::ReviewRequired => {
                "Installer finished. Confirm the final executable before the profile can be handed off."
                    .to_owned()
            }
            S::ReadyToSave => {
                "Final executable confirmed. The profile is ready for the later save handoff."
                    .to_owned()
            }
            S::Failed => self
                .error
                .clone()
                .unwrap_or_else(|| FAILED_STATUS.to_owned()),
            S::Cancelled => CANCELLED_STATUS.to_owned(),
            S::Busy => "An install started earlier in this window is still active.".to_owned(),
            S::Idle => {
                if self.default_prefix_path.trim().is_empty() {
                    "Fill the install form to resolve a default prefix and launch the installer."
                        .to_owned()
                } else {
                    "Install fields are ready. CrossHook will use the suggested default prefix unless you override it."
                        .to_owned()
                }
            }
        }
    }

    /// The hint under the status line (Classic `deriveHintText`).
    #[must_use]
    pub fn hint_text(&self) -> String {
        if let Some(error) = &self.default_prefix_error {
            return error.clone();
        }
        match self.stage {
            S::Preparing => {
                "The backend will validate the request, create the prefix if needed, and then launch the installer."
                    .to_owned()
            }
            S::Running => {
                "The installer log path appears after the process completes. The resulting profile stays editable."
                    .to_owned()
            }
            S::Cancelling => "Waiting for the installer to exit.".to_owned(),
            S::ReviewRequired => {
                "Pick a candidate or browse for the installed executable. The field stays editable after selection."
                    .to_owned()
            }
            S::ReadyToSave => {
                "The install result is ready to hand off to the save flow in the next task.".to_owned()
            }
            S::Failed => {
                "The install request failed. Review the error message and adjust the inputs before retrying."
                    .to_owned()
            }
            S::Cancelled => "Review the output below and the installer log for details.".to_owned(),
            S::Busy => "Cancel it to start a new install.".to_owned(),
            S::Idle => {
                if self.default_prefix_path.trim().is_empty() {
                    "As you type the profile name, CrossHook will resolve a default prefix under your local data directory."
                        .to_owned()
                } else {
                    "CrossHook keeps the suggested prefix path editable so you can override it before running the installer."
                        .to_owned()
                }
            }
        }
    }

    /// The Install button's label (Classic `actionLabel`).
    #[must_use]
    pub const fn action_label(&self) -> &'static str {
        match self.stage {
            S::Running => "Installing...",
            S::Cancelling => "Cancelling...",
            S::ReviewRequired | S::ReadyToSave | S::Failed => "Retry Install",
            S::Idle | S::Preparing | S::Cancelled | S::Busy => "Install Game",
        }
    }

    /// The stage badge (Classic `stageLabel`).
    #[must_use]
    pub const fn stage_label(&self) -> &'static str {
        match self.stage {
            S::Idle => "Idle",
            S::Preparing => "Preparing",
            S::Running => "Running installer",
            S::Cancelling => "Cancelling",
            S::Cancelled => "Cancelled",
            S::Busy => "Busy",
            S::ReviewRequired => "Review required",
            S::ReadyToSave => "Ready to save",
            S::Failed => "Failed",
        }
    }

    /// The guidance next to the actions (Classic
    /// `crosshook-install-shell__actions-guidance`).
    #[must_use]
    pub const fn actions_guidance(&self) -> &'static str {
        if self.is_resolving_default_prefix() {
            "Resolving the suggested prefix path before install."
        } else {
            "The generated profile stays editable until the modal save step."
        }
    }

    /// The confirmation's title: the installer's file name.
    #[must_use]
    pub fn confirm_title(&self) -> String {
        format!(
            "Install {}?",
            file_name_from_path(&self.form.installer_path, "installer")
        )
    }

    /// The confirmation's body, naming the prefix the installer uses.
    #[must_use]
    pub fn confirm_body(&self) -> String {
        let prefix = self.form.prefix_path.trim();
        let prefix = if prefix.is_empty() {
            SUGGESTED_PREFIX_HINT
        } else {
            prefix
        };
        format!(
            "This will run the installer through Proton in {prefix} and stream its output below. The generated profile stays editable until the save step."
        )
    }

    /// The candidate list's placeholder (Classic `InstallReviewSummary`).
    #[must_use]
    pub const fn candidate_hint(&self) -> &'static str {
        if matches!(self.stage, S::Running) {
            "Candidate discovery will appear after the installer exits."
        } else {
            "Run the installer to discover candidate executables."
        }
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

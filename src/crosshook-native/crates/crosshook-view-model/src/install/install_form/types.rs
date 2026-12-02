//! The data of the install view-model: the form, the service's validation,
//! start and completion results as the UI sees them, the stage, and the
//! intents and effects of [`super::InstallGameModel`].

use crate::launch::LaunchMethod;
use crate::ServiceError;

use super::super::review::InstallCandidate;
use super::super::validation::{
    evaluate_install_required_fields, InstallField, InstallRequiredArgs, InstallValidationError,
    RequiredFields,
};

/// The backend's default runner method, and the form's.
pub const DEFAULT_RUNNER_METHOD: &str = "proton_run";

/// The install form: the backend `InstallGameRequest`'s fields (14). Every
/// value is the text the user typed, untrimmed; the backend trims and
/// validates, and absolute-path checks stay there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallGameForm {
    /// The name the generated profile is saved under (required).
    pub profile_name: String,
    /// The game's display name on the generated profile (required).
    pub display_name: String,
    /// The installer media (required).
    pub installer_path: String,
    /// Optional trainer to attach.
    pub trainer_path: String,
    /// The Proton `proton` script.
    pub proton_path: String,
    /// The Wine prefix, or the Steam compatdata path under
    /// `steam_applaunch`; empty asks for the suggested default prefix.
    pub prefix_path: String,
    /// The final game executable; confirmed in the review step after the
    /// install, never required before it.
    pub installed_game_executable_path: String,
    /// Optional launcher icon.
    pub launcher_icon_path: String,
    /// Optional cover art.
    pub custom_cover_art_path: String,
    /// `proton_run`, `steam_applaunch` or `native`.
    pub runner_method: String,
    /// Steam App ID; required under `steam_applaunch`.
    pub steam_app_id: String,
    /// Optional portrait art.
    pub custom_portrait_art_path: String,
    /// Optional background art.
    pub custom_background_art_path: String,
    /// The process working directory; derived from the final executable.
    pub working_directory: String,
}

impl Default for InstallGameForm {
    /// An empty form with `runner_method = proton_run`.
    fn default() -> Self {
        Self {
            profile_name: String::new(),
            display_name: String::new(),
            installer_path: String::new(),
            trainer_path: String::new(),
            proton_path: String::new(),
            prefix_path: String::new(),
            installed_game_executable_path: String::new(),
            launcher_icon_path: String::new(),
            custom_cover_art_path: String::new(),
            runner_method: DEFAULT_RUNNER_METHOD.to_owned(),
            steam_app_id: String::new(),
            custom_portrait_art_path: String::new(),
            custom_background_art_path: String::new(),
            working_directory: String::new(),
        }
    }
}

impl InstallGameForm {
    /// The field's text.
    #[must_use]
    pub fn text(&self, field: InstallField) -> &str {
        use InstallField as F;
        match field {
            F::ProfileName => &self.profile_name,
            F::DisplayName => &self.display_name,
            F::InstallerPath => &self.installer_path,
            F::TrainerPath => &self.trainer_path,
            F::ProtonPath => &self.proton_path,
            F::PrefixPath => &self.prefix_path,
            F::InstalledGameExecutablePath => &self.installed_game_executable_path,
            F::LauncherIconPath => &self.launcher_icon_path,
            F::CustomCoverArtPath => &self.custom_cover_art_path,
            F::RunnerMethod => &self.runner_method,
            F::SteamAppId => &self.steam_app_id,
            F::CustomPortraitArtPath => &self.custom_portrait_art_path,
            F::CustomBackgroundArtPath => &self.custom_background_art_path,
            F::WorkingDirectory => &self.working_directory,
        }
    }

    /// Replaces the field's text.
    pub fn set(&mut self, field: InstallField, value: impl Into<String>) {
        let slot = match field {
            InstallField::ProfileName => &mut self.profile_name,
            InstallField::DisplayName => &mut self.display_name,
            InstallField::InstallerPath => &mut self.installer_path,
            InstallField::TrainerPath => &mut self.trainer_path,
            InstallField::ProtonPath => &mut self.proton_path,
            InstallField::PrefixPath => &mut self.prefix_path,
            InstallField::InstalledGameExecutablePath => &mut self.installed_game_executable_path,
            InstallField::LauncherIconPath => &mut self.launcher_icon_path,
            InstallField::CustomCoverArtPath => &mut self.custom_cover_art_path,
            InstallField::RunnerMethod => &mut self.runner_method,
            InstallField::SteamAppId => &mut self.steam_app_id,
            InstallField::CustomPortraitArtPath => &mut self.custom_portrait_art_path,
            InstallField::CustomBackgroundArtPath => &mut self.custom_background_art_path,
            InstallField::WorkingDirectory => &mut self.working_directory,
        };
        *slot = value.into();
    }

    /// The profile name as the backend resolves it (trimmed).
    #[must_use]
    pub fn resolved_profile_name(&self) -> &str {
        self.profile_name.trim()
    }

    /// The runner method as the backend resolves it: empty or unknown is
    /// `proton_run` (core's `normalized_install_launch_method`).
    #[must_use]
    pub fn launch_method(&self) -> LaunchMethod {
        match self.runner_method.trim() {
            "steam_applaunch" => LaunchMethod::SteamApplaunch,
            "native" => LaunchMethod::Native,
            _ => LaunchMethod::ProtonRun,
        }
    }

    /// What the required-field gate reads.
    #[must_use]
    pub fn required_args(&self) -> InstallRequiredArgs<'_> {
        InstallRequiredArgs {
            profile_name: &self.profile_name,
            game_name: &self.display_name,
            launch_method: self.launch_method(),
            proton_path: &self.proton_path,
            prefix_path: &self.prefix_path,
            steam_app_id: &self.steam_app_id,
            installer_path: &self.installer_path,
        }
    }

    /// The required-field gate of the current values (Classic
    /// `installValidation`).
    #[must_use]
    pub fn required_fields(&self) -> RequiredFields {
        evaluate_install_required_fields(self.required_args())
    }
}

/// The install's outcome as the review step reads it: the backend
/// `InstallGameResult` without the generated profile (the bridge keeps the
/// profile for the review handoff), plus the two profile fields the review
/// edits, copied by the `app` conversion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallResult {
    /// Whether the installer completed.
    pub succeeded: bool,
    /// The service's message.
    pub message: String,
    /// Where the installer's log was written.
    pub helper_log_path: String,
    /// The profile name the result was built for.
    pub profile_name: String,
    /// Whether the final executable still needs the user's confirmation.
    pub needs_executable_confirmation: bool,
    /// The executables discovered in the prefix, in the backend's order.
    pub discovered_game_executable_candidates: Vec<String>,
    /// The final executable the backend confirmed (the configured path or
    /// the first candidate): the generated profile's `game.executable_path`.
    pub executable_path: String,
    /// The generated profile's `runtime.working_directory` (the confirmed
    /// executable's parent).
    pub working_directory: String,
}

/// The outcome of validating the request (the backend is authoritative).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallValidationOutcome {
    /// The request may start.
    Passed,
    /// The request was rejected; the variant names its field.
    Invalid(InstallValidationError),
    /// Validation itself could not run.
    Failed(ServiceError),
}

/// Why an install could not start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallStartError {
    /// The backend re-validated and rejected; nothing ran.
    Validation(InstallValidationError),
    /// An install this window started earlier still holds the window's run
    /// slot (`Conflict`, "another run is already active for this window").
    Busy,
    /// The install was cancelled before the installer spawned.
    Cancelled,
    /// A structured field error (`Validation { field }`, e.g. a prefix path
    /// that exists as a file): nothing ran, and the error belongs on its
    /// field.
    Field(ServiceError),
    /// Anything else (prefix provisioning, log creation, a busy prefix,
    /// spawn failure); nothing runs.
    Runtime(ServiceError),
}

/// The start acknowledgement: the installer was spawned. Unlike Run and
/// Update, the install's log path and message arrive only with the result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallStart {
    /// The job id; every event of the run carries it.
    pub run_id: String,
}

/// What a finished run reports: the result after a successful installer, or
/// the error that ended it (the installer's failure text as `Io`, or
/// `Cancelled`). `None` when the job ended before reporting.
pub type InstallCompletion = Result<InstallResult, ServiceError>;

/// The error of a run that ended without a completion (spawn failure after
/// the start, or lost supervision).
pub const NO_COMPLETION: &str = "The installer ended without reporting a result.";

/// The owner-conflict marker (`ActiveJobs`): a `Conflict` carrying this
/// message means this window's earlier run still holds its slot. Other
/// conflicts, notably a busy prefix, stay ordinary runtime errors.
pub const OWNER_BUSY_MESSAGE: &str = "another run is already active for this window";

/// The model's view of a rejected validation: a rejection whose text is one
/// of the backend's validation texts becomes the typed variant (the service
/// reports only a field id and a text); anything else is a validation that
/// could not run.
#[must_use]
pub fn install_validation_failure(error: ServiceError) -> InstallValidationOutcome {
    match InstallValidationError::from_message(&error.message) {
        Some(variant) => InstallValidationOutcome::Invalid(variant),
        None => InstallValidationOutcome::Failed(error),
    }
}

/// The model's view of a failed start: a re-validation, cancellation, the
/// window's busy slot, a structured field error (a prefix path that exists
/// as a file) or a runtime failure. Nothing ran in every case.
#[must_use]
pub fn install_start_failure(error: ServiceError) -> InstallStartError {
    use crate::ServiceErrorKind as K;
    if let Some(variant) = InstallValidationError::from_message(&error.message) {
        return InstallStartError::Validation(variant);
    }
    match error.kind {
        K::Cancelled => InstallStartError::Cancelled,
        K::Conflict if error.message == OWNER_BUSY_MESSAGE => InstallStartError::Busy,
        K::Validation { .. } => InstallStartError::Field(error),
        _ => InstallStartError::Runtime(error),
    }
}

/// Where the suggested default prefix stands (Classic
/// `InstallGamePrefixPathState`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum DefaultPrefixState {
    /// No profile name to resolve from.
    #[default]
    Idle,
    /// A resolution is in flight.
    Loading,
    /// `default_prefix_path` holds the suggestion.
    Ready,
    /// The last resolution failed (`default_prefix_error`).
    Failed,
}

/// Where the install flow is (Classic `InstallGameStage`, with the cancel
/// request, the cancelled end and the window's busy slot made explicit).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum InstallStage {
    /// Nothing ran, or the form is being edited after a run.
    #[default]
    Idle,
    /// The request is being resolved, validated or started; no run yet.
    Preparing,
    /// The installer was spawned and its output streams.
    Running,
    /// Cancel was asked; the run ends once the installer exited.
    Cancelling,
    /// The run ended after Cancel, or was cancelled before it started.
    Cancelled,
    /// The window's earlier install still holds its slot; Cancel ends it.
    Busy,
    /// The installer finished; the final executable needs confirmation.
    ReviewRequired,
    /// The final executable is confirmed; the profile may be handed off.
    ReadyToSave,
    /// The start failed, or the installer ended with an error.
    Failed,
}

/// Why the review is opened (Classic `ProfileReviewSource`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InstallReviewSource {
    /// The installer just finished (Classic opens the review once).
    InstallComplete,
    /// The user pressed "Open Review".
    ManualVerify,
}

impl InstallReviewSource {
    /// Classic's wire id.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            InstallReviewSource::InstallComplete => "install-complete",
            InstallReviewSource::ManualVerify => "manual-verify",
        }
    }
}

/// What the review handoff needs (Classic `InstallProfileReviewPayload`
/// without the generated profile, which the bridge attaches from the
/// result it kept).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallReviewPayload {
    /// The result's profile name, or the form's when the result's is blank.
    pub profile_name: String,
    /// The discovered candidates, the first one recommended.
    pub candidates: Vec<InstallCandidate>,
    /// Where the installer's log was written.
    pub helper_log_path: String,
    /// The service's message.
    pub message: String,
}

/// The actions and results the flow is fed with.
#[derive(Debug, Clone, PartialEq)]
pub enum InstallIntent {
    /// The user edited a field (typing, a picked path).
    SetField {
        /// The edited field.
        field: InstallField,
        /// The new text.
        value: String,
    },
    /// Browse was pressed on a field.
    Browse(InstallField),
    /// The chooser answered.
    PathPicked {
        /// The request the answer belongs to.
        request: u64,
        /// The field that asked.
        field: InstallField,
        /// `Ok(None)` is a cancelled chooser.
        result: Result<Option<String>, ServiceError>,
    },
    /// The default-prefix resolution answered (the suggestion's or the
    /// start's own request).
    DefaultPrefixResolved {
        /// The request the answer belongs to.
        request: u64,
        /// The suggested prefix path.
        result: Result<String, ServiceError>,
    },
    /// Install was pressed: the screen asks for confirmation.
    InstallPressed,
    /// The confirmation was accepted: resolve, validate, then start.
    StartConfirmed,
    /// Validation answered.
    Validated {
        /// The start this belongs to.
        generation: u64,
        /// Whether the request may start.
        outcome: InstallValidationOutcome,
    },
    /// The start answered. The screen attaches the run's stream when the
    /// model then tracks `result`'s run id.
    StartFinished {
        /// The start this belongs to.
        generation: u64,
        /// The acknowledgement, or why nothing ran.
        result: Result<InstallStart, InstallStartError>,
    },
    /// Output of the tracked run arrived (the log itself lives in the view).
    Output {
        /// The run that produced it.
        run_id: String,
    },
    /// The tracked run ended; `None` when it ended without a completion.
    Finished {
        /// The run that ended.
        run_id: String,
        /// The result or the error that ended it.
        completion: Option<InstallCompletion>,
    },
    /// Cancel: `SIGTERM`, then a bounded grace period.
    Cancel,
    /// A discovered candidate was chosen as the final executable.
    SelectCandidate {
        /// The candidate's position in the backend's list.
        index: usize,
    },
    /// "Open Review" was pressed.
    OpenReviewPressed,
    /// Clears the form, the result and the output; cancels a run in flight.
    Reset,
}

/// The service calls the flow needs, as data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallEffect {
    /// Resolves the suggested default prefix of a profile name. The screen
    /// debounces the latest one as Classic does (250 ms after the last
    /// edit); a superseded request's answer is ignored.
    ResolveDefaultPrefix {
        /// Identifies the request so a late answer is ignored.
        request: u64,
        /// The trimmed profile name.
        profile_name: String,
    },
    /// Opens the chooser for a field.
    PickPath {
        /// Identifies the request so a late answer is ignored.
        request: u64,
        /// The field that asked.
        field: InstallField,
    },
    /// Asks the user to confirm the install.
    ConfirmStart,
    /// Validates the request.
    Validate {
        /// The start this belongs to.
        generation: u64,
        /// The request.
        request: InstallGameForm,
    },
    /// Starts the installer.
    Start {
        /// The start this belongs to.
        generation: u64,
        /// The request.
        request: InstallGameForm,
    },
    /// Cancels this window's active install (no-op when there is none).
    CancelRun,
    /// Hands the result to the review step.
    OpenReview {
        /// Why.
        source: InstallReviewSource,
        /// What the review needs.
        payload: InstallReviewPayload,
    },
}

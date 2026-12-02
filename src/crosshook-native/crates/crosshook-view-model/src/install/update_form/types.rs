//! The data of the update view-model: the form, the profile list and the
//! loaded profile, the service's results as the UI sees them, the stage,
//! and the intents and effects of [`super::UpdateGameModel`].

use crate::ServiceError;

use super::super::validation::{UpdateField, UpdateValidationError};

/// The update form: the backend `UpdateGameRequest`'s fields. Every value is
/// the text the user typed, untrimmed; the backend trims and validates.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UpdateGameForm {
    /// The profile to update; set by selecting a profile.
    pub profile_name: String,
    /// The updater executable (required).
    pub updater_path: String,
    /// The Proton `proton` script (required).
    pub proton_path: String,
    /// The existing prefix (required).
    pub prefix_path: String,
    /// Never edited: Classic always sends it empty, and it is kept only so
    /// the request keeps the backend's shape.
    pub steam_client_install_path: String,
}

impl UpdateGameForm {
    /// The field's text.
    #[must_use]
    pub fn text(&self, field: UpdateField) -> &str {
        match field {
            UpdateField::ProfileName => &self.profile_name,
            UpdateField::UpdaterPath => &self.updater_path,
            UpdateField::ProtonPath => &self.proton_path,
            UpdateField::PrefixPath => &self.prefix_path,
            UpdateField::SteamClientInstallPath => &self.steam_client_install_path,
        }
    }

    /// Replaces the field's text.
    pub fn set(&mut self, field: UpdateField, value: impl Into<String>) {
        let slot = match field {
            UpdateField::ProfileName => &mut self.profile_name,
            UpdateField::UpdaterPath => &mut self.updater_path,
            UpdateField::ProtonPath => &mut self.proton_path,
            UpdateField::PrefixPath => &mut self.prefix_path,
            UpdateField::SteamClientInstallPath => &mut self.steam_client_install_path,
        };
        *slot = value.into();
    }

    /// The profile name as the backend resolves it (trimmed).
    #[must_use]
    pub fn resolved_profile_name(&self) -> &str {
        self.profile_name.trim()
    }
}

/// The `update_game` response as the UI sees it: the service's launch
/// message and log path plus the run id that tags the run's events (the app
/// service's `UpdateGameResponse`). `succeeded` is always true here, as a
/// failed spawn rejects the start instead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateResult {
    /// Whether the updater was spawned.
    pub succeeded: bool,
    /// The service's launch message.
    pub message: String,
    /// Where the run's log is written.
    pub helper_log_path: String,
    /// The job id; every event of the run carries it.
    pub run_id: String,
}

/// How the updater run ended: `code` for a natural exit, `signal` when
/// terminated (the app service's `ProcessCompletion`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UpdateCompletion {
    /// Exit code of a natural exit.
    pub code: Option<i32>,
    /// Signal number that terminated the process.
    pub signal: Option<i32>,
}

impl UpdateCompletion {
    /// The error of an unsuccessful end, Classic's `update-complete`
    /// mapping; `None` for exit code `0`.
    #[must_use]
    pub fn failure(self) -> Option<String> {
        match (self.code, self.signal) {
            (Some(0), _) => None,
            (Some(code), _) => Some(format!("Update process exited with code {code}.")),
            (None, Some(_)) => Some("Update process was terminated by a signal.".to_owned()),
            (None, None) => Some(NO_COMPLETION.to_owned()),
        }
    }
}

/// The error of a run that ended without a completion (the job was
/// cancelled before it could report, or supervision was lost).
pub const NO_COMPLETION: &str = "Update process ended without an exit status.";

/// The model's view of a rejected validation (see the install flow's
/// `install_validation_failure`).
#[must_use]
pub fn update_validation_failure(error: ServiceError) -> UpdateValidationOutcome {
    match UpdateValidationError::from_message(&error.message) {
        Some(variant) => UpdateValidationOutcome::Invalid(variant),
        None => UpdateValidationOutcome::Failed(error),
    }
}

/// The model's view of a failed start (see the install flow's
/// `install_start_failure`).
#[must_use]
pub fn update_start_failure(error: ServiceError) -> UpdateStartError {
    use crate::ServiceErrorKind as K;
    if let Some(variant) = UpdateValidationError::from_message(&error.message) {
        return UpdateStartError::Validation(variant);
    }
    match error.kind {
        K::Cancelled => UpdateStartError::Cancelled,
        K::Conflict if error.message == crate::install::OWNER_BUSY_MESSAGE => {
            UpdateStartError::Busy
        }
        K::Validation { .. } => UpdateStartError::Field(error),
        _ => UpdateStartError::Runtime(error),
    }
}

/// The outcome of validating the request (the backend is authoritative).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateValidationOutcome {
    /// The request may start.
    Passed,
    /// The request was rejected; the variant names its field.
    Invalid(UpdateValidationError),
    /// Validation itself could not run.
    Failed(ServiceError),
}

/// Why an update could not start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateStartError {
    /// The backend re-validated and rejected; nothing ran.
    Validation(UpdateValidationError),
    /// An update this window started earlier still holds the window's run
    /// slot (`Conflict`, "another run is already active for this window").
    Busy,
    /// The update was cancelled before the updater spawned.
    Cancelled,
    /// A structured field error (`Validation { field }`): nothing ran, and
    /// the error belongs on its field.
    Field(ServiceError),
    /// Anything else (a busy prefix, log creation, spawn failure); nothing
    /// runs.
    Runtime(ServiceError),
}

/// What listing the profiles found: the `proton_run` profiles a update can
/// target, and how many others could not be loaded (Classic `loadProfiles`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UpdateProfileList {
    /// The profiles whose launch method is `proton_run`, in list order.
    pub proton_run_profiles: Vec<String>,
    /// Profiles that failed to load; they are skipped, not fatal.
    pub skipped: usize,
}

impl UpdateProfileList {
    /// Classic's note when some profiles could not be loaded; `None` when
    /// all loaded.
    #[must_use]
    pub fn skipped_error(&self) -> Option<String> {
        (self.skipped > 0).then(|| format!("{} profile(s) could not be loaded.", self.skipped))
    }
}

/// What the screen reads from the selected profile (Classic
/// `populateFromProfile`): the two paths it fills the form with, and the
/// cover source of the hero.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UpdateProfileSource {
    /// The profile's `runtime.proton_path`.
    pub proton_path: String,
    /// The profile's `runtime.prefix_path`.
    pub prefix_path: String,
    /// The profile's Steam App ID.
    pub steam_app_id: String,
    /// The profile's custom cover art path.
    pub custom_cover_art_path: String,
}

impl UpdateProfileSource {
    /// The hero's cover source (Classic `profileCoverSource`): the Steam
    /// App ID when set, and the custom cover art when set.
    #[must_use]
    pub fn cover_source(&self) -> UpdateCoverSource {
        let steam_app_id = self.steam_app_id.trim();
        UpdateCoverSource {
            steam_app_id: (!steam_app_id.is_empty()).then(|| steam_app_id.to_owned()),
            custom_cover_art_path: self.custom_cover_art_path.trim().to_owned(),
        }
    }
}

/// Where the hero's cover comes from after a profile was selected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateCoverSource {
    /// The Steam App ID, when the profile has one.
    pub steam_app_id: Option<String>,
    /// The custom cover art path, trimmed (empty when none).
    pub custom_cover_art_path: String,
}

/// Where the update flow is (Classic `UpdateGameStage`, with the cancel
/// request, the cancelled end and the window's busy slot made explicit).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum UpdateStage {
    /// Nothing ran, or the form is being edited after a run.
    #[default]
    Idle,
    /// The request is being validated or started; no run is tracked yet.
    Preparing,
    /// The updater was spawned and its output streams.
    Running,
    /// Cancel was asked; the run ends once the updater exited.
    Cancelling,
    /// The run ended after Cancel, or was cancelled before it started.
    Cancelled,
    /// The window's earlier update still holds its slot; Cancel ends it.
    Busy,
    /// The updater exited with code `0`.
    Complete,
    /// The start failed, or the updater ended with a non-zero code, a
    /// signal or no status.
    Failed,
}

/// The actions and results the flow is fed with.
#[derive(Debug, Clone, PartialEq)]
pub enum UpdateIntent {
    /// The screen is shown: lists the profiles.
    Mount,
    /// List again.
    ReloadProfiles,
    /// The profile list answered.
    ProfilesLoaded {
        /// The request the answer belongs to.
        request: u64,
        /// The `proton_run` profiles on success.
        result: Result<UpdateProfileList, ServiceError>,
    },
    /// A profile was chosen in the select.
    SelectProfile {
        /// The profile's name.
        name: String,
    },
    /// The chosen profile answered.
    ProfileLoaded {
        /// The request the answer belongs to.
        request: u64,
        /// The name that asked.
        name: String,
        /// What the profile holds.
        result: Result<UpdateProfileSource, ServiceError>,
    },
    /// The user edited a field (typing, a picked path).
    SetField {
        /// The edited field.
        field: UpdateField,
        /// The new text.
        value: String,
    },
    /// Browse was pressed on a field.
    Browse(UpdateField),
    /// The chooser answered.
    PathPicked {
        /// The request the answer belongs to.
        request: u64,
        /// The field that asked.
        field: UpdateField,
        /// `Ok(None)` is a cancelled chooser.
        result: Result<Option<String>, ServiceError>,
    },
    /// Apply Update was pressed: the screen asks for confirmation.
    StartPressed,
    /// The confirmation was accepted: validate, then start.
    StartConfirmed,
    /// Validation answered.
    Validated {
        /// The start this belongs to.
        generation: u64,
        /// Whether the request may start.
        outcome: UpdateValidationOutcome,
    },
    /// The start answered. The screen attaches the run's stream when the
    /// model then tracks `result`'s run id.
    StartFinished {
        /// The start this belongs to.
        generation: u64,
        /// The acknowledgement, or why nothing ran.
        result: Result<UpdateResult, UpdateStartError>,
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
        /// How it ended.
        completion: Option<UpdateCompletion>,
    },
    /// Cancel: `SIGTERM`, then a bounded grace period.
    Cancel,
    /// Clears the form, the result and the output; cancels a run in flight.
    Reset,
}

/// The service calls the flow needs, as data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateEffect {
    /// Lists the profiles and keeps the `proton_run` ones (Classic loads
    /// each one; the bridge does the same).
    LoadProfiles {
        /// Identifies the request so a late answer is ignored.
        request: u64,
    },
    /// Loads the chosen profile.
    LoadProfile {
        /// Identifies the request so a late answer is ignored.
        request: u64,
        /// The profile's name.
        name: String,
    },
    /// Opens the chooser for a field.
    PickPath {
        /// Identifies the request so a late answer is ignored.
        request: u64,
        /// The field that asked.
        field: UpdateField,
    },
    /// Asks the user to confirm the update.
    ConfirmStart,
    /// Validates the request.
    Validate {
        /// The start this belongs to.
        generation: u64,
        /// The request.
        request: UpdateGameForm,
    },
    /// Starts the updater.
    Start {
        /// The start this belongs to.
        generation: u64,
        /// The request.
        request: UpdateGameForm,
    },
    /// Cancels this window's active update (no-op when there is none).
    CancelRun,
}

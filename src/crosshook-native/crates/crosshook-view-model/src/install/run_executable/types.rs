//! The data of the Run EXE/MSI view-model: the form, its fields, the stage,
//! the service's validation, start and completion results as the UI sees
//! them, and the intents and effects of [`super::RunExecutableModel`].

use crate::launch::LaunchPreview;
use crate::profile::editor::{FileFilter, PickerSpec, PickerTarget, ProtonInstallOption};
use crate::ServiceError;

/// One field of the Run EXE/MSI form. [`RunField::id`] is the name the
/// backend's `RunExecutableValidationError::field()` reports, so a backend
/// validation error lands on its field without parsing any message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RunField {
    /// The `.exe` or `.msi` to run.
    ExecutablePath,
    /// The Proton `proton` script.
    ProtonPath,
    /// The Wine prefix; empty asks for a throwaway one.
    PrefixPath,
    /// The process working directory; empty defaults to the executable's.
    WorkingDirectory,
    /// Never edited: Classic always sends it empty, and it is kept only so
    /// the request keeps the backend's shape.
    SteamClientInstallPath,
}

impl RunField {
    /// The fields the form edits, in Tab order.
    pub const EDITABLE: [RunField; 4] = [
        RunField::ExecutablePath,
        RunField::ProtonPath,
        RunField::PrefixPath,
        RunField::WorkingDirectory,
    ];

    /// Backend field id (also the focus id suffix of the field's input).
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            RunField::ExecutablePath => "executable_path",
            RunField::ProtonPath => "proton_path",
            RunField::PrefixPath => "prefix_path",
            RunField::WorkingDirectory => "working_directory",
            RunField::SteamClientInstallPath => "steam_client_install_path",
        }
    }

    /// The field from a backend id, or `None` for any other text.
    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        [
            RunField::ExecutablePath,
            RunField::ProtonPath,
            RunField::PrefixPath,
            RunField::WorkingDirectory,
            RunField::SteamClientInstallPath,
        ]
        .into_iter()
        .find(|field| field.id() == id)
    }

    /// The label above the field (Classic `InstallField` / `ProtonPathField`).
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            RunField::ExecutablePath => "Executable",
            RunField::ProtonPath => "Proton Path",
            RunField::PrefixPath => "Prefix Path (optional)",
            RunField::WorkingDirectory => "Working Directory (optional)",
            RunField::SteamClientInstallPath => "Steam Client Install Path",
        }
    }

    /// The input's placeholder text.
    #[must_use]
    pub const fn placeholder(self) -> &'static str {
        match self {
            RunField::ExecutablePath => "/mnt/media/setup.exe or /mnt/media/installer.msi",
            RunField::ProtonPath => {
                "/home/user/.steam/root/steamapps/common/Proton - Experimental/proton"
            }
            RunField::PrefixPath => "Auto: ~/.local/share/crosshook/prefixes/_run-adhoc/<slug>",
            RunField::WorkingDirectory => "Defaults to the executable's parent directory",
            RunField::SteamClientInstallPath => "",
        }
    }

    /// The help text under the field.
    #[must_use]
    pub const fn help(self) -> &'static str {
        match self {
            RunField::ExecutablePath => "Choose any .exe or .msi to run inside the Proton prefix.",
            RunField::ProtonPath => {
                "Pick a detected Proton install to fill this field automatically, or edit the path manually."
            }
            RunField::PrefixPath => {
                "Leave empty to auto-create a throwaway prefix under _run-adhoc/."
            }
            RunField::WorkingDirectory => "Optional override for the process current directory.",
            RunField::SteamClientInstallPath => "",
        }
    }

    /// What the field's Browse button asks the file chooser for; `None` for
    /// a field without a Browse button.
    #[must_use]
    pub const fn picker(self) -> Option<PickerSpec> {
        const WINDOWS_EXECUTABLE: FileFilter = FileFilter {
            name: "Windows Executable",
            extensions: &["exe", "msi"],
            mime_types: &[],
        };
        match self {
            RunField::ExecutablePath => Some(PickerSpec {
                title: "Select Executable",
                target: PickerTarget::File {
                    filter: Some(WINDOWS_EXECUTABLE),
                },
                recent: None,
            }),
            RunField::ProtonPath => Some(PickerSpec {
                title: "Select Proton Executable",
                target: PickerTarget::File { filter: None },
                recent: None,
            }),
            RunField::PrefixPath => Some(PickerSpec {
                title: "Select Prefix Directory",
                target: PickerTarget::Directory,
                recent: None,
            }),
            RunField::WorkingDirectory => Some(PickerSpec {
                title: "Select Working Directory",
                target: PickerTarget::Directory,
                recent: None,
            }),
            RunField::SteamClientInstallPath => None,
        }
    }
}

/// The Run EXE/MSI form: the backend request's fields (Classic
/// `RunExecutableRequest`). Every value is the text the user typed, untrimmed;
/// the backend trims and validates.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunExecutableForm {
    /// The executable to run (required).
    pub executable_path: String,
    /// The Proton script to run it with (required).
    pub proton_path: String,
    /// Optional prefix; empty asks for a throwaway one under `_run-adhoc/`.
    pub prefix_path: String,
    /// Optional working directory.
    pub working_directory: String,
    /// Always empty here (see [`RunField::SteamClientInstallPath`]).
    pub steam_client_install_path: String,
}

impl RunExecutableForm {
    /// The field's text.
    #[must_use]
    pub fn text(&self, field: RunField) -> &str {
        match field {
            RunField::ExecutablePath => &self.executable_path,
            RunField::ProtonPath => &self.proton_path,
            RunField::PrefixPath => &self.prefix_path,
            RunField::WorkingDirectory => &self.working_directory,
            RunField::SteamClientInstallPath => &self.steam_client_install_path,
        }
    }

    /// Replaces the field's text.
    pub fn set(&mut self, field: RunField, value: impl Into<String>) {
        let slot = match field {
            RunField::ExecutablePath => &mut self.executable_path,
            RunField::ProtonPath => &mut self.proton_path,
            RunField::PrefixPath => &mut self.prefix_path,
            RunField::WorkingDirectory => &mut self.working_directory,
            RunField::SteamClientInstallPath => &mut self.steam_client_install_path,
        };
        *slot = value.into();
    }

    /// Whether both required inputs hold something other than whitespace
    /// (Classic `canStart`'s form half; the backend stays authoritative).
    #[must_use]
    pub fn has_required(&self) -> bool {
        !self.executable_path.trim().is_empty() && !self.proton_path.trim().is_empty()
    }

    /// What the pipeline preview reads: every field, trimmed. Two forms with
    /// the same key ask for the same preview.
    #[must_use]
    pub fn preview_key(&self) -> [String; 4] {
        [
            self.executable_path.trim().to_owned(),
            self.proton_path.trim().to_owned(),
            self.prefix_path.trim().to_owned(),
            self.working_directory.trim().to_owned(),
        ]
    }
}

/// The snake-case discriminants of the backend's
/// `RunExecutableValidationError`. The UI never matches on the wire name; the
/// bridge converts the typed variant, and [`RunValidationError::message`] is
/// the same fixed text the backend sends (pinned by the `app`-feature tests).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunValidationError {
    /// `executable_path_required`
    ExecutablePathRequired,
    /// `executable_path_not_absolute`
    ExecutablePathNotAbsolute,
    /// `executable_path_missing`
    ExecutablePathMissing,
    /// `executable_path_not_file`
    ExecutablePathNotFile,
    /// `executable_path_not_windows_executable`
    ExecutablePathNotWindowsExecutable,
    /// `proton_path_required`
    ProtonPathRequired,
    /// `proton_path_not_absolute`
    ProtonPathNotAbsolute,
    /// `proton_path_missing`
    ProtonPathMissing,
    /// `proton_path_not_executable`
    ProtonPathNotExecutable,
    /// `prefix_path_not_absolute`
    PrefixPathNotAbsolute,
    /// `prefix_path_missing`
    PrefixPathMissing,
    /// `prefix_path_not_directory`
    PrefixPathNotDirectory,
}

impl RunValidationError {
    /// Every variant, in the backend enum's order.
    pub const ALL: [RunValidationError; 12] = [
        RunValidationError::ExecutablePathRequired,
        RunValidationError::ExecutablePathNotAbsolute,
        RunValidationError::ExecutablePathMissing,
        RunValidationError::ExecutablePathNotFile,
        RunValidationError::ExecutablePathNotWindowsExecutable,
        RunValidationError::ProtonPathRequired,
        RunValidationError::ProtonPathNotAbsolute,
        RunValidationError::ProtonPathMissing,
        RunValidationError::ProtonPathNotExecutable,
        RunValidationError::PrefixPathNotAbsolute,
        RunValidationError::PrefixPathMissing,
        RunValidationError::PrefixPathNotDirectory,
    ];

    /// The field the error is about (the backend's `field()`).
    #[must_use]
    pub const fn field(self) -> RunField {
        use RunValidationError as V;
        match self {
            V::ExecutablePathRequired
            | V::ExecutablePathNotAbsolute
            | V::ExecutablePathMissing
            | V::ExecutablePathNotFile
            | V::ExecutablePathNotWindowsExecutable => RunField::ExecutablePath,
            V::ProtonPathRequired
            | V::ProtonPathNotAbsolute
            | V::ProtonPathMissing
            | V::ProtonPathNotExecutable => RunField::ProtonPath,
            V::PrefixPathNotAbsolute | V::PrefixPathMissing | V::PrefixPathNotDirectory => {
                RunField::PrefixPath
            }
        }
    }

    /// The user-facing text, the backend's own wording.
    #[must_use]
    pub fn message(self) -> String {
        use RunValidationError as V;
        match self {
            V::ExecutablePathRequired => "The executable path is required.",
            V::ExecutablePathNotAbsolute => "The executable path must be an absolute path.",
            V::ExecutablePathMissing => "The executable path does not exist.",
            V::ExecutablePathNotFile => "The executable path must be a file.",
            V::ExecutablePathNotWindowsExecutable => {
                "The executable path must point to a Windows .exe or .msi file."
            }
            V::ProtonPathRequired => "A Proton path is required.",
            V::ProtonPathNotAbsolute => "The Proton path must be an absolute path.",
            V::ProtonPathMissing => "The Proton path does not exist.",
            V::ProtonPathNotExecutable => "The Proton path does not point to an executable file.",
            V::PrefixPathNotAbsolute => "The prefix path must be an absolute path.",
            V::PrefixPathMissing => "The prefix path does not exist.",
            V::PrefixPathNotDirectory => "The prefix path must be a directory.",
        }
        .to_owned()
    }
}

/// Where validation errors show: at most one per field, plus one general
/// error (Classic `RunExecutableValidationState`). A field error and a general
/// error never show at once.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunValidationState {
    field_errors: Vec<(RunField, String)>,
    general_error: Option<String>,
}

impl RunValidationState {
    /// The field's error, if any.
    #[must_use]
    pub fn field_error(&self, field: RunField) -> Option<&str> {
        self.field_errors
            .iter()
            .find(|(f, _)| *f == field)
            .map(|(_, message)| message.as_str())
    }

    /// The error that belongs to no field.
    #[must_use]
    pub fn general_error(&self) -> Option<&str> {
        self.general_error.as_deref()
    }

    /// Puts an error on `field` and clears the general error.
    pub fn set_field_error(&mut self, field: RunField, message: impl Into<String>) {
        self.clear_field(field);
        self.field_errors.push((field, message.into()));
        self.general_error = None;
    }

    /// Removes the field's error (an edit clears it, as in Classic).
    pub fn clear_field(&mut self, field: RunField) {
        self.field_errors.retain(|(f, _)| *f != field);
    }

    /// Shows `message` under no field and clears every field error.
    pub fn set_general_error(&mut self, message: impl Into<String>) {
        self.field_errors.clear();
        self.general_error = Some(message.into());
    }

    /// Whether any error shows.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.field_errors.is_empty() && self.general_error.is_none()
    }
}

/// The outcome of validating the request (the backend is authoritative; the
/// form only checks that the two required inputs are non-blank).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunValidationOutcome {
    /// The request may start.
    Passed,
    /// The request was rejected; the variant names its field.
    Invalid(RunValidationError),
    /// Validation itself could not run.
    Failed(ServiceError),
}

/// Why a run could not start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunStartError {
    /// The backend re-validated and rejected; nothing ran.
    Validation(RunValidationError),
    /// A run this window started earlier still holds the window's run slot
    /// (`Conflict`, "another run is already active for this window").
    Busy,
    /// The run was cancelled or stopped before its executable spawned.
    Cancelled,
    /// Anything else (prefix provisioning, log creation, a busy prefix, spawn
    /// failure); nothing runs.
    Runtime(ServiceError),
}

/// How a run ended: `code` for a natural exit, `signal` when terminated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunCompletion {
    /// Exit code of a natural exit.
    pub code: Option<i32>,
    /// Signal number that terminated the process.
    pub signal: Option<i32>,
}

impl RunCompletion {
    /// The error of an unsuccessful end, Classic `completionError`; `None`
    /// for exit code `0`.
    #[must_use]
    pub fn failure(self) -> Option<String> {
        match (self.code, self.signal) {
            (Some(0), _) => None,
            (Some(code), _) => Some(format!("Run process exited with code {code}.")),
            (None, Some(signal)) => Some(format!("Run process was terminated by signal {signal}.")),
            (None, None) => Some("Run process ended without an exit status.".to_owned()),
        }
    }
}

/// The text of a run that ended without a completion (the job was cancelled
/// before it could report, or supervision was lost).
pub const NO_COMPLETION: &str = "Run process ended without an exit status.";

/// The start acknowledgement: the run's id and the paths the UI shows while
/// it runs. `succeeded` is always true here, as a failed spawn rejects the
/// start instead (Classic `RunExecutableResult`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunResult {
    /// The service's launch message ("Executable launched.").
    pub message: String,
    /// Where the run's log is written.
    pub helper_log_path: String,
    /// The prefix the run uses (the auto-resolved throwaway one when the
    /// form's prefix was empty).
    pub resolved_prefix_path: String,
    /// The job id; every event of the run carries it.
    pub run_id: String,
}

/// Where the Run EXE/MSI flow is (Classic `RunExecutableStage`, with the
/// cancel and stop requests and the cancelled end made explicit).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum RunStage {
    /// Nothing ran, or the form is being edited after a run.
    #[default]
    Idle,
    /// The request is being validated or started; no run is tracked yet.
    Preparing,
    /// The executable was spawned and its output streams.
    Running,
    /// Cancel was asked; the run ends once the executable exited.
    Cancelling,
    /// Stop was asked; the run ends once the executable was killed.
    Stopping,
    /// The window's earlier run still holds its slot; Cancel or Stop ends it.
    Busy,
    /// The executable exited with code `0`.
    Succeeded,
    /// The start failed, or the executable ended with a non-zero code, a
    /// signal it did not ask for, or no status.
    Failed,
    /// The run ended after Cancel or Stop.
    Cancelled,
}

/// The actions and results the flow is fed with.
#[derive(Debug, Clone, PartialEq)]
pub enum RunIntent {
    /// The screen is shown: lists the Proton installs.
    Mount,
    /// The user edited a field (typing, a picked path, a chosen install).
    SetField {
        /// The edited field.
        field: RunField,
        /// The new text.
        value: String,
    },
    /// Browse was pressed on a field.
    Browse(RunField),
    /// The chooser answered.
    PathPicked {
        /// The request the answer belongs to.
        request: u64,
        /// The field that asked.
        field: RunField,
        /// `Ok(None)` is a cancelled chooser.
        result: Result<Option<String>, ServiceError>,
    },
    /// Detect again.
    ReloadProtonInstalls,
    /// Proton discovery answered.
    ProtonInstallsLoaded {
        /// The request the answer belongs to.
        request: u64,
        /// Sorted by the model on success.
        result: Result<Vec<ProtonInstallOption>, ServiceError>,
    },
    /// The pipeline preview answered.
    PreviewLoaded {
        /// The preview sequence the answer belongs to.
        seq: u64,
        /// A failed preview shows no pipeline detail (Classic).
        result: Result<Box<LaunchPreview>, ServiceError>,
    },
    /// Run was pressed: the screen asks for confirmation.
    RunPressed,
    /// The confirmation was accepted: validate, then start.
    StartConfirmed,
    /// Validation answered.
    Validated {
        /// The start this belongs to.
        generation: u64,
        /// Whether the request may start.
        outcome: RunValidationOutcome,
    },
    /// The start answered. The screen attaches the run's stream when the
    /// model then tracks `result`'s run id.
    StartFinished {
        /// The start this belongs to.
        generation: u64,
        /// The acknowledgement, or why nothing ran.
        result: Result<RunResult, RunStartError>,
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
        completion: Option<RunCompletion>,
    },
    /// Cancel: `SIGTERM`, then a bounded grace period.
    Cancel,
    /// Stop: `SIGKILL` at once, then the prefix sweep.
    Stop,
    /// Clears the form, the result and the output; cancels a run in flight.
    Reset,
}

/// The service calls the flow needs, as data.
#[derive(Debug, Clone, PartialEq)]
pub enum RunEffect {
    /// Lists the detected Proton installs (the backend's default Steam root).
    ListProtonInstalls {
        /// Identifies the request so a late answer is ignored.
        request: u64,
    },
    /// Opens the chooser for a field.
    PickPath {
        /// Identifies the request so a late answer is ignored.
        request: u64,
        /// The field that asked.
        field: RunField,
    },
    /// Builds the pipeline preview of the form's current inputs. The screen
    /// debounces this as Classic does (400 ms after the last edit).
    Preview {
        /// The preview sequence; only the newest answer applies.
        seq: u64,
        /// The form as it was when asked.
        request: RunExecutableForm,
    },
    /// Asks the user to confirm the run.
    ConfirmStart,
    /// Validates the request.
    Validate {
        /// The start this belongs to.
        generation: u64,
        /// The request.
        request: RunExecutableForm,
    },
    /// Starts the run.
    Start {
        /// The start this belongs to.
        generation: u64,
        /// The request.
        request: RunExecutableForm,
    },
    /// Cancels this window's active run (no-op when there is none).
    CancelRun,
    /// Stops this window's active run (no-op when there is none).
    StopRun,
}

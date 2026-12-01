use std::error::Error;
use std::os::unix::process::ExitStatusExt;
use std::process::ExitStatus;

pub(crate) const EXIT_GENERAL_ERROR: i32 = 1;
pub(crate) const EXIT_PROFILE_NOT_FOUND: i32 = 3;
pub(crate) const EXIT_LAUNCH_FAILURE: i32 = 4;

pub(crate) enum CliError {
    ProfileNotFound(String),
    /// The launch did not start, or its outcome could not be shown.
    LaunchFailure(String),
    /// The launched process started and ended unsuccessfully.
    ProcessExited(ExitStatus),
    General(String),
}

impl std::fmt::Display for CliError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ProfileNotFound(msg) => write!(f, "{msg}"),
            Self::LaunchFailure(msg) => write!(f, "{msg}"),
            Self::ProcessExited(status) => {
                write!(f, "launch process exited with status {status}")
            }
            Self::General(msg) => write!(f, "{msg}"),
        }
    }
}

impl CliError {
    pub(crate) fn exit_code(&self) -> i32 {
        match self {
            Self::ProfileNotFound(_) => EXIT_PROFILE_NOT_FOUND,
            Self::LaunchFailure(_) => EXIT_LAUNCH_FAILURE,
            // The process's own code, or the shell convention for a signal.
            Self::ProcessExited(status) => status
                .code()
                .or_else(|| status.signal().map(|signal| 128 + signal))
                .unwrap_or(EXIT_LAUNCH_FAILURE),
            Self::General(_) => EXIT_GENERAL_ERROR,
        }
    }
}

impl From<Box<dyn Error>> for CliError {
    fn from(error: Box<dyn Error>) -> Self {
        Self::General(error.to_string())
    }
}

impl From<String> for CliError {
    fn from(msg: String) -> Self {
        Self::General(msg)
    }
}

impl From<&str> for CliError {
    fn from(msg: &str) -> Self {
        Self::General(msg.to_string())
    }
}

impl From<serde_json::Error> for CliError {
    fn from(error: serde_json::Error) -> Self {
        Self::General(error.to_string())
    }
}

impl From<crosshook_core::export::diagnostics::DiagnosticBundleError> for CliError {
    fn from(error: crosshook_core::export::diagnostics::DiagnosticBundleError) -> Self {
        Self::General(error.to_string())
    }
}

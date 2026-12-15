use std::error::Error;
use std::os::unix::process::ExitStatusExt;
use std::process::ExitStatus;

use crosshook_core::profile::ProfileStoreError;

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

/// Maps a [`ProfileStoreError`] from loading `profile_name`: only a missing
/// profile file is [`CliError::ProfileNotFound`] (exit 3); an invalid name,
/// an unreadable file or invalid TOML is a [`CliError::General`] (exit 1).
pub(crate) fn profile_load_error(profile_name: &str, error: ProfileStoreError) -> CliError {
    match error {
        error @ ProfileStoreError::NotFound(_) => {
            CliError::ProfileNotFound(format!("profile \"{profile_name}\" not found: {error}"))
        }
        other => CliError::General(format!(
            "failed to load profile \"{profile_name}\": {other}"
        )),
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

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    #[test]
    fn missing_profile_file_maps_to_profile_not_found() {
        let error = profile_load_error(
            "example",
            ProfileStoreError::NotFound(PathBuf::from("/profiles/example.toml")),
        );
        assert_eq!(error.exit_code(), EXIT_PROFILE_NOT_FOUND);
        assert_eq!(
            error.to_string(),
            "profile \"example\" not found: profile file not found: /profiles/example.toml"
        );
    }

    #[test]
    fn invalid_toml_is_a_general_error() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("bad.toml"), "[game").unwrap();
        let store = crosshook_core::profile::ProfileStore::with_base_path(dir.path().into());
        let load_error = store.load("bad").unwrap_err();
        assert!(matches!(load_error, ProfileStoreError::TomlDe(_)));
        let error = profile_load_error("bad", load_error);
        assert_eq!(error.exit_code(), EXIT_GENERAL_ERROR);
        let message = error.to_string();
        assert!(
            message.starts_with("failed to load profile \"bad\": "),
            "{message}"
        );
        assert!(!message.contains("not found"), "{message}");
    }

    #[test]
    fn io_and_invalid_name_errors_are_general_errors() {
        let io = ProfileStoreError::Io(std::io::Error::from(std::io::ErrorKind::PermissionDenied));
        assert_eq!(profile_load_error("x", io).exit_code(), EXIT_GENERAL_ERROR);
        let invalid = ProfileStoreError::InvalidName("../x".to_string());
        assert_eq!(
            profile_load_error("../x", invalid).exit_code(),
            EXIT_GENERAL_ERROR
        );
    }
}

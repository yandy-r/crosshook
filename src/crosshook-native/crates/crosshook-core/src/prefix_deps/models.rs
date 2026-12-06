use serde::{Deserialize, Serialize};

/// State of a prefix dependency package.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DependencyState {
    #[default]
    Unknown,
    Installed,
    Missing,
    InstallFailed,
    CheckFailed,
    UserSkipped,
}

/// Status of a single prefix dependency for IPC/UI.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrefixDependencyStatus {
    pub package_name: String,
    pub state: DependencyState,
    pub checked_at: Option<String>,
    pub installed_at: Option<String>,
    pub last_error: Option<String>,
}

/// Result of detecting winetricks/protontricks binary.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BinaryDetectionResult {
    pub found: bool,
    pub binary_path: Option<String>,
    pub binary_name: String,
    pub tool_type: Option<PrefixDepsTool>,
    pub source: String,
}

/// Resolved dependency tool identity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrefixDepsTool {
    Winetricks,
    Protontricks,
}

/// Lifecycle state for restoring a prefix's captured Windows compatibility tier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrefixVersionRestoreState {
    NotRequired,
    Pending,
    Succeeded,
    Failed,
}

/// Durable information needed to restore a prefix Windows compatibility tier.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrefixVersionRestorePlan {
    pub binary_path: String,
    pub prefix_path: String,
    pub tool_type: PrefixDepsTool,
    pub steam_app_id: Option<String>,
    pub restore_verb: String,
    /// The profile's Proton build that a winetricks restore runs with. Not
    /// journaled: recovery looks it up from the row's profile.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proton_path: Option<String>,
}

/// Result of a compatibility-tier restoration attempt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrefixVersionRestoreOutcome {
    pub state: PrefixVersionRestoreState,
    pub error: Option<String>,
}

/// Separate dependency-install and compatibility-restore results.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrefixDependencyInstallOutcome {
    pub install_succeeded: bool,
    pub install_exit_code: Option<i32>,
    pub install_error: Option<String>,
    pub restore_state: PrefixVersionRestoreState,
    pub restore_error: Option<String>,
}

/// Errors specific to prefix dependency operations.
#[derive(Debug)]
pub enum PrefixDepsError {
    PrefixNotInitialized {
        path: String,
    },
    ValidationError(String),
    /// The tool ran and failed. `stderr` is sanitized output for the log
    /// only; the user-facing text carries just the exit code and `hint`.
    ProcessFailed {
        exit_code: Option<i32>,
        stderr: String,
        /// Fixed, path-free hint for a known cause
        /// ([`wine_failure_hint`](super::runner::wine_failure_hint)).
        hint: Option<&'static str>,
    },
    Timeout {
        seconds: u64,
    },
    /// winetricks was asked to run without the profile's Proton build.
    ProtonRequired,
    /// The profile's Proton build has no usable `wine` and `wineserver`.
    ProtonWineNotFound,
}

/// Text of [`PrefixDepsError::ProtonRequired`].
pub const MSG_PROTON_REQUIRED: &str =
    "winetricks must run with this profile's Proton build, never the system Wine: set the profile's Proton path";
/// Text of [`PrefixDepsError::ProtonWineNotFound`].
pub const MSG_PROTON_WINE_NOT_FOUND: &str = "the profile's Proton build has no wine and wineserver binaries (files/bin or dist/bin); check the profile's Proton path";

impl std::fmt::Display for PrefixDepsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::PrefixNotInitialized { path } => {
                write!(f, "WINE prefix not initialized at {path}")
            }
            Self::ValidationError(msg) => write!(f, "validation error: {msg}"),
            Self::ProcessFailed {
                exit_code, hint, ..
            } => {
                f.write_str("process failed (")?;
                match exit_code {
                    Some(code) => write!(f, "exit code {code}")?,
                    None => f.write_str("no exit code")?,
                }
                match hint {
                    Some(hint) => write!(f, "): {hint}"),
                    None => f.write_str("); the tool's output is in the CrossHook log"),
                }
            }
            Self::Timeout { seconds } => write!(f, "operation timed out after {seconds}s"),
            Self::ProtonRequired => f.write_str(MSG_PROTON_REQUIRED),
            Self::ProtonWineNotFound => f.write_str(MSG_PROTON_WINE_NOT_FOUND),
        }
    }
}

impl std::error::Error for PrefixDepsError {}

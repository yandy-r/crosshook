use std::error::Error;
use std::fmt;

use super::issues::{LaunchValidationIssue, ValidationSeverity};
use crate::launch::command_arguments::CommandArgumentResolveError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValidationError {
    GamePathRequired,
    GamePathMissing,
    GamePathNotFile,
    TrainerPathRequired,
    TrainerHostPathRequired,
    TrainerHostPathMissing,
    TrainerHostPathNotFile,
    SteamAppIdRequired,
    SteamCompatDataPathRequired,
    SteamCompatDataPathMissing,
    SteamCompatDataPathNotDirectory,
    SteamProtonPathRequired,
    SteamProtonPathMissing,
    SteamProtonPathNotExecutable,
    SteamClientInstallPathRequired,
    RuntimePrefixPathRequired,
    RuntimePrefixPathMissing,
    RuntimePrefixPathNotDirectory,
    RuntimeProtonPathRequired,
    RuntimeProtonPathMissing,
    RuntimeProtonPathNotExecutable,
    UnknownLaunchOptimization(String),
    DuplicateLaunchOptimization(String),
    LaunchOptimizationsUnsupportedForMethod(String),
    LaunchOptimizationNotSupportedForMethod {
        option_id: String,
        method: String,
    },
    IncompatibleLaunchOptimizations {
        first: String,
        second: String,
    },
    LaunchOptimizationDependencyMissing {
        option_id: String,
        dependency: String,
    },
    NativeWindowsExecutableNotSupported,
    NativeTrainerLaunchUnsupported,
    UnsupportedMethod(String),
    /// Custom env key is empty or only whitespace.
    CustomEnvVarKeyEmpty,
    /// Custom env key contains `=`, which is invalid for environment variable names.
    CustomEnvVarKeyContainsEquals,
    /// Custom env key contains a NUL byte.
    CustomEnvVarKeyContainsNul,
    /// Custom env value contains a NUL byte.
    CustomEnvVarValueContainsNul,
    /// Custom env holds a runtime-reserved key; the launch drops it (warning).
    CustomEnvVarReservedKey(String),
    /// A custom env key in the Steam launch options line must be a shell
    /// identifier (letters, digits and `_`, not starting with a digit): the
    /// line is shell text, and a key is written into it as is.
    CustomEnvVarKeyNotShellSafe(String),
    /// A custom env key is not a shell identifier (letters, digits and `_`,
    /// not starting with a digit, no surrounding whitespace). The Flatpak
    /// launch cannot pass any other name to the host.
    CustomEnvVarKeyInvalidName(String),
    /// The `gamescope` binary is not installed or not found on PATH.
    GamescopeBinaryMissing,
    /// Gamescope is only supported for `proton_run` and `steam_applaunch` launches.
    GamescopeNotSupportedForMethod(String),
    /// Running inside an existing gamescope session without `allow_nested`.
    GamescopeNestedSession,
    /// Only one of width/height was set for a resolution pair.
    GamescopeResolutionPairIncomplete {
        pair: String,
    },
    /// FSR sharpness value is outside the valid range (0–20).
    GamescopeFsrSharpnessOutOfRange(u8),
    /// Fullscreen and borderless are mutually exclusive in gamescope.
    GamescopeFullscreenBorderlessConflict,
    /// Offline readiness score is below the advisory threshold; launch still proceeds.
    OfflineReadinessInsufficient {
        score: u8,
        reasons: Vec<String>,
    },
    /// `unshare --net` was requested but is not available on this system.
    UnshareNetUnavailable,
    /// Available disk space at the launch prefix mount is below warning threshold.
    LowDiskSpaceAdvisory {
        available_mb: u64,
        threshold_mb: u64,
        mount_path: String,
    },
    UnknownCommandArgument(String),
    DuplicateCommandArgument(String),
    CommandArgumentsUnsupportedForMethod(String),
    CommandArgumentNotSupportedForMethod {
        argument_id: String,
        method: String,
    },
    IncompatibleCommandArguments {
        first: String,
        second: String,
    },
    /// Custom command-argument token is empty or only whitespace.
    CommandArgumentCustomTokenEmpty,
    /// Custom command-argument token contains a NUL byte or other control character.
    CommandArgumentCustomTokenContainsControlCharacter,
    /// A command-argument token exceeds the maximum allowed length.
    CommandArgumentTokenTooLong {
        max_len: usize,
    },
    /// Resolved command-argument token count exceeds the maximum allowed.
    CommandArgumentTokenCountExceeded {
        max_count: usize,
    },
}

impl ValidationError {
    /// Returns a stable snake_case identifier for this error variant.
    ///
    /// **Frontend coupling**: consumed by the view-model's `launch::validation_map::node_for_code`
    /// (prefix matching). When adding a new variant, update that mapping table. Unmapped codes
    /// default to the `'launch'` summary node.
    pub fn code(&self) -> &'static str {
        match self {
            Self::GamePathRequired => "game_path_required",
            Self::GamePathMissing => "game_path_missing",
            Self::GamePathNotFile => "game_path_not_file",
            Self::TrainerPathRequired => "trainer_path_required",
            Self::TrainerHostPathRequired => "trainer_host_path_required",
            Self::TrainerHostPathMissing => "trainer_host_path_missing",
            Self::TrainerHostPathNotFile => "trainer_host_path_not_file",
            Self::SteamAppIdRequired => "steam_app_id_required",
            Self::SteamCompatDataPathRequired => "steam_compat_data_path_required",
            Self::SteamCompatDataPathMissing => "steam_compat_data_path_missing",
            Self::SteamCompatDataPathNotDirectory => "steam_compat_data_path_not_directory",
            Self::SteamProtonPathRequired => "steam_proton_path_required",
            Self::SteamProtonPathMissing => "steam_proton_path_missing",
            Self::SteamProtonPathNotExecutable => "steam_proton_path_not_executable",
            Self::SteamClientInstallPathRequired => "steam_client_install_path_required",
            Self::RuntimePrefixPathRequired => "runtime_prefix_path_required",
            Self::RuntimePrefixPathMissing => "runtime_prefix_path_missing",
            Self::RuntimePrefixPathNotDirectory => "runtime_prefix_path_not_directory",
            Self::RuntimeProtonPathRequired => "runtime_proton_path_required",
            Self::RuntimeProtonPathMissing => "runtime_proton_path_missing",
            Self::RuntimeProtonPathNotExecutable => "runtime_proton_path_not_executable",
            Self::UnknownLaunchOptimization(_) => "unknown_launch_optimization",
            Self::DuplicateLaunchOptimization(_) => "duplicate_launch_optimization",
            Self::LaunchOptimizationsUnsupportedForMethod(_) => {
                "launch_optimizations_unsupported_for_method"
            }
            Self::LaunchOptimizationNotSupportedForMethod { .. } => {
                "launch_optimization_not_supported_for_method"
            }
            Self::IncompatibleLaunchOptimizations { .. } => "incompatible_launch_optimizations",
            Self::LaunchOptimizationDependencyMissing { .. } => {
                "launch_optimization_dependency_missing"
            }
            Self::NativeWindowsExecutableNotSupported => "native_windows_executable_not_supported",
            Self::NativeTrainerLaunchUnsupported => "native_trainer_launch_unsupported",
            Self::UnsupportedMethod(_) => "unsupported_method",
            Self::CustomEnvVarKeyEmpty => "custom_env_var_key_empty",
            Self::CustomEnvVarKeyContainsEquals => "custom_env_var_key_contains_equals",
            Self::CustomEnvVarKeyContainsNul => "custom_env_var_key_contains_nul",
            Self::CustomEnvVarValueContainsNul => "custom_env_var_value_contains_nul",
            Self::CustomEnvVarReservedKey(_) => "custom_env_var_reserved_key",
            Self::CustomEnvVarKeyNotShellSafe(_) => "custom_env_var_key_not_shell_safe",
            Self::CustomEnvVarKeyInvalidName(_) => "custom_env_var_key_invalid_name",
            Self::GamescopeBinaryMissing => "gamescope_binary_missing",
            Self::GamescopeNotSupportedForMethod(_) => "gamescope_not_supported_for_method",
            Self::GamescopeNestedSession => "gamescope_nested_session",
            Self::GamescopeResolutionPairIncomplete { .. } => {
                "gamescope_resolution_pair_incomplete"
            }
            Self::GamescopeFsrSharpnessOutOfRange(_) => "gamescope_fsr_sharpness_out_of_range",
            Self::GamescopeFullscreenBorderlessConflict => {
                "gamescope_fullscreen_borderless_conflict"
            }
            Self::OfflineReadinessInsufficient { .. } => "offline_readiness_insufficient",
            Self::UnshareNetUnavailable => "unshare_net_unavailable",
            Self::LowDiskSpaceAdvisory { .. } => "low_disk_space_advisory",
            Self::UnknownCommandArgument(_) => "unknown_command_argument",
            Self::DuplicateCommandArgument(_) => "duplicate_command_argument",
            Self::CommandArgumentsUnsupportedForMethod(_) => {
                "command_arguments_unsupported_for_method"
            }
            Self::CommandArgumentNotSupportedForMethod { .. } => {
                "command_argument_not_supported_for_method"
            }
            Self::IncompatibleCommandArguments { .. } => "incompatible_command_arguments",
            Self::CommandArgumentCustomTokenEmpty => "command_argument_custom_token_empty",
            Self::CommandArgumentCustomTokenContainsControlCharacter => {
                "command_argument_custom_token_contains_control_character"
            }
            Self::CommandArgumentTokenTooLong { .. } => "command_argument_token_too_long",
            Self::CommandArgumentTokenCountExceeded { .. } => {
                "command_argument_token_count_exceeded"
            }
        }
    }

    pub fn issue(&self) -> LaunchValidationIssue {
        LaunchValidationIssue {
            message: self.message(),
            help: self.help(),
            severity: self.severity(),
            code: Some(self.code().to_string()),
            trainer_hash_stored: None,
            trainer_hash_current: None,
            trainer_sha256_community: None,
            hook_id: None,
            hook_name: None,
            hook_stage: None,
            hook_exit_code: None,
            hook_timed_out: None,
        }
    }

    pub fn severity(&self) -> ValidationSeverity {
        match self {
            Self::GamescopeNestedSession
            | Self::UnshareNetUnavailable
            | Self::OfflineReadinessInsufficient { .. }
            | Self::LowDiskSpaceAdvisory { .. }
            | Self::CustomEnvVarReservedKey(_) => ValidationSeverity::Warning,
            _ => ValidationSeverity::Fatal,
        }
    }
}

impl fmt::Display for ValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message())
    }
}

impl Error for ValidationError {}

impl From<CommandArgumentResolveError> for ValidationError {
    fn from(error: CommandArgumentResolveError) -> Self {
        match error {
            CommandArgumentResolveError::Unknown(argument_id) => {
                ValidationError::UnknownCommandArgument(argument_id)
            }
            CommandArgumentResolveError::Duplicate(argument_id) => {
                ValidationError::DuplicateCommandArgument(argument_id)
            }
            CommandArgumentResolveError::NotSupportedForMethod {
                argument_id,
                method,
            } => ValidationError::CommandArgumentNotSupportedForMethod {
                argument_id,
                method,
            },
            CommandArgumentResolveError::Incompatible { first, second } => {
                ValidationError::IncompatibleCommandArguments { first, second }
            }
            CommandArgumentResolveError::UnsupportedLaunchMethod(method) => {
                ValidationError::CommandArgumentsUnsupportedForMethod(method)
            }
        }
    }
}

//! Wire types of the prefix-dependency service (moved from the Tauri command
//! module; only additive fields).

use crosshook_core::prefix_deps::runner::{proton_build_name, ProtonBuild, ProtonBuildSource};
use crosshook_core::prefix_deps::{
    PrefixDependencyInstallOutcome, PrefixDepsTool, PrefixVersionRestoreState,
};
use serde::{Deserialize, Serialize};

/// Restart-safe Windows compatibility repair status for a Wine prefix.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrefixVersionRepairStatus {
    /// A journal row exists, so installs and launches stay blocked.
    pub required: bool,
    /// `Pending` or `Failed` while a row exists.
    pub state: Option<PrefixVersionRestoreState>,
    /// Sanitized error of the last failed restore.
    pub last_error: Option<String>,
    /// A job currently holds this prefix (install, repair or recovery), so a
    /// pending row is expected and not yet a repair request.
    pub in_progress: bool,
    /// Result of the last automatic (startup or pre-install) recovery of this
    /// prefix in this session.
    pub last_recovery: Option<LastRecovery>,
    /// The Proton build an explicit repair of a winetricks row would run
    /// with (`None` without a row or for a protontricks row, which needs no
    /// build). Additive.
    #[serde(default)]
    pub repair_proton: Option<RepairProton>,
    /// The dependency tool a check or install from the requesting profile
    /// runs with, from the same selection they use (`None` without a
    /// requesting profile or when the settings could not be read). Additive.
    #[serde(default)]
    pub dependency_tool: Option<DependencyToolStatus>,
}

impl PrefixVersionRepairStatus {
    /// Status of a prefix without a journal row.
    pub(crate) fn clean() -> Self {
        Self {
            required: false,
            state: None,
            last_error: None,
            in_progress: false,
            last_recovery: None,
            repair_proton: None,
            dependency_tool: None,
        }
    }
}

/// The tool a check or install of a profile's prefix runs with, and why it
/// is not the tool Settings or detection named.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DependencyToolStatus {
    /// The tool that runs; `None` when no tool can run (`message` says why).
    pub tool: Option<PrefixDepsTool>,
    /// The tool path set in Settings is the one that runs.
    pub from_settings: bool,
    /// Why another tool runs in place of the one Settings or detection named.
    pub fallback: Option<ToolFallback>,
    /// Fixed, path-free text: the fallback's reason, or why no tool can run.
    pub message: Option<String>,
}

/// Why the tool that runs is not the one Settings or detection named.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolFallback {
    /// The tool path set in Settings is not an executable file, so the tool
    /// found on PATH runs.
    SettingsPathUnusable,
    /// protontricks was named, but the profile has no valid Steam App ID, so
    /// winetricks runs.
    ProtontricksNeedsAppId,
    /// protontricks was named, but the prefix is not the Steam app's own
    /// `compatdata/<App ID>` prefix, so winetricks runs.
    ProtontricksPrefixMismatch,
}

/// The Proton build a winetricks restore replay would run with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepairProton {
    /// Where the build came from.
    pub source: RepairProtonSource,
    /// Name of the build's directory (never a path); `None` when `Missing`.
    pub build_name: Option<String>,
    /// The repair first sets the prefix up with this build (`proton run
    /// wineboot -u`), which upgrades the prefix to it: the build that set up
    /// the prefix is gone, and the prefix's Wine DLLs link into it. Additive.
    #[serde(default)]
    pub sets_up_prefix: bool,
}

impl RepairProton {
    /// What a repair would run with, from core's pick: a usable build by its
    /// directory name, else `Missing` (an unusable last candidate cannot run
    /// either). Blocking (host file test under Flatpak).
    pub(crate) fn for_build(build: Option<&ProtonBuild>, sets_up_prefix: bool) -> Self {
        match build.filter(|build| build.usable) {
            Some(build) => Self {
                source: build.source.into(),
                build_name: proton_build_name(&build.path),
                sets_up_prefix,
            },
            None => Self {
                source: RepairProtonSource::Missing,
                build_name: None,
                sets_up_prefix: false,
            },
        }
    }
}

/// Where a winetricks restore replay finds its Proton build, in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RepairProtonSource {
    /// The build that set up the prefix (its `config_info`): it never
    /// "updates" the prefix.
    PrefixBuild,
    /// The Proton of the profile that installed the dependency.
    InstallProfile,
    /// The Proton of the profile that asks for an explicit repair and uses
    /// this prefix (only when the two above are gone). Its Wine may update
    /// the prefix to that build.
    RequestingProfile,
    /// No usable build: the repair fails until a profile that uses this
    /// prefix has a Proton build set.
    Missing,
}

impl From<ProtonBuildSource> for RepairProtonSource {
    fn from(source: ProtonBuildSource) -> Self {
        match source {
            ProtonBuildSource::PrefixBuild => Self::PrefixBuild,
            ProtonBuildSource::Profile => Self::InstallProfile,
            ProtonBuildSource::RequestingProfile => Self::RequestingProfile,
        }
    }
}

/// Last automatic recovery of a prefix.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LastRecovery {
    /// Whether the prefix was restored.
    pub outcome: RecoveryOutcome,
    /// Sanitized failure detail (`None` when restored).
    pub message: Option<String>,
}

/// Outcome of an automatic recovery.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecoveryOutcome {
    /// The Windows version was restored and verified; the row is gone.
    Restored,
    /// Recovery failed; the prefix still needs repair.
    Failed,
}

/// Payload of a `prefix-dep-log` event: raw request names, sanitized line.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DepLogPayload {
    /// Profile name as requested.
    pub profile_name: String,
    /// Prefix path exactly as requested (listeners match on it).
    pub prefix_path: String,
    /// Sanitized output line.
    pub line: String,
}

/// Payload of a `prefix-dep-complete` event.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DepCompletePayload {
    /// Registry ID of the install job.
    pub job_id: String,
    /// Profile name as requested.
    pub profile_name: String,
    /// Prefix path exactly as requested (listeners match on it).
    pub prefix_path: String,
    /// Install succeeded and the prefix's Windows version is safe.
    pub succeeded: bool,
    /// Legacy alias of `install_exit_code`.
    pub exit_code: Option<i32>,
    /// The install tool exited successfully.
    pub install_succeeded: bool,
    /// Exit code of the install tool.
    pub install_exit_code: Option<i32>,
    /// State of the Windows-version restore.
    pub restore_state: PrefixVersionRestoreState,
    /// Sanitized restore error.
    pub restore_error: Option<String>,
}

/// Typed completion of a prefix-dependency install job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DepInstallCompletion {
    /// Install and restore results after journal resolution.
    pub outcome: PrefixDependencyInstallOutcome,
}

/// Builds the completion payload: `succeeded` requires a successful install
/// and a prefix whose Windows version is safe (`NotRequired` or `Succeeded`).
pub fn completion_payload(
    job_id: impl Into<String>,
    profile_name: impl Into<String>,
    raw_prefix_path: impl Into<String>,
    outcome: PrefixDependencyInstallOutcome,
) -> DepCompletePayload {
    let restore_safe = matches!(
        outcome.restore_state,
        PrefixVersionRestoreState::NotRequired | PrefixVersionRestoreState::Succeeded
    );
    DepCompletePayload {
        job_id: job_id.into(),
        profile_name: profile_name.into(),
        prefix_path: raw_prefix_path.into(),
        succeeded: outcome.install_succeeded && restore_safe,
        exit_code: outcome.install_exit_code,
        install_succeeded: outcome.install_succeeded,
        install_exit_code: outcome.install_exit_code,
        restore_state: outcome.restore_state,
        restore_error: outcome.restore_error,
    }
}

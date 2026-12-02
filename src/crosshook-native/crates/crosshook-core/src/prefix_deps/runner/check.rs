use std::process::Stdio;
use std::time::Duration;

use tokio::process::Command;

use super::bounded::{run_bounded, BoundedError, Limits, DRAIN_GRACE};
use super::command::{build_prefix_dep_command_with, CommandPurpose, ToolCommand};
use super::sanitize::sanitize_stderr;
use crate::platform::is_flatpak;
use crate::prefix_deps::{PrefixDepsError, PrefixDepsTool};

/// Default timeout for check operations (seconds).
const CHECK_TIMEOUT_SECS: u64 = 30;

/// Build the lifecycle-bound `list-installed` probe.
///
/// winetricks runs with the profile's Proton Wine (`proton_path`, required)
/// and Wine DLL overrides that keep the mono/gecko install prompts away.
/// Inside Flatpak the probe runs through `flatpak-spawn --host --watch-bus`, so
/// the host process dies with the proxy when the check times out or is dropped.
pub(crate) fn build_check_command_with(
    binary_path: &str,
    prefix_path: &str,
    tool_type: PrefixDepsTool,
    steam_app_id: Option<&str>,
    proton_path: Option<&str>,
    flatpak: bool,
) -> Result<Command, PrefixDepsError> {
    let spec = ToolCommand {
        binary_path,
        prefix_path,
        tool: tool_type,
        proton_path,
    };
    let (mut cmd, _resolved_prefix) =
        build_prefix_dep_command_with(spec, CommandPurpose::Check, flatpak)?;
    if matches!(tool_type, PrefixDepsTool::Protontricks) {
        let app_id = steam_app_id.ok_or_else(|| {
            PrefixDepsError::ValidationError(
                "steam app id is required when using protontricks".to_string(),
            )
        })?;
        cmd.arg(app_id);
    }
    cmd.arg("list-installed");
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());
    Ok(cmd)
}

/// Check which packages are already installed in the given prefix.
///
/// Runs `binary_path list-installed` with `WINEPREFIX` set; winetricks also
/// gets the Wine of the Proton build at `proton_path`.
///
/// # Errors
/// [`PrefixDepsError::ProtonRequired`] / [`PrefixDepsError::ProtonWineNotFound`]
/// for winetricks without a usable Proton build, and the probe's own failure.
pub async fn check_installed(
    binary_path: &str,
    prefix_path: &str,
    tool_type: PrefixDepsTool,
    steam_app_id: Option<&str>,
    proton_path: Option<&str>,
) -> Result<Vec<String>, PrefixDepsError> {
    // Building resolves the prefix and the Proton Wine with host file tests
    // (`flatpak-spawn` under Flatpak), so it stays off the async workers.
    let (binary_path, prefix_path) = (binary_path.to_string(), prefix_path.to_string());
    let (steam_app_id, proton_path) = (
        steam_app_id.map(str::to_string),
        proton_path.map(str::to_string),
    );
    let cmd = tokio::task::spawn_blocking(move || {
        build_check_command_with(
            &binary_path,
            &prefix_path,
            tool_type,
            steam_app_id.as_deref(),
            proton_path.as_deref(),
            is_flatpak(),
        )
    })
    .await
    .map_err(|error| PrefixDepsError::ProcessFailed {
        exit_code: None,
        stderr: format!("failed to prepare the check: {error}"),
    })??;
    run_check(
        cmd,
        Limits {
            timeout: Duration::from_secs(CHECK_TIMEOUT_SECS),
            drain_grace: DRAIN_GRACE,
        },
    )
    .await
}

/// Runs a built check command: its own process group, the whole group killed
/// on timeout, and the output drain bounded after exit.
pub(super) async fn run_check(
    cmd: Command,
    limits: Limits,
) -> Result<Vec<String>, PrefixDepsError> {
    let output = run_bounded(cmd, limits)
        .await
        .map_err(|error| match error {
            BoundedError::Spawn(error) => PrefixDepsError::ProcessFailed {
                exit_code: None,
                stderr: format!("failed to spawn: {error}"),
            },
            BoundedError::Wait(error) => PrefixDepsError::ProcessFailed {
                exit_code: None,
                stderr: format!("failed to wait for process: {error}"),
            },
            BoundedError::TimedOut => PrefixDepsError::Timeout {
                seconds: limits.timeout.as_secs(),
            },
        })?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(PrefixDepsError::ProcessFailed {
            exit_code: output.status.code(),
            stderr: sanitize_stderr(&stderr),
        });
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let packages: Vec<String> = stdout
        .split_whitespace()
        .filter(|s| !s.is_empty())
        .map(std::string::ToString::to_string)
        .collect();

    Ok(packages)
}

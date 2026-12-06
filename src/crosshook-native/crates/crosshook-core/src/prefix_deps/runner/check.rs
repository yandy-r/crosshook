use std::process::Stdio;
use std::time::Duration;

use tokio::process::Command;

use super::bounded::{run_bounded, BoundedError, Limits, DRAIN_GRACE};
use super::command::{build_prefix_dep_command_with, CommandPurpose, ToolCommand};
use super::sanitize::{sanitize_stderr, wine_failure_hint};
use crate::platform::is_flatpak;
use crate::prefix_deps::{PrefixDepsError, PrefixDepsTool};

/// Default timeout of a `list-installed` check.
pub const CHECK_TIMEOUT: Duration = Duration::from_secs(30);

/// Longest accepted scope marker (see [`CheckRequest::scope`]).
const MAX_SCOPE_LEN: usize = 64;

/// One `list-installed` check.
#[derive(Debug, Clone)]
pub struct CheckRequest {
    /// winetricks or protontricks.
    pub binary_path: String,
    /// The prefix (compat-data root or `pfx`).
    pub prefix_path: String,
    pub tool: PrefixDepsTool,
    /// Required for protontricks.
    pub steam_app_id: Option<String>,
    /// The Proton build whose Wine winetricks runs with (required for
    /// winetricks).
    pub proton_path: Option<String>,
    /// Marker exported as [`CHECK_SCOPE_ENV`](super::CHECK_SCOPE_ENV) to every process the check
    /// starts (ASCII letters, digits and `-`, at most 64 bytes). A caller
    /// that sets it can end the check's whole tree after a timeout or cancel,
    /// including Wine processes that left its process group and, under
    /// Flatpak, the host process itself.
    pub scope: Option<String>,
    /// How long the check may run before its process group is killed.
    pub timeout: Duration,
}

/// Build the lifecycle-bound `list-installed` probe.
///
/// winetricks runs with the profile's Proton Wine (`proton_path`, required)
/// and Wine DLL overrides that keep the mono/gecko install prompts away.
/// Inside Flatpak the probe runs through `flatpak-spawn --host --watch-bus`.
/// Killing the proxy only makes the session helper send `SIGINT` to the host
/// process group, which a hung winetricks can outlive and which never reaches
/// Wine processes that `setsid()` out, so callers end the rest by `scope`.
pub(crate) fn build_check_command_with(
    binary_path: &str,
    prefix_path: &str,
    tool_type: PrefixDepsTool,
    steam_app_id: Option<&str>,
    proton_path: Option<&str>,
    scope: Option<&str>,
    flatpak: bool,
) -> Result<Command, PrefixDepsError> {
    let spec = ToolCommand {
        binary_path,
        prefix_path,
        tool: tool_type,
        proton_path,
    };
    let (mut cmd, _resolved_prefix) =
        build_prefix_dep_command_with(spec, CommandPurpose::Check { scope }, flatpak)?;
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

/// Whether `scope` is a usable scope marker.
fn is_valid_scope(scope: &str) -> bool {
    !scope.is_empty()
        && scope.len() <= MAX_SCOPE_LEN
        && scope
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

/// Check which packages are already installed in the given prefix.
///
/// Runs `binary_path list-installed` with `WINEPREFIX` set; winetricks also
/// gets the Wine of the Proton build at `proton_path`. On timeout (or when
/// the future is dropped) the check's process group is killed; processes that
/// left it are the caller's to end by `scope`.
///
/// # Errors
/// [`PrefixDepsError::ProtonRequired`] / [`PrefixDepsError::ProtonWineNotFound`]
/// for winetricks without a usable Proton build,
/// [`PrefixDepsError::ValidationError`] for a malformed `scope`, and the
/// probe's own failure ([`PrefixDepsError::Timeout`] after `timeout`).
pub async fn check_installed(request: CheckRequest) -> Result<Vec<String>, PrefixDepsError> {
    if request
        .scope
        .as_deref()
        .is_some_and(|scope| !is_valid_scope(scope))
    {
        return Err(PrefixDepsError::ValidationError(
            "invalid check scope marker".to_string(),
        ));
    }
    let timeout = request.timeout;
    // Building resolves the prefix and the Proton Wine with host file tests
    // (`flatpak-spawn` under Flatpak), so it stays off the async workers.
    let cmd = tokio::task::spawn_blocking(move || {
        build_check_command_with(
            &request.binary_path,
            &request.prefix_path,
            request.tool,
            request.steam_app_id.as_deref(),
            request.proton_path.as_deref(),
            request.scope.as_deref(),
            is_flatpak(),
        )
    })
    .await
    .map_err(|error| PrefixDepsError::ProcessFailed {
        exit_code: None,
        stderr: format!("failed to prepare the check: {error}"),
        hint: None,
    })??;
    run_check(
        cmd,
        Limits {
            timeout,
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
                hint: None,
            },
            BoundedError::Wait(error) => PrefixDepsError::ProcessFailed {
                exit_code: None,
                stderr: format!("failed to wait for process: {error}"),
                hint: None,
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
            hint: wine_failure_hint(&stderr),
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

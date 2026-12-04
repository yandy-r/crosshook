use std::path::{Path, PathBuf};

use tokio::process::Command;

use crate::platform::{
    ensure_directory_visible_or_host_with, normalize_flatpak_host_path, EnsureDirectoryError,
    GatewayHostPathProbe, HostPathProbe,
};
use crate::run_executable::{RunExecutableError, RunExecutableRequest};

use super::adhoc_prefix::{provision_prefix, resolve_adhoc_prefix_path};
use super::command_builder::build_run_executable_command;
use super::validation::validate_run_executable_request_with;

/// A validated run with its prefix provisioned and its command built.
///
/// The command has no stdio, process group or `kill_on_drop` configured; the
/// caller spawns and supervises it.
#[derive(Debug)]
pub struct PreparedRunExecutable {
    pub command: Command,
    pub prefix_path: PathBuf,
    /// `true` when the prefix was auto-resolved under `adhoc_root` and should
    /// be removed once the run finishes.
    pub is_throwaway: bool,
}

/// Validates `request`, resolves the prefix, provisions it and builds the
/// lifecycle-bound command.
///
/// An empty `request.prefix_path` resolves a unique throwaway prefix
/// `<adhoc_root>/<slug>-<run_suffix>` (see
/// [`super::adhoc_prefix::resolve_adhoc_prefix_path`]).
pub fn prepare_run_executable(
    request: &RunExecutableRequest,
    adhoc_root: &Path,
    run_suffix: &str,
) -> Result<PreparedRunExecutable, RunExecutableError> {
    prepare_run_executable_with(
        request,
        adhoc_root,
        run_suffix,
        &GatewayHostPathProbe,
        crate::platform::is_flatpak(),
    )
}

/// [`prepare_run_executable`] with the host view and the Flatpak decision
/// injected. The app-owned throwaway prefix is provisioned in the sandbox
/// view as before; a picked prefix the sandbox cannot see is checked and
/// created on the host, where Proton uses it.
pub(crate) fn prepare_run_executable_with(
    request: &RunExecutableRequest,
    adhoc_root: &Path,
    run_suffix: &str,
    probe: &dyn HostPathProbe,
    flatpak: bool,
) -> Result<PreparedRunExecutable, RunExecutableError> {
    validate_run_executable_request_with(request, probe)?;

    let is_throwaway = request.prefix_path.trim().is_empty();
    let prefix_path = if is_throwaway {
        let normalized_executable_path = normalize_flatpak_host_path(&request.executable_path);
        resolve_adhoc_prefix_path(
            adhoc_root,
            Path::new(normalized_executable_path.trim()),
            run_suffix,
        )
    } else {
        PathBuf::from(normalize_flatpak_host_path(&request.prefix_path))
    };

    if is_throwaway {
        provision_prefix(&prefix_path)?;
    } else {
        provision_picked_prefix(&prefix_path, probe, flatpak)?;
    }
    let command = build_run_executable_command(request, &prefix_path);

    Ok(PreparedRunExecutable {
        command,
        prefix_path,
        is_throwaway,
    })
}

fn provision_picked_prefix(
    prefix_path: &Path,
    probe: &dyn HostPathProbe,
    flatpak: bool,
) -> Result<(), RunExecutableError> {
    ensure_directory_visible_or_host_with(prefix_path, probe, flatpak).map_err(|error| {
        let message = match error {
            EnsureDirectoryError::ExistsAsFile => "Path exists but is not a directory.".to_string(),
            EnsureDirectoryError::CreationFailed(message) => message,
        };
        RunExecutableError::PrefixCreationFailed {
            path: prefix_path.to_path_buf(),
            message,
        }
    })
}

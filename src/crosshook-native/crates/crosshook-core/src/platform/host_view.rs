//! Path checks for picks that are used on the host.
//!
//! A portal pick resolves to its real host path, which can lie outside the
//! filesystems granted to the Flatpak sandbox. Such a path is invisible to
//! `std::fs` inside the sandbox, so every check here looks at the sandbox view
//! first and then asks the host through a [`HostPathProbe`]. The probe is the
//! test seam: production uses [`GatewayHostPathProbe`] (`test` through the
//! platform gateway under Flatpak, local checks outside it); tests pass a fake
//! that sees paths the test process cannot.

use std::io;
use std::path::Path;
use std::process::{Command as StdCommand, Stdio};
use std::time::Duration;

use super::detect::normalize_flatpak_host_path;
use super::gateway::host_std_command_lifecycle_with;
use super::host_fs::{
    is_executable_file_sync, normalized_path_exists_on_host, normalized_path_is_dir,
    normalized_path_is_dir_on_host, normalized_path_is_executable_file,
    normalized_path_is_executable_file_on_host, normalized_path_is_file_on_host, run_bounded,
};

/// Host-side view of a path. Every method takes an already normalized,
/// absolute path; outside Flatpak the production probe checks it locally.
pub(crate) trait HostPathProbe {
    /// The path exists on the host (any file type).
    fn exists_on_host(&self, path: &str) -> bool;
    /// The path is a regular file on the host.
    fn is_file_on_host(&self, path: &str) -> bool;
    /// The path is a directory on the host.
    fn is_dir_on_host(&self, path: &str) -> bool;
    /// The path is an executable regular file on the host.
    fn is_executable_file_on_host(&self, path: &str) -> bool;
}

/// The production probe: the `normalized_path_*_on_host` checks.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct GatewayHostPathProbe;

impl HostPathProbe for GatewayHostPathProbe {
    fn exists_on_host(&self, path: &str) -> bool {
        normalized_path_exists_on_host(path)
    }

    fn is_file_on_host(&self, path: &str) -> bool {
        normalized_path_is_file_on_host(path)
    }

    fn is_dir_on_host(&self, path: &str) -> bool {
        normalized_path_is_dir_on_host(path)
    }

    fn is_executable_file_on_host(&self, path: &str) -> bool {
        normalized_path_is_executable_file_on_host(path)
    }
}

fn normalized_probe_path(raw_path: &str) -> String {
    normalize_flatpak_host_path(raw_path).trim().to_string()
}

/// True when `raw_path` exists in the sandbox view or on the host.
pub(crate) fn path_exists_visible_or_host_with(probe: &dyn HostPathProbe, raw_path: &str) -> bool {
    let original = raw_path.trim();
    if original.is_empty() {
        return false;
    }
    if Path::new(original).exists() {
        return true;
    }
    let normalized = normalized_probe_path(raw_path);
    !normalized.is_empty() && (Path::new(&normalized).exists() || probe.exists_on_host(&normalized))
}

/// True when `raw_path` is a regular file in the sandbox view or on the host.
pub(crate) fn path_is_file_visible_or_host_with(probe: &dyn HostPathProbe, raw_path: &str) -> bool {
    let original = raw_path.trim();
    if original.is_empty() {
        return false;
    }
    if Path::new(original).is_file() {
        return true;
    }
    let normalized = normalized_probe_path(raw_path);
    !normalized.is_empty()
        && (Path::new(&normalized).is_file() || probe.is_file_on_host(&normalized))
}

/// True when `raw_path` is a directory in the sandbox view or on the host.
pub(crate) fn path_is_dir_visible_or_host_with(probe: &dyn HostPathProbe, raw_path: &str) -> bool {
    let original = raw_path.trim();
    if original.is_empty() {
        return false;
    }
    if Path::new(original).is_dir() {
        return true;
    }
    let normalized = normalized_probe_path(raw_path);
    !normalized.is_empty()
        && (normalized_path_is_dir(&normalized) || probe.is_dir_on_host(&normalized))
}

/// True when `raw_path` is an executable regular file in the sandbox view or
/// on the host.
pub(crate) fn path_is_executable_visible_or_host_with(
    probe: &dyn HostPathProbe,
    raw_path: &str,
) -> bool {
    let original = raw_path.trim();
    if original.is_empty() {
        return false;
    }
    if is_executable_file_sync(Path::new(original)) {
        return true;
    }
    let normalized = normalized_probe_path(raw_path);
    !normalized.is_empty()
        && (normalized_path_is_executable_file(&normalized)
            || probe.is_executable_file_on_host(&normalized))
}

/// [`path_exists_visible_or_host_with`] with the gateway probe.
pub(crate) fn path_exists_visible_or_host(raw_path: &str) -> bool {
    path_exists_visible_or_host_with(&GatewayHostPathProbe, raw_path)
}

/// [`path_is_file_visible_or_host_with`] with the gateway probe.
pub(crate) fn path_is_file_visible_or_host(raw_path: &str) -> bool {
    path_is_file_visible_or_host_with(&GatewayHostPathProbe, raw_path)
}

/// [`path_is_dir_visible_or_host_with`] with the gateway probe.
pub(crate) fn path_is_dir_visible_or_host(raw_path: &str) -> bool {
    path_is_dir_visible_or_host_with(&GatewayHostPathProbe, raw_path)
}

/// [`path_is_executable_visible_or_host_with`] with the gateway probe.
pub(crate) fn path_is_executable_visible_or_host(raw_path: &str) -> bool {
    path_is_executable_visible_or_host_with(&GatewayHostPathProbe, raw_path)
}

/// Why [`ensure_directory_visible_or_host_with`] failed. No variant carries a
/// path: a sandbox-side failure keeps the `io::Error` text (as before), and a
/// host-side failure is [`HOST_DIRECTORY_CREATION_FAILED`] (the host `mkdir`'s
/// stderr, which quotes the path, is discarded).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum EnsureDirectoryError {
    /// The path exists (in the sandbox view or on the host) but is not a directory.
    ExistsAsFile,
    /// Creating the directory failed; the message carries no path.
    CreationFailed(String),
}

/// Fixed text for a failed host-side directory creation.
pub(crate) const HOST_DIRECTORY_CREATION_FAILED: &str = "host directory creation failed";

/// How long the host `mkdir -p` may take before it is killed.
const HOST_MKDIR_TIMEOUT: Duration = Duration::from_secs(15);

/// Makes sure `path` is a directory where it will be used, creating it if needed.
///
/// A path the sandbox can see is handled with `std::fs`, as before. Under
/// Flatpak, a path the sandbox cannot see (a pick outside the granted
/// filesystems) is checked with `probe` and created with `mkdir -p` on the
/// host through the platform gateway, because Proton and Wine use it there.
/// `path` must already be normalized.
pub(crate) fn ensure_directory_visible_or_host_with(
    path: &Path,
    probe: &dyn HostPathProbe,
    flatpak: bool,
) -> Result<(), EnsureDirectoryError> {
    if let Ok(metadata) = std::fs::metadata(path) {
        return if metadata.is_dir() {
            Ok(())
        } else {
            Err(EnsureDirectoryError::ExistsAsFile)
        };
    }

    if !flatpak {
        return std::fs::create_dir_all(path)
            .map_err(|error| EnsureDirectoryError::CreationFailed(error.to_string()));
    }

    let probe_path = path.to_string_lossy();
    if probe.is_dir_on_host(&probe_path) {
        return Ok(());
    }
    if probe.exists_on_host(&probe_path) {
        return Err(EnsureDirectoryError::ExistsAsFile);
    }
    host_mkdir_command(path, flatpak)
        .and_then(|command| run_bounded(command, HOST_MKDIR_TIMEOUT))
        .map_err(|error| {
            tracing::warn!(kind = ?error.kind(), "host directory creation failed");
            EnsureDirectoryError::CreationFailed(HOST_DIRECTORY_CREATION_FAILED.to_string())
        })
}

/// `mkdir -p -- <path>` through the lifecycle gateway (on the host under
/// Flatpak, bound to this process with `--watch-bus` so a timeout kill also
/// ends the host `mkdir`). `flatpak` is always true in production; tests pass
/// it to inspect the argv. `path` must be absolute; a relative path is refused
/// before anything runs.
pub(crate) fn host_mkdir_command(path: &Path, flatpak: bool) -> io::Result<StdCommand> {
    if !path.is_absolute() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            HOST_DIRECTORY_CREATION_FAILED,
        ));
    }
    let mut command = host_std_command_lifecycle_with("mkdir", flatpak);
    command
        .arg("-p")
        .arg("--")
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    Ok(command)
}

/// A host view for tests: the paths it lists exist only "on the host", so a
/// check passes only if it consults the probe.
#[cfg(test)]
#[derive(Debug, Default, Clone)]
pub(crate) struct FakeHostPathProbe {
    pub files: Vec<String>,
    pub dirs: Vec<String>,
    pub executables: Vec<String>,
}

#[cfg(test)]
impl FakeHostPathProbe {
    pub(crate) fn with_file(mut self, path: &str) -> Self {
        self.files.push(path.to_string());
        self
    }

    pub(crate) fn with_dir(mut self, path: &str) -> Self {
        self.dirs.push(path.to_string());
        self
    }

    pub(crate) fn with_executable(mut self, path: &str) -> Self {
        self.files.push(path.to_string());
        self.executables.push(path.to_string());
        self
    }
}

#[cfg(test)]
impl HostPathProbe for FakeHostPathProbe {
    fn exists_on_host(&self, path: &str) -> bool {
        self.files.iter().chain(&self.dirs).any(|p| p == path)
    }

    fn is_file_on_host(&self, path: &str) -> bool {
        self.files.iter().any(|p| p == path)
    }

    fn is_dir_on_host(&self, path: &str) -> bool {
        self.dirs.iter().any(|p| p == path)
    }

    fn is_executable_file_on_host(&self, path: &str) -> bool {
        self.executables.iter().any(|p| p == path)
    }
}

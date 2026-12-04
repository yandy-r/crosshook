use std::path::{Path, PathBuf};
use std::process::Stdio;

use tokio::process::Command;

use crate::platform::{is_flatpak, GatewayHostPathProbe, HostPathProbe};
use crate::runtime_files::open_private_append;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedProtonPaths {
    pub wine_prefix_path: PathBuf,
    pub compat_data_path: PathBuf,
}

/// The Wine prefix for a configured prefix path, from the sandbox view: the
/// path itself when it is a `pfx` directory, its `pfx` child when that exists
/// (a Steam compat-data root), and the path itself otherwise.
///
/// This never asks the host, so callers that only read the prefix through
/// `std::fs` (health, disk usage, discovery, dependency checks) pay no host
/// round trip. Launch environments use [`resolve_proton_paths`], which also
/// sees a host-only `pfx` child under Flatpak.
pub fn resolve_wine_prefix_path(prefix_path: &Path) -> PathBuf {
    if is_pfx_directory_name(prefix_path) {
        return prefix_path.to_path_buf();
    }

    let pfx_path = prefix_path.join("pfx");
    if pfx_path.is_dir() {
        pfx_path
    } else {
        prefix_path.to_path_buf()
    }
}

/// [`resolve_wine_prefix_path`], plus the host view under Flatpak.
///
/// The host is asked for the `pfx` child only under Flatpak and only when the
/// sandbox cannot see an absolute `prefix_path` itself (a pick outside the
/// granted filesystems), so a sandbox-visible prefix, or any prefix outside
/// Flatpak, resolves exactly as [`resolve_wine_prefix_path`].
pub(crate) fn resolve_wine_prefix_path_with(
    prefix_path: &Path,
    probe: &dyn HostPathProbe,
    flatpak: bool,
) -> PathBuf {
    let sandbox_resolved = resolve_wine_prefix_path(prefix_path);
    if sandbox_resolved != prefix_path
        || is_pfx_directory_name(prefix_path)
        || !flatpak
        || !prefix_path.is_absolute()
        || prefix_path.is_dir()
    {
        return sandbox_resolved;
    }

    let pfx_path = prefix_path.join("pfx");
    if probe.is_dir_on_host(&pfx_path.to_string_lossy()) {
        pfx_path
    } else {
        sandbox_resolved
    }
}

fn is_pfx_directory_name(path: &Path) -> bool {
    path.file_name().and_then(|value| value.to_str()) == Some("pfx")
}

/// The `WINEPREFIX` and `STEAM_COMPAT_DATA_PATH` for a configured prefix path.
/// Under Flatpak, a compat-data root the sandbox cannot see is checked for its
/// `pfx` child on the host (see [`resolve_wine_prefix_path_with`]).
pub fn resolve_proton_paths(prefix_path: &Path) -> ResolvedProtonPaths {
    resolve_proton_paths_with(prefix_path, &GatewayHostPathProbe, is_flatpak())
}

/// [`resolve_proton_paths`] with an explicit host view and sandbox flag.
pub(crate) fn resolve_proton_paths_with(
    prefix_path: &Path,
    probe: &dyn HostPathProbe,
    flatpak: bool,
) -> ResolvedProtonPaths {
    let wine_prefix_path = resolve_wine_prefix_path_with(prefix_path, probe, flatpak);
    let compat_data_path = resolve_compat_data_path(prefix_path, &wine_prefix_path);
    ResolvedProtonPaths {
        wine_prefix_path,
        compat_data_path,
    }
}

fn resolve_compat_data_path(configured_prefix_path: &Path, wine_prefix_path: &Path) -> PathBuf {
    if wine_prefix_path
        .file_name()
        .and_then(|value| value.to_str())
        == Some("pfx")
    {
        wine_prefix_path
            .parent()
            .unwrap_or(configured_prefix_path)
            .to_path_buf()
    } else {
        configured_prefix_path.to_path_buf()
    }
}

pub fn apply_working_directory(
    command: &mut Command,
    configured_directory: &str,
    primary_path: &Path,
) {
    if let Some(directory) = resolve_effective_working_directory(configured_directory, primary_path)
    {
        command.current_dir(directory);
    }
}

pub fn resolve_effective_working_directory(
    configured_directory: &str,
    primary_path: &Path,
) -> Option<String> {
    let trimmed = configured_directory.trim();
    if !trimmed.is_empty() {
        return Some(trimmed.to_string());
    }

    if let Some(parent) = primary_path.parent() {
        if !parent.as_os_str().is_empty() {
            return Some(parent.to_string_lossy().into_owned());
        }
    }

    None
}

/// Attaches the log file as the child's stdout and stderr.
///
/// The log must already exist (the app or CLI creates it in the private launch
/// log directory); it is opened without being created or followed through a
/// symlink, and must be a regular file owned by the current user.
pub fn attach_log_stdio(command: &mut Command, log_path: &Path) -> std::io::Result<()> {
    let stdout = open_private_append(log_path).map_err(std::io::Error::other)?;
    let stderr = stdout.try_clone()?;
    command.stdout(Stdio::from(stdout));
    command.stderr(Stdio::from(stderr));
    Ok(())
}

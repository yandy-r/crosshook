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

/// The Wine prefix for a configured prefix path: the path itself when it is a
/// `pfx` directory, its `pfx` child when that exists (a Steam compat-data
/// root), and the path itself otherwise.
///
/// Under Flatpak, a prefix the sandbox cannot see (a pick outside the granted
/// filesystems) is checked for its `pfx` child on the host instead.
pub fn resolve_wine_prefix_path(prefix_path: &Path) -> PathBuf {
    resolve_wine_prefix_path_with(prefix_path, &GatewayHostPathProbe, is_flatpak())
}

/// [`resolve_wine_prefix_path`] with an explicit host view and sandbox flag.
///
/// The host view is consulted only under Flatpak and only when the sandbox
/// cannot see `prefix_path` itself, so a sandbox-visible prefix (or any
/// prefix outside Flatpak) resolves from the sandbox view alone.
pub(crate) fn resolve_wine_prefix_path_with(
    prefix_path: &Path,
    probe: &dyn HostPathProbe,
    flatpak: bool,
) -> PathBuf {
    if prefix_path.file_name().and_then(|value| value.to_str()) == Some("pfx") {
        return prefix_path.to_path_buf();
    }

    let pfx_path = prefix_path.join("pfx");
    if pfx_path.is_dir() || host_only_pfx_exists(prefix_path, &pfx_path, probe, flatpak) {
        pfx_path
    } else {
        prefix_path.to_path_buf()
    }
}

fn host_only_pfx_exists(
    prefix_path: &Path,
    pfx_path: &Path,
    probe: &dyn HostPathProbe,
    flatpak: bool,
) -> bool {
    flatpak
        && prefix_path.is_absolute()
        && !prefix_path.is_dir()
        && probe.is_dir_on_host(&pfx_path.to_string_lossy())
}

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

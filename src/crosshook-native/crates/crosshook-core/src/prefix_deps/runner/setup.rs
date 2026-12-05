//! Setting a Proton prefix up with another Proton build before an explicit
//! Windows-version repair (YAN-3203).
//!
//! Proton links a prefix's Wine DLLs (`drive_c/windows/system32/*.dll`, …)
//! into the build that set it up. Once that build is uninstalled, no other
//! build's `wine` can start in the prefix (`could not load kernel32.dll`), so
//! a winetricks restore with another build always fails. Running the other
//! build's `proton run wineboot -u` first re-links the prefix to that build
//! and records it in `config_info`: this upgrades the prefix to the build, as
//! a game launch with it would. Only an explicit, user-started repair does
//! this, never startup or pre-install recovery.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use tokio::process::Command;

use super::bounded::{run_bounded, BoundedError, Limits, DRAIN_GRACE};
use super::command::normalize_prefix_path;
use super::proton_select::{ProtonBuild, ProtonBuildSource};
use super::proton_wine::{proton_build_is_usable, proton_build_name, proton_path_from_compat_data};
use super::sanitize::summarize_tool_stderr;
use crate::launch::runtime_helpers::proton_command::build_direct_proton_command_lifecycle_with;
use crate::launch::runtime_helpers::{host_environment_map, merge_runtime_proton_into_map};
use crate::platform::{
    is_flatpak, normalize_flatpak_host_path, normalized_path_is_dir_on_host,
    normalized_path_is_executable_file_on_host,
};

/// Maximum time a prefix setup may take (its own bound, before the restore's).
pub(super) const SETUP_TIMEOUT: Duration = Duration::from_secs(120);

/// Whether an explicit repair running with `build` must first set the prefix
/// at `prefix_path` up with it: the prefix was set up by Proton (its
/// `config_info` names a build), that build's directory is gone (uninstalled,
/// not merely unusable: a half-removed build or one on an unmounted drive
/// that still shows is never replaced), and `build` is another usable build,
/// which [`super::resolve_proton_build`] only picks when the prefix's own
/// build is unusable. Blocking (reads `config_info`; host test under Flatpak).
pub fn repair_sets_up_prefix(prefix_path: &Path, build: &ProtonBuild) -> bool {
    build.usable
        && build.source != ProtonBuildSource::PrefixBuild
        && proton_path_from_compat_data(prefix_path)
            .is_some_and(|own| !normalized_path_is_dir_on_host(&normalize_flatpak_host_path(&own)))
}

/// Sets the Proton prefix `prefix_path` (its `pfx` or compat-data root) up
/// with the Proton build at `proton_path` (`proton run wineboot -u`) and
/// checks that the prefix now records a usable build. The child leads its own
/// process group and is killed with it after [`SETUP_TIMEOUT`].
///
/// # Errors
/// A sanitized, path-free text naming the build: no `proton` launcher, a
/// prefix that is not a compat-data `pfx`, a spawn failure, a timeout, a
/// non-zero exit (with Wine's own error lines when it printed any) or a
/// prefix that does not then record this (usable) build.
pub async fn setup_prefix_with_proton(prefix_path: &str, proton_path: &str) -> Result<(), String> {
    setup_prefix_with_limits(
        prefix_path,
        proton_path,
        Limits {
            timeout: SETUP_TIMEOUT,
            drain_grace: DRAIN_GRACE,
        },
        is_flatpak(),
    )
    .await
}

/// [`setup_prefix_with_proton`] with explicit limits and Flatpak decision.
pub(super) async fn setup_prefix_with_limits(
    prefix_path: &str,
    proton_path: &str,
    limits: Limits,
    flatpak: bool,
) -> Result<(), String> {
    let build = proton_build_name(proton_path).unwrap_or_else(|| "unknown".to_string());
    let what = format!("setting up the prefix with Proton build “{build}”");
    let (prefix, proton) = (prefix_path.to_string(), proton_path.to_string());
    // Resolving the prefix and the launcher are host file tests under Flatpak.
    let built =
        tokio::task::spawn_blocking(move || build_setup_command(&prefix, &proton, flatpak)).await;
    let (mut command, compat_root, build_root) = match built {
        Ok(Ok(command)) => command,
        Ok(Err(reason)) => return Err(format!("{what} failed: {reason}")),
        Err(error) => return Err(format!("{what} failed: {error}")),
    };
    command.arg("wineboot").arg("-u");
    command.stdout(Stdio::null());
    command.stderr(Stdio::piped());

    let output = match run_bounded(command, limits).await {
        Ok(output) => output,
        Err(BoundedError::Spawn(error)) => {
            return Err(summarize_tool_stderr(&format!(
                "{what} failed to start: {error}"
            )))
        }
        Err(BoundedError::Wait(error)) => {
            return Err(summarize_tool_stderr(&format!("{what} failed: {error}")))
        }
        Err(BoundedError::TimedOut) => {
            return Err(format!(
                "{what} timed out after {} seconds",
                limits.timeout.as_secs_f64()
            ))
        }
    };
    if !output.status.success() {
        let stderr = summarize_tool_stderr(&String::from_utf8_lossy(&output.stderr));
        return Err(format!(
            "{what} failed (exit code {:?}): {stderr}",
            output.status.code()
        ));
    }
    let recorded = tokio::task::spawn_blocking(move || {
        proton_path_from_compat_data(&compat_root).is_some_and(|recorded| {
            same_dir(Path::new(&recorded), &build_root) && proton_build_is_usable(&recorded)
        })
    })
    .await
    .unwrap_or(false);
    if recorded {
        Ok(())
    } else {
        Err(format!(
            "{what} did not finish: the prefix does not record this build"
        ))
    }
}

/// Whether `a` and `b` name the same directory (canonical when both
/// resolve, else as written).
fn same_dir(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => a.components().eq(b.components()),
    }
}

/// The lifecycle-bound `<proton> run` command for the prefix (Proton's own
/// environment: `STEAM_COMPAT_DATA_PATH` is the compat-data root of `pfx`),
/// that root and the build's directory. Blocking.
fn build_setup_command(
    prefix_path: &str,
    proton_path: &str,
    flatpak: bool,
) -> Result<(Command, PathBuf, PathBuf), String> {
    let launcher = proton_launcher(proton_path)?;
    let build_root = Path::new(&launcher)
        .parent()
        .ok_or_else(|| "the Proton build has no proton launcher".to_string())?
        .to_path_buf();
    let pfx =
        normalize_prefix_path(prefix_path).map_err(|_| "the prefix does not exist".to_string())?;
    let pfx = PathBuf::from(pfx);
    let compat_root = pfx
        .parent()
        .filter(|_| pfx.file_name().is_some_and(|name| name == "pfx"))
        .ok_or_else(|| "the prefix is not a Proton compat-data prefix".to_string())?
        .to_path_buf();
    let mut environment = host_environment_map();
    merge_runtime_proton_into_map(&mut environment, &pfx.to_string_lossy(), "");
    let command =
        build_direct_proton_command_lifecycle_with(&launcher, &environment, None, flatpak);
    Ok((command, compat_root, build_root))
}

/// The `proton` launcher of the build at `proton_path` (the launcher itself
/// or the build's directory). Blocking (host file tests under Flatpak).
fn proton_launcher(proton_path: &str) -> Result<String, String> {
    let normalized = normalize_flatpak_host_path(proton_path.trim());
    let path = Path::new(&normalized);
    let launcher = if normalized_path_is_dir_on_host(&normalized) {
        path.join("proton").to_string_lossy().into_owned()
    } else {
        normalized.clone()
    };
    (path.is_absolute() && normalized_path_is_executable_file_on_host(&launcher))
        .then_some(launcher)
        .ok_or_else(|| "the Proton build has no proton launcher".to_string())
}

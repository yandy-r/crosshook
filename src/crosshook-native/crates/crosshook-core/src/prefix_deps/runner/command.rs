use std::fs;
use std::path::{Path, PathBuf};

use tokio::process::Command;

use super::proton_wine::ProtonWine;
use crate::launch::runtime_helpers::{host_environment_map, resolve_wine_prefix_path};
use crate::platform::{
    host_command_with_isolated_env_lifecycle_inner, is_flatpak, normalize_flatpak_host_path,
};
use crate::prefix_deps::{PrefixDepsError, PrefixDepsTool};

/// What a prefix dependency command does to the prefix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CommandPurpose<'a> {
    /// The read-only `list-installed` check. `scope`, when set, is exported
    /// as [`CHECK_SCOPE_ENV`] so the check's own process tree (including
    /// Wine processes that `setsid()` out of its process group) can be found
    /// and ended without touching anything else on the prefix.
    Check { scope: Option<&'a str> },
    /// An install or a Windows-version restore.
    Mutation,
}

/// Environment variable carrying a check's scope marker (see
/// [`CommandPurpose::Check`]). Every process the check starts inherits it,
/// on the host too: `flatpak-spawn --env` passes it to the host child.
pub const CHECK_SCOPE_ENV: &str = "CROSSHOOK_PREFIX_CHECK_SCOPE";

/// `WINEDLLOVERRIDES` of a check: if Wine ever boots the prefix during the
/// check, it must not open the wine-mono or wine-gecko install prompt.
const CHECK_DLL_OVERRIDES: &str = "mscoree,mshtml=";

/// Turns off winetricks' online latest-version check (protontricks passes it
/// on to the winetricks it runs).
const WINETRICKS_VERSION_CHECK_ENV: &str = "WINETRICKS_LATEST_VERSION_CHECK";

/// The tool a prefix dependency command runs and the prefix it runs on.
#[derive(Debug, Clone, Copy)]
pub(super) struct ToolCommand<'a> {
    pub(super) binary_path: &'a str,
    pub(super) prefix_path: &'a str,
    pub(super) tool: PrefixDepsTool,
    /// The profile's Proton build; required for winetricks, unused by
    /// protontricks (which resolves the app's Proton itself).
    pub(super) proton_path: Option<&'a str>,
}

/// Build a prefix dependency command bound to the Flatpak proxy lifetime so
/// cancellation and timeouts also stop the host process.
pub(super) fn build_prefix_dep_mutation_command(
    spec: ToolCommand<'_>,
) -> Result<(Command, PathBuf), PrefixDepsError> {
    build_prefix_dep_command_with(spec, CommandPurpose::Mutation, is_flatpak())
}

/// [`build_prefix_dep_mutation_command`] with an explicit purpose and
/// Flatpak decision.
///
/// winetricks always runs with the profile's Proton Wine
/// ([`ProtonWine::apply`]); without one the command is refused, never left
/// to fall back to the host's system Wine.
pub(super) fn build_prefix_dep_command_with(
    spec: ToolCommand<'_>,
    purpose: CommandPurpose<'_>,
    flatpak: bool,
) -> Result<(Command, PathBuf), PrefixDepsError> {
    let resolved_prefix = resolved_prefix_path(spec.prefix_path)?;
    let normalized_binary = normalize_flatpak_host_path(spec.binary_path);
    let mut environment = host_environment_map();
    if spec.tool == PrefixDepsTool::Winetricks {
        let proton_path = spec.proton_path.ok_or(PrefixDepsError::ProtonRequired)?;
        ProtonWine::resolve(proton_path)?.apply(&mut environment);
    }
    // winetricks' online "latest version" check prints HTTP headers to
    // stderr, which then hid the real error of a failed restore (YAN-3203).
    environment.insert(
        WINETRICKS_VERSION_CHECK_ENV.to_string(),
        "disabled".to_string(),
    );
    if let CommandPurpose::Check { scope } = purpose {
        if spec.tool == PrefixDepsTool::Winetricks {
            environment.insert(
                "WINEDLLOVERRIDES".to_string(),
                CHECK_DLL_OVERRIDES.to_string(),
            );
        }
        if let Some(scope) = scope {
            environment.insert(CHECK_SCOPE_ENV.to_string(), scope.to_string());
        }
    }
    environment.insert(
        "WINEPREFIX".to_string(),
        resolved_prefix.to_string_lossy().into_owned(),
    );
    let command = host_command_with_isolated_env_lifecycle_inner(
        &normalized_binary,
        &environment,
        None,
        flatpak,
    );
    Ok((command, resolved_prefix))
}

fn resolved_prefix_path(prefix_path: &str) -> Result<PathBuf, PrefixDepsError> {
    let normalized_prefix = normalize_flatpak_host_path(prefix_path);
    let resolved_prefix = resolve_wine_prefix_path(Path::new(&normalized_prefix));
    if !resolved_prefix.is_dir() {
        return Err(PrefixDepsError::PrefixNotInitialized {
            path: resolved_prefix.to_string_lossy().into_owned(),
        });
    }
    fs::canonicalize(&resolved_prefix).map_err(|error| {
        PrefixDepsError::ValidationError(format!(
            "could not canonicalize prefix path {}: {error}",
            resolved_prefix.display()
        ))
    })
}

/// Normalize a host-visible prefix path and resolve its effective `pfx` directory.
pub fn normalize_prefix_path(prefix_path: &str) -> Result<String, PrefixDepsError> {
    Ok(resolved_prefix_path(prefix_path)?
        .to_string_lossy()
        .into_owned())
}

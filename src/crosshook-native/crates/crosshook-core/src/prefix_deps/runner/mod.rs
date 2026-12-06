//! Host-tool runner for prefix dependency checks, installs and Windows-version
//! restoration. Every host command is lifecycle-bound (`--watch-bus` inside
//! Flatpak). Killing the proxy only makes the session helper `SIGINT` the host
//! process group, so a check also carries a scope marker
//! ([`CHECK_SCOPE_ENV`]) its caller sweeps by after a timeout or cancel.

mod bounded;
mod check;
mod command;
mod install;
mod proton_select;
mod proton_wine;
mod restore;
mod sanitize;
mod setup;
mod snapshot;

#[cfg(test)]
mod tests;

pub use check::{check_installed, CheckRequest, CHECK_TIMEOUT};
pub use command::{normalize_prefix_path, CHECK_SCOPE_ENV};
pub use install::prepare_install_packages;
#[cfg(test)]
pub(crate) use install::PreparedPrefixDependencyInstall;
pub use proton_select::{resolve_proton_build, ProtonBuild, ProtonBuildSource, ProtonCandidate};
pub use proton_wine::{proton_build_is_usable, proton_build_name, proton_path_from_compat_data};
pub use restore::restore_prefix_windows_version;
pub use sanitize::{
    sanitize_output_for_ui, wine_failure_hint, MSG_HINT_PREFIX_NOT_OWNED,
    MSG_HINT_WINE_CANNOT_START, MSG_HINT_WINE_SYSTEM_DLLS,
};
pub use setup::{repair_sets_up_prefix, setup_prefix_with_proton};
pub use snapshot::is_windows_version_verb;

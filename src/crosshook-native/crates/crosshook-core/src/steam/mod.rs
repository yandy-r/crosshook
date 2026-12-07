//! Steam discovery and auto-populate foundations.

pub mod app_id;
pub mod app_manifest;
pub mod auto_populate;
mod client_path;
pub mod diagnostics;
pub mod discovery;
pub mod libraries;
pub mod library_scan;
pub mod manifest;
mod models;
mod paths;
pub mod proton;
pub mod running_apps;
pub mod vdf;

pub use app_id::{validate_steam_app_id, SteamAppIdValidationError, MAX_STEAM_APP_ID_DIGITS};
pub use app_manifest::{app_manifest_candidates, app_manifest_path, installed_app_manifests};
pub use auto_populate::attempt_auto_populate;
pub use client_path::{
    is_steam_compatdata_prefix, resolve_steam_client_install_path,
    resolve_steam_client_install_paths, steam_library_root_from_compatdata,
};
pub use diagnostics::DiagnosticCollector;
pub use discovery::{default_steam_roots, discover_steam_root_candidates};
pub use library_scan::{
    scan_installed_games, scan_libraries, InstalledSteamGame, SkippedSteamApp, SteamAppSkipReason,
    SteamLibraryScan,
};
pub use models::{
    ProtonInstall, SteamAutoPopulateFieldState, SteamAutoPopulateRequest, SteamAutoPopulateResult,
    SteamGameMatch, SteamLibrary,
};
pub use proton::discover_compat_tools;
pub use running_apps::{
    parse_running_app_ids, read_running_app_ids, steam_registry_dirs, RunningAppsError,
    STEAM_REGISTRY_FILE_NAME,
};

#[cfg(test)]
mod symlinked_root_tests;

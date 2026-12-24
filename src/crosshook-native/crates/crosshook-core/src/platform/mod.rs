//! Runtime platform detection for Flatpak sandboxing.
//!
//! CrossHook runs both as a host/dev Linux binary and inside a Flatpak sandbox.
//! Several subsystems need to know which of the two
//! environments they are running in so they can adjust process spawning and
//! resource path resolution. This module remains the single source of truth
//! for that decision while delegating the implementation to focused
//! submodules.

mod cleaned_path;
mod detect;
mod dirs;
mod display_path;
mod document_portal_path;
mod env;
mod gateway;
mod gpu;
mod host_display;
mod host_env_policy;
mod host_fs;
mod host_view;
pub mod inherited_env;
mod picked_path;
mod portal_xattr;
mod steam_deck;
#[doc(hidden)]
pub mod trace;
mod xdg;

pub use detect::{is_flatpak, normalize_flatpak_host_path};
pub use dirs::base_dirs;
pub use display_path::home_to_tilde;
pub(crate) use document_portal_path::is_document_portal_path;
pub(crate) use env::is_shell_identifier;
pub use gateway::{
    host_command_exists, host_command_with_env, host_command_with_env_and_directory,
    host_command_with_env_and_directory_lifecycle, host_std_command, host_std_command_lifecycle,
    host_std_command_with_env_and_directory,
};
pub use gpu::{
    has_nvidia_gpu, GpuEnvironment, GpuEnvironmentIssue, GpuProbeRoots, GPU_ENV_OVERRIDES,
};
pub use host_display::{flatpak_host_x11_display, HostX11Display};
pub(crate) use host_fs::resolved_host_path_is_file;
pub use host_fs::{
    host_path_is_dir, host_path_is_file, host_read_dir_names, host_read_file_bytes_if_system_path,
    normalized_path_exists_on_host, normalized_path_is_dir, normalized_path_is_dir_on_host,
    normalized_path_is_executable_file, normalized_path_is_executable_file_on_host,
    normalized_path_is_file, normalized_path_is_file_on_host,
};
pub(crate) use host_view::{
    ensure_directory_visible_or_host_with, path_exists_visible_or_host,
    path_exists_visible_or_host_with, path_is_dir_visible_or_host,
    path_is_dir_visible_or_host_with, path_is_executable_visible_or_host,
    path_is_executable_visible_or_host_with, path_is_file_visible_or_host,
    path_is_file_visible_or_host_with, EnsureDirectoryError, GatewayHostPathProbe, HostPathProbe,
};
pub use picked_path::{
    resolve_picked_host_path_default, resolve_picked_sandbox_path, HostPathError, PickedPathUse,
};
#[cfg(test)]
pub(crate) use portal_xattr::with_test_portal_host_path;
pub use steam_deck::{
    classify_handheld, is_steam_deck, Handheld, HandheldEnv, HandheldSignal, DECK_PANEL,
};
pub use xdg::override_xdg_for_flatpak_host_access;

pub(crate) use env::{EnvSink, SystemEnv};
#[cfg(test)]
pub(crate) use gateway::command_exists_on_search_path;
#[cfg(test)]
pub(crate) use gateway::host_command_with_env_and_directory_lifecycle_inner;
pub(crate) use gateway::{
    host_command_with_env_and_directory_inner, host_command_with_env_inner,
    host_command_with_isolated_env_lifecycle_inner, host_std_command_lifecycle_with,
    is_safe_host_path_lookup_name,
};
pub(crate) use host_fs::{host_read_file_bytes_bounded, is_executable_file_sync, run_bounded};
#[cfg(test)]
pub(crate) use host_view::{FakeHostPathProbe, HOST_DIRECTORY_CREATION_FAILED};
pub(crate) use steam_deck::read_host_os_release_body;

/// Flatpak desktop-portal contracts (GameMode PID registration, Background
/// watchdog protection). Additive to ADR-0001; see
/// `docs/architecture/adr-0002-flatpak-portal-contracts.md`.
pub mod portals;

#[cfg(test)]
pub(crate) mod tests;

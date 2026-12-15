//! Launcher export service: validate, export, preview, list and delete external
//! launcher scripts and desktop entries.
//!
//! # Settings-load failures
//!
//! The global umu preference fills in for a profile without its own. When the
//! settings cannot be loaded, read-only paths (`check_for_profile`, the stale
//! flags of `list`, `profile_launcher`) fall back to `Auto` and log a `warn!`
//! with the redacted error. Paths whose output is written (`reexport_by_slug`
//! and its slug match, `profile_launcher_for_export` for the panel's export
//! and preview) return the settings error and write nothing, so a launcher is
//! never written with an umu mode the user did not choose.

mod export;
mod list;
mod paths;
mod preview;
mod profile;
mod settings;
pub(crate) mod shared;

// Preserve the app-level helpers for existing callers.
pub use crosshook_core::export::launcher::{
    build_profile_request, derive_launcher_name, export_method,
};
pub use crosshook_core::profile::AUTOMATIC_LAUNCHER_SUFFIX;
pub use paths::derive_target_home_path;
pub use profile::{profile_facts, request_can_export, PreviewFile, ProfileLauncher};

use crosshook_core::metadata::MetadataStore;
use crosshook_core::profile::ProfileStore;
use crosshook_core::settings::SettingsStore;

/// Async application service over launcher export, preview, list and delete.
#[derive(Clone)]
pub struct LauncherExportService {
    profiles: ProfileStore,
    settings: SettingsStore,
    metadata: MetadataStore,
}

impl LauncherExportService {
    /// Builds the service from shared stores.
    pub fn new(profiles: ProfileStore, settings: SettingsStore, metadata: MetadataStore) -> Self {
        Self {
            profiles,
            settings,
            metadata,
        }
    }
}

static_assertions::assert_impl_all!(LauncherExportService: Send, Sync);

#[cfg(test)]
mod tests;

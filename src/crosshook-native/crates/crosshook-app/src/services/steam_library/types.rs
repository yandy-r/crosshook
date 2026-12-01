//! IPC types of the Steam library scan and bulk import.
//!
//! The serde shapes mirror `src/types/steam-library.ts` exactly (snake_case
//! fields and values); paths cross the boundary as lossy UTF-8 strings.

use std::path::Path;

use crosshook_core::steam::{InstalledSteamGame, SkippedSteamApp, SteamAppSkipReason};
use serde::{Deserialize, Serialize};

/// An installed Windows game found in a Steam library.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SteamLibraryGame {
    /// Steam App ID (ASCII digits).
    pub app_id: String,
    /// Display name from the app manifest.
    pub name: String,
    /// Install directory of the game.
    pub install_dir: String,
    /// Steam library root that holds the game.
    pub library_path: String,
    /// Derived compatdata directory; it may not exist before the first launch.
    pub compatdata_path: String,
    /// Proton install Steam maps to this game, when one resolves.
    pub proton_path: Option<String>,
    /// Detected game executable, when one candidate wins.
    pub executable_path: Option<String>,
    /// Name of the existing CrossHook profile for this App ID, if any.
    pub existing_profile: Option<String>,
}

impl SteamLibraryGame {
    /// Maps a scanned game, attaching the profile that already owns its App ID.
    pub(crate) fn from_scanned(game: InstalledSteamGame, existing_profile: Option<String>) -> Self {
        Self {
            app_id: game.app_id,
            name: game.name,
            install_dir: path_to_string(&game.install_dir),
            library_path: path_to_string(&game.library_path),
            compatdata_path: path_to_string(&game.compatdata_path),
            proton_path: game.proton_path.as_deref().map(path_to_string),
            executable_path: game.executable_path.as_deref().map(path_to_string),
            existing_profile,
        }
    }
}

/// An installed Steam app the scan excluded, with the reason.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SteamLibrarySkippedApp {
    /// App ID as read from the manifest (may be empty for invalid manifests).
    pub app_id: String,
    /// Manifest name, or the manifest file name when none was read.
    pub name: String,
    /// Why the app is not offered for import.
    pub reason: SteamAppSkipReason,
}

impl From<SkippedSteamApp> for SteamLibrarySkippedApp {
    fn from(app: SkippedSteamApp) -> Self {
        Self {
            app_id: app.app_id,
            name: app.name,
            reason: app.reason,
        }
    }
}

/// Result of `steam_library_scan`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SteamLibraryScanResult {
    /// Importable games, sorted by name then App ID.
    pub games: Vec<SteamLibraryGame>,
    /// Apps found but not offered, in scan order.
    pub skipped: Vec<SteamLibrarySkippedApp>,
    /// Human-readable scan diagnostics.
    pub diagnostics: Vec<String>,
}

/// Why a requested App ID was not imported.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SteamLibraryImportSkipReason {
    /// The App ID is not among the games the scan currently finds.
    NotFound,
    /// A profile for this App ID already exists.
    AlreadyImported,
}

/// A profile created by `steam_library_import`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SteamLibraryImportedProfile {
    /// Steam App ID of the imported game.
    pub app_id: String,
    /// Name the profile was saved under.
    pub profile_name: String,
}

/// A requested App ID that was skipped without error.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SteamLibraryImportSkipped {
    /// Requested Steam App ID.
    pub app_id: String,
    /// Why nothing was written for it.
    pub reason: SteamLibraryImportSkipReason,
}

/// A requested App ID whose profile could not be written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SteamLibraryImportFailure {
    /// Requested Steam App ID.
    pub app_id: String,
    /// Fixed, path-free failure text.
    pub error: String,
}

/// Result of `steam_library_import`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SteamLibraryImportResult {
    /// Profiles written, in request order.
    pub imported: Vec<SteamLibraryImportedProfile>,
    /// Requested App IDs skipped without error.
    pub skipped: Vec<SteamLibraryImportSkipped>,
    /// Requested App IDs whose profile could not be written.
    pub failed: Vec<SteamLibraryImportFailure>,
}

fn path_to_string(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

//! Result types of a Steam library scan.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// A fully installed Windows game found in a Steam library.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledSteamGame {
    /// Steam App ID (validated ASCII digits).
    pub app_id: String,
    /// Display name from the app manifest (falls back to the install directory name).
    pub name: String,
    /// Install directory under `<library>/steamapps/common`.
    pub install_dir: PathBuf,
    /// Steam library root that holds the game.
    pub library_path: PathBuf,
    /// Derived `<library>/steamapps/compatdata/<app_id>`; it may not exist
    /// before the game's first launch.
    pub compatdata_path: PathBuf,
    /// Proton install Steam maps to this game, when exactly one resolves.
    pub proton_path: Option<PathBuf>,
    /// Detected game executable, when one candidate wins.
    pub executable_path: Option<PathBuf>,
}

/// Why a Steam app found in a library is not offered for import.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SteamAppSkipReason {
    /// Proton, Steam Linux Runtime, redistributables and other Steam tools.
    Tool,
    /// No Windows executable in the install directory.
    NativeLinux,
    /// The manifest does not report the app as fully installed.
    NotFullyInstalled,
    /// Unreadable, oversized or malformed manifest, or an install directory
    /// that is missing or outside the library.
    InvalidManifest,
    /// The same App ID was already found in an earlier library.
    Duplicate,
}

/// A Steam app that the scan found but does not offer for import.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkippedSteamApp {
    /// App ID as read from the manifest (may be empty for invalid manifests).
    pub app_id: String,
    /// Manifest name, or the manifest file name when none was read.
    pub name: String,
    /// Why the app was skipped.
    pub reason: SteamAppSkipReason,
}

/// Outcome of scanning every Steam library.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SteamLibraryScan {
    /// Importable games, sorted by name (case-insensitive), then numerically by App ID.
    pub games: Vec<InstalledSteamGame>,
    /// Apps found but not offered, in scan order.
    pub skipped: Vec<SkippedSteamApp>,
    /// Human-readable scan diagnostics.
    pub diagnostics: Vec<String>,
}

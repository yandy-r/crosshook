//! Steam's own record of which apps are running.
//!
//! The Steam client keeps a Windows-registry emulation in `registry.vdf`
//! inside its user directory (`~/.steam`, or the Flatpak Steam's
//! `~/.var/app/com.valvesoftware.Steam/.steam`). While a game runs, Steam sets
//! `Registry/HKCU/Software/Valve/Steam/apps/<App ID>/Running` to `1` (and
//! `RunningAppID` to that id) and rewrites the file; it clears both when the
//! game exits. Reading this file is how CrossHook learns about games started
//! outside it (from the Steam client) without scanning processes.
//!
//! The file is read beneath a held directory handle ([`PinnedRoot`]) with no
//! symlink followed, checked to be a regular file and capped at
//! [`MAX_REGISTRY_BYTES`]. Errors carry no paths.

use std::collections::BTreeSet;
use std::fmt;
use std::io::Read;
use std::path::{Path, PathBuf};

use super::app_id::MAX_STEAM_APP_ID_DIGITS;
use super::vdf::{parse_vdf, VdfNode};
use crate::fs_util::{PinnedRoot, WorkspacePathError};

/// File name of Steam's registry emulation inside its user directory.
pub const STEAM_REGISTRY_FILE_NAME: &str = "registry.vdf";

/// Largest `registry.vdf` read. Real files are a few KiB to a few hundred
/// KiB; anything larger is refused rather than parsed.
pub const MAX_REGISTRY_BYTES: u64 = 8 * 1024 * 1024;

/// Key path from the file root to the per-app table.
const STEAM_KEY_PATH: [&str; 5] = ["registry", "hkcu", "software", "valve", "steam"];

/// Why the running apps could not be read. Messages are fixed and path-free.
#[derive(Debug)]
pub enum RunningAppsError {
    /// `registry.vdf` does not exist (Steam never ran, or is mid-rewrite).
    Missing,
    /// The entry is not a regular file, a symlink, or too large.
    Refused,
    /// The file is not valid VDF.
    Malformed,
    /// Any other I/O failure.
    Io(std::io::Error),
}

impl fmt::Display for RunningAppsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Missing => "Steam registry file not found",
            Self::Refused => "Steam registry file refused",
            Self::Malformed => "Steam registry file is malformed",
            Self::Io(_) => "Steam registry file could not be read",
        })
    }
}

impl std::error::Error for RunningAppsError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(source) => Some(source),
            _ => None,
        }
    }
}

/// Steam user directories that may hold `registry.vdf`, in priority order:
/// the native client's `~/.steam`, then the Flatpak Steam's. Callers keep the
/// ones that exist.
#[must_use]
pub fn steam_registry_dirs(home: &Path) -> [PathBuf; 2] {
    [
        home.join(".steam"),
        home.join(".var/app/com.valvesoftware.Steam/.steam"),
    ]
}

/// Reads the App IDs Steam marks as running from `registry.vdf` beneath
/// `dir`.
///
/// # Errors
/// See [`RunningAppsError`].
pub fn read_running_app_ids(dir: &PinnedRoot) -> Result<BTreeSet<String>, RunningAppsError> {
    let file = dir
        .open_file_no_symlinks(Path::new(STEAM_REGISTRY_FILE_NAME))
        .map_err(|error| match error {
            WorkspacePathError::NotFound => RunningAppsError::Missing,
            WorkspacePathError::Io { source, .. } => RunningAppsError::Io(source),
            _ => RunningAppsError::Refused,
        })?;
    let metadata = file.metadata().map_err(RunningAppsError::Io)?;
    if !metadata.is_file() || metadata.len() > MAX_REGISTRY_BYTES {
        return Err(RunningAppsError::Refused);
    }
    let mut content = String::new();
    file.take(MAX_REGISTRY_BYTES + 1)
        .read_to_string(&mut content)
        .map_err(|error| match error.kind() {
            std::io::ErrorKind::InvalidData => RunningAppsError::Malformed,
            _ => RunningAppsError::Io(error),
        })?;
    if content.len() as u64 > MAX_REGISTRY_BYTES {
        return Err(RunningAppsError::Refused);
    }
    parse_running_app_ids(&content)
}

/// The App IDs `content` (a `registry.vdf`) marks as running: every
/// `apps/<id>` with `Running` set to `1`, plus a non-zero `RunningAppID`.
/// Keys match case-insensitively; ids that are not 1 to
/// [`MAX_STEAM_APP_ID_DIGITS`] ASCII digits (or are `0`) are skipped.
///
/// # Errors
/// [`RunningAppsError::Malformed`] when `content` is not valid VDF or lacks
/// the `Registry/HKCU/Software/Valve/Steam` key (an empty or partly written
/// file).
pub fn parse_running_app_ids(content: &str) -> Result<BTreeSet<String>, RunningAppsError> {
    let root = parse_vdf(content).map_err(|_| RunningAppsError::Malformed)?;
    let mut running = BTreeSet::new();
    // Steam always writes this key; without it the file is empty or was
    // read mid-rewrite, which must not read as "nothing runs".
    let Some(steam) = steam_key(&root) else {
        return Err(RunningAppsError::Malformed);
    };
    if let Some(id) = steam.get_child("RunningAppID").and_then(node_app_id) {
        running.insert(id);
    }
    if let Some(apps) = steam.get_child("apps") {
        for (id, app) in &apps.children {
            let is_running = app
                .get_child("Running")
                .and_then(|node| node.value.as_deref())
                .is_some_and(|value| value.trim() == "1");
            if is_running && is_app_id(id) {
                running.insert(id.clone());
            }
        }
    }
    Ok(running)
}

fn steam_key(root: &VdfNode) -> Option<&VdfNode> {
    STEAM_KEY_PATH
        .iter()
        .try_fold(root, |node, key| node.get_child(key))
}

fn node_app_id(node: &VdfNode) -> Option<String> {
    let value = node.value.as_deref()?.trim();
    is_app_id(value).then(|| value.to_string())
}

fn is_app_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_STEAM_APP_ID_DIGITS
        && value.bytes().all(|byte| byte.is_ascii_digit())
        && value.bytes().any(|byte| byte != b'0')
}

#[cfg(test)]
#[path = "running_apps_tests.rs"]
mod tests;

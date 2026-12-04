//! Steam compatdata path helpers: the Steam client install root a compatdata
//! path belongs to, and whether a prefix lives in Steam's compatdata.
//!
//! Profiles store `steam.compatdata_path` (`<steam root>/steamapps/compatdata/<app id>`),
//! not the Steam client install path, so callers recover the root from it.

use std::cell::RefCell;
use std::collections::HashMap;
use std::env;
use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};

use crate::platform::{
    is_flatpak, normalize_flatpak_host_path, normalized_path_is_dir_on_host,
    normalized_path_is_file_on_host,
};

const STEAM_COMPATDATA_MARKER: &str = "/steamapps/compatdata/";

trait SteamClientPathProbe {
    fn is_dir(&self, path: &Path) -> bool;
    fn is_file(&self, path: &Path) -> bool;
}

struct HostSteamClientPathProbe;

impl SteamClientPathProbe for HostSteamClientPathProbe {
    fn is_dir(&self, path: &Path) -> bool {
        path.to_str().map_or_else(
            || !is_flatpak() && path.is_dir(),
            normalized_path_is_dir_on_host,
        )
    }

    fn is_file(&self, path: &Path) -> bool {
        path.to_str().map_or_else(
            || !is_flatpak() && path.is_file(),
            normalized_path_is_file_on_host,
        )
    }
}

/// Resolves profile compatdata paths in order, with one filesystem probe per
/// distinct path and file kind for the batch. No probe result is kept afterward.
#[must_use]
pub fn resolve_steam_client_install_paths<'a>(
    compatdata_paths: impl IntoIterator<Item = &'a str>,
) -> Vec<PathBuf> {
    let env_path = env::var_os("STEAM_COMPAT_CLIENT_INSTALL_PATH");
    let home = env::var_os("HOME").map(PathBuf::from);
    resolve_steam_client_install_paths_with(
        compatdata_paths,
        env_path.as_deref(),
        home.as_deref(),
        &HostSteamClientPathProbe,
    )
}

fn resolve_steam_client_install_paths_with<'a>(
    compatdata_paths: impl IntoIterator<Item = &'a str>,
    env_path: Option<&OsStr>,
    home: Option<&Path>,
    filesystem: &impl SteamClientPathProbe,
) -> Vec<PathBuf> {
    let cached = CachedProbe {
        filesystem,
        dirs: RefCell::default(),
        files: RefCell::default(),
    };
    compatdata_paths
        .into_iter()
        .map(|path| resolve_steam_client_install_path_with(path, "", env_path, home, &cached))
        .collect()
}

struct CachedProbe<'a, P> {
    filesystem: &'a P,
    dirs: RefCell<HashMap<PathBuf, bool>>,
    files: RefCell<HashMap<PathBuf, bool>>,
}

impl<P: SteamClientPathProbe> SteamClientPathProbe for CachedProbe<'_, P> {
    fn is_dir(&self, path: &Path) -> bool {
        *self
            .dirs
            .borrow_mut()
            .entry(path.to_owned())
            .or_insert_with(|| self.filesystem.is_dir(path))
    }

    fn is_file(&self, path: &Path) -> bool {
        *self
            .files
            .borrow_mut()
            .entry(path.to_owned())
            .or_insert_with(|| self.filesystem.is_file(path))
    }
}

/// Resolves one validated Steam client install root.
///
/// Candidates are checked in this order: `configured_default`,
/// `STEAM_COMPAT_CLIENT_INSTALL_PATH`, the client root encoded in
/// `compatdata_path`, the nearest `steam.sh` ancestor of `compatdata_path`, and
/// the standard roots below `HOME`. An empty path means that no valid client
/// root was found.
///
/// Validation uses host-visible filesystem probes so the same resolver works
/// for native and Flatpak callers. Relative paths and paths containing `..`
/// are never probed.
#[must_use]
pub fn resolve_steam_client_install_path(
    compatdata_path: &str,
    configured_default: &str,
) -> PathBuf {
    let env_steam_path = env::var_os("STEAM_COMPAT_CLIENT_INSTALL_PATH");
    let home = env::var_os("HOME").map(PathBuf::from);
    resolve_steam_client_install_path_with(
        compatdata_path,
        configured_default,
        env_steam_path.as_deref(),
        home.as_deref(),
        &HostSteamClientPathProbe,
    )
}

fn resolve_steam_client_install_path_with(
    compatdata_path: &str,
    configured_default: &str,
    env_steam_path: Option<&OsStr>,
    home: Option<&Path>,
    filesystem: &impl SteamClientPathProbe,
) -> PathBuf {
    if let Some(path) = validated_root(configured_default, filesystem) {
        return path;
    }

    if let Some(path) = env_steam_path
        .and_then(normalize_os_candidate)
        .and_then(|path| validated_normalized_root(&path, filesystem))
    {
        return path;
    }

    let normalized_compatdata = normalize_compatdata_candidate(compatdata_path);
    if let Some(path) = normalized_compatdata.as_deref() {
        let normalized = path.to_string_lossy();
        if let Some(root) = steam_root_from_normalized_compatdata(&normalized) {
            if let Some(path) = validated_normalized_root(Path::new(root), filesystem) {
                return path;
            }
        }

        for ancestor in path.ancestors() {
            if !filesystem.is_file(&ancestor.join("steam.sh")) {
                continue;
            }
            if let Some(path) = validated_normalized_root(ancestor, filesystem) {
                return path;
            }
        }
    }

    if let Some(home) = home.and_then(|path| normalize_os_candidate(path.as_os_str())) {
        for candidate in super::discovery::default_steam_roots(&home) {
            if let Some(path) = validated_normalized_root(&candidate, filesystem) {
                return path;
            }
        }
    }

    PathBuf::new()
}

fn validated_root(raw_path: &str, filesystem: &impl SteamClientPathProbe) -> Option<PathBuf> {
    let path = normalize_string_candidate(raw_path)?;
    validated_normalized_root(&path, filesystem)
}

fn validated_normalized_root(
    path: &Path,
    filesystem: &impl SteamClientPathProbe,
) -> Option<PathBuf> {
    if !path.is_absolute()
        || path
            .components()
            .any(|component| matches!(component, Component::ParentDir))
    {
        return None;
    }

    let is_client_root = filesystem.is_dir(&path.join("steamapps"))
        && (filesystem.is_dir(&path.join("config"))
            || filesystem.is_file(&path.join("steam.sh"))
            || filesystem.is_dir(&path.join("ubuntu12_32")));
    is_client_root.then(|| path.to_path_buf())
}

fn normalize_string_candidate(raw_path: &str) -> Option<PathBuf> {
    let normalized = normalize_flatpak_host_path(raw_path);
    let path = PathBuf::from(normalized.trim());
    validate_absolute_candidate(path)
}

fn normalize_compatdata_candidate(raw_path: &str) -> Option<PathBuf> {
    normalize_string_candidate(&raw_path.trim().replace('\\', "/"))
}

fn normalize_os_candidate(raw_path: &OsStr) -> Option<PathBuf> {
    let path = match raw_path.to_str() {
        Some(path) => PathBuf::from(normalize_flatpak_host_path(path)),
        None => PathBuf::from(raw_path),
    };
    validate_absolute_candidate(path)
}

fn validate_absolute_candidate(path: PathBuf) -> Option<PathBuf> {
    (!path.as_os_str().is_empty()
        && path.is_absolute()
        && !path
            .components()
            .any(|component| matches!(component, Component::ParentDir)))
    .then_some(path)
}

fn steam_root_from_normalized_compatdata(compatdata_path: &str) -> Option<&str> {
    compatdata_path
        .split_once(STEAM_COMPATDATA_MARKER)
        .map(|(steam_root, _)| steam_root)
}

/// Extracts the Steam library root spelled in `compatdata_path`, or an empty string
/// when the path has no `/steamapps/compatdata/` marker. This is a path-only hint.
///
/// Surrounding whitespace is trimmed and `\` separators are normalized to `/` first.
#[must_use]
pub fn steam_library_root_from_compatdata(compatdata_path: &str) -> String {
    let normalized = compatdata_path.trim().replace('\\', "/");
    steam_root_from_normalized_compatdata(&normalized)
        .map(str::to_owned)
        .unwrap_or_default()
}

/// `true` for a Steam-managed prefix: `<…>/compatdata/<id>` or
/// `<…>/compatdata/<id>/pfx`. Path-only; the filesystem is not read.
#[must_use]
pub fn is_steam_compatdata_prefix(prefix: &Path) -> bool {
    let compat_dir = if prefix.file_name().and_then(|name| name.to_str()) == Some("pfx") {
        prefix.parent()
    } else {
        Some(prefix)
    };
    compat_dir
        .and_then(Path::parent)
        .and_then(Path::file_name)
        .and_then(|name| name.to_str())
        == Some("compatdata")
}

#[cfg(test)]
mod tests;

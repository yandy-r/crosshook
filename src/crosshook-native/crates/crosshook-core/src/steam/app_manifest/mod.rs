//! Locating one Steam app's `appmanifest_<App ID>.acf` across discovered
//! libraries.
//!
//! The single lookup every by-App-ID caller delegates to. Libraries are
//! searched in the order given (discovery order); callers decide what to do
//! with a manifest that does not parse. The App ID is used verbatim (callers
//! trim it); one that is empty or fails [`validate_steam_app_id`] finds
//! nothing, so it is never joined into a path.

use std::path::{Path, PathBuf};

use super::app_id::validate_steam_app_id;
use super::models::SteamLibrary;

/// Path of `appmanifest_<app_id>.acf` inside one `steamapps` directory.
#[must_use]
pub fn app_manifest_path(steamapps_path: &Path, app_id: &str) -> PathBuf {
    steamapps_path.join(format!("appmanifest_{app_id}.acf"))
}

/// `appmanifest_<app_id>.acf` paths of every library, in library order,
/// whether or not they exist. Empty when `app_id` is empty or not a valid
/// Steam App ID.
pub fn app_manifest_candidates<'a>(
    libraries: &'a [SteamLibrary],
    app_id: &'a str,
) -> impl Iterator<Item = PathBuf> + 'a {
    let searchable = !app_id.is_empty() && validate_steam_app_id(app_id).is_ok();
    let libraries = if searchable { libraries } else { &[] };
    libraries
        .iter()
        .map(move |library| app_manifest_path(&library.steamapps_path, app_id))
}

/// The app's manifests that are regular files (symlinks followed), in library
/// order. Use `.next()` for the first installed copy, or keep iterating to
/// fall through to a later library when one does not parse.
pub fn installed_app_manifests<'a>(
    libraries: &'a [SteamLibrary],
    app_id: &'a str,
) -> impl Iterator<Item = PathBuf> + 'a {
    app_manifest_candidates(libraries, app_id).filter(|path| path.is_file())
}

#[cfg(test)]
mod tests;

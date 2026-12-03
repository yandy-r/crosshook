//! The Wine of the profile's Proton build, which every winetricks run uses.
//!
//! winetricks runs `$WINE`/`$WINESERVER`, falling back to the host's system
//! Wine on `PATH`. System Wine on a Proton prefix "updates" it (rewrites its
//! registry hives) and can block on a modal wine-mono prompt, so a winetricks
//! command is never built without the profile's Proton Wine.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::Read;
use std::path::Path;

use crate::platform::{
    normalize_flatpak_host_path, normalized_path_is_dir_on_host,
    normalized_path_is_executable_file_on_host,
};
use crate::prefix_deps::PrefixDepsError;

/// Wine binary directories of a Proton build, newest layout first.
const PROTON_WINE_BIN_DIRS: [&str; 2] = ["files/bin", "dist/bin"];

/// Fonts directories Proton records in `config_info`, newest layout first.
const PROTON_FONTS_DIRS: [&str; 2] = ["files/share/fonts", "dist/share/fonts"];

/// `config_info` is a few short lines; anything larger is not Proton's.
const CONFIG_INFO_MAX_BYTES: u64 = 64 * 1024;

/// The Proton build that last set up the prefix at `prefix_path` (a
/// compat-data root or its `pfx`), from the `config_info` file Proton writes
/// next to `pfx` (line 1 is the version, line 2 the build's fonts dir).
///
/// That build's Wine matches the prefix's `.update-timestamp`, so running it
/// never "updates" the prefix. `None` when there is no readable, well-formed
/// `config_info`; the build itself is checked later by [`ProtonWine::resolve`].
pub fn proton_path_from_compat_data(prefix_path: &Path) -> Option<String> {
    let root = if prefix_path.file_name().is_some_and(|name| name == "pfx") {
        prefix_path.parent()?
    } else {
        prefix_path
    };
    let mut text = String::new();
    File::open(root.join("config_info"))
        .ok()?
        .take(CONFIG_INFO_MAX_BYTES)
        .read_to_string(&mut text)
        .ok()?;
    let fonts = Path::new(text.lines().nth(1)?.trim());
    if !fonts.is_absolute() {
        return None;
    }
    PROTON_FONTS_DIRS.iter().find_map(|dir| {
        let mut build = fonts;
        for _ in Path::new(dir).components() {
            build = build.parent()?;
        }
        (build.join(dir) == fonts).then(|| build.to_string_lossy().into_owned())
    })
}

/// The Proton build winetricks runs with on `prefix_path`: the prefix's own
/// build ([`proton_path_from_compat_data`]) when its Wine resolves, since that
/// Wine never "updates" the prefix, else `fallback` (the profile's build).
/// Blocking (host file tests under Flatpak).
pub fn resolve_prefix_proton(
    prefix_path: &Path,
    fallback: impl FnOnce() -> Option<String>,
) -> Option<String> {
    proton_path_from_compat_data(prefix_path)
        .filter(|build| proton_build_is_usable(build))
        .or_else(fallback)
}

/// Whether the Proton build at `proton_path` (its `proton` launcher or its
/// directory) has the `wine` and `wineserver` winetricks runs. Blocking (host
/// file tests under Flatpak).
pub fn proton_build_is_usable(proton_path: &str) -> bool {
    ProtonWine::resolve(proton_path).is_ok()
}

/// Longest build name shown to the user, in characters.
const BUILD_NAME_MAX_CHARS: usize = 64;

/// The display name of the Proton build at `proton_path`: the name of the
/// build's directory (`GE-Proton11-16`), never a path, without control or
/// bidi-override characters and capped at 64 characters. `None` for an empty
/// or relative path. Blocking (host file test under Flatpak).
pub fn proton_build_name(proton_path: &str) -> Option<String> {
    let normalized = normalize_flatpak_host_path(proton_path.trim());
    let path = Path::new(&normalized);
    if !path.is_absolute() {
        return None;
    }
    let root = if normalized_path_is_dir_on_host(&normalized) {
        path
    } else {
        path.parent()?
    };
    let name: String = root
        .file_name()?
        .to_string_lossy()
        .chars()
        .filter(|c| !c.is_control() && !is_bidi_control(*c))
        .take(BUILD_NAME_MAX_CHARS)
        .collect();
    let name = name.trim();
    (!name.is_empty()).then(|| name.to_string())
}

/// Unicode bidi marks and overrides, which could reorder the text around
/// the name.
fn is_bidi_control(c: char) -> bool {
    matches!(c, '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

/// Host paths of a Proton build's `wine`, `wineserver` and their `bin` dir.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ProtonWine {
    wine: String,
    wineserver: String,
    bin_dir: String,
}

impl ProtonWine {
    /// Resolves the Wine of the Proton build at `proton_path`: the `proton`
    /// launcher script or the build's directory. Both `wine` and `wineserver`
    /// must be executable files on the host.
    ///
    /// # Errors
    /// [`PrefixDepsError::ProtonRequired`] for an empty path and
    /// [`PrefixDepsError::ProtonWineNotFound`] for a relative path or a build
    /// without both binaries.
    pub(crate) fn resolve(proton_path: &str) -> Result<Self, PrefixDepsError> {
        let normalized = normalize_flatpak_host_path(proton_path.trim());
        if normalized.is_empty() {
            return Err(PrefixDepsError::ProtonRequired);
        }
        let path = Path::new(&normalized);
        if !path.is_absolute() {
            return Err(PrefixDepsError::ProtonWineNotFound);
        }
        let root = if normalized_path_is_dir_on_host(&normalized) {
            path
        } else {
            path.parent().ok_or(PrefixDepsError::ProtonWineNotFound)?
        };
        PROTON_WINE_BIN_DIRS
            .iter()
            .map(|dir| root.join(dir))
            .find_map(|bin_dir| {
                let wine = bin_dir.join("wine").to_string_lossy().into_owned();
                let wineserver = bin_dir.join("wineserver").to_string_lossy().into_owned();
                (normalized_path_is_executable_file_on_host(&wine)
                    && normalized_path_is_executable_file_on_host(&wineserver))
                .then(|| Self {
                    wine,
                    wineserver,
                    bin_dir: bin_dir.to_string_lossy().into_owned(),
                })
            })
            .ok_or(PrefixDepsError::ProtonWineNotFound)
    }

    /// Points winetricks at this Wine: `WINE`, `WINELOADER`, `WINESERVER`,
    /// and the `bin` dir first on `PATH` (for the tools winetricks runs by
    /// bare name).
    pub(crate) fn apply(&self, environment: &mut BTreeMap<String, String>) {
        environment.insert("WINE".to_string(), self.wine.clone());
        environment.insert("WINELOADER".to_string(), self.wine.clone());
        environment.insert("WINESERVER".to_string(), self.wineserver.clone());
        let path = match environment.get("PATH").map(String::as_str) {
            Some(existing) if !existing.is_empty() => format!("{}:{existing}", self.bin_dir),
            _ => self.bin_dir.clone(),
        };
        environment.insert("PATH".to_string(), path);
    }
}

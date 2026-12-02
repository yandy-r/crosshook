//! The Wine of the profile's Proton build, which every winetricks run uses.
//!
//! winetricks runs `$WINE`/`$WINESERVER`, falling back to the host's system
//! Wine on `PATH`. System Wine on a Proton prefix "updates" it (rewrites its
//! registry hives) and can block on a modal wine-mono prompt, so a winetricks
//! command is never built without the profile's Proton Wine.

use std::collections::BTreeMap;
use std::path::Path;

use crate::platform::{
    normalize_flatpak_host_path, normalized_path_is_dir_on_host,
    normalized_path_is_executable_file_on_host,
};
use crate::prefix_deps::PrefixDepsError;

/// Wine binary directories of a Proton build, newest layout first.
const PROTON_WINE_BIN_DIRS: [&str; 2] = ["files/bin", "dist/bin"];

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

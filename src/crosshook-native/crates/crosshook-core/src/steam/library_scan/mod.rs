//! Steam library scan: lists the fully installed Windows games in every
//! Steam library so they can be imported as profiles.
//!
//! The scan is read-only and treats library contents as untrusted: manifests
//! are size-bounded and read without following symlinks, install directories
//! must stay inside `steamapps/common`, and diagnostics never carry file
//! content.

mod executable;
mod manifest_entry;
mod tools;
mod types;

#[cfg(test)]
mod tests;

use std::collections::HashSet;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

use super::discovery::discover_steam_root_candidates;
use super::libraries::discover_steam_libraries;
use super::models::{ProtonInstall, SteamAutoPopulateFieldState, SteamLibrary};
use super::proton::types::CompatToolMappings;
use super::proton::{
    collect_compat_tool_mappings, discover_compat_tools, resolve_proton_path_from,
};
use crate::fs_util::ensure_within_workspace;
use executable::{detect_game_executable, ExecutableDetection};
use manifest_entry::{list_manifest_paths, read_manifest_entry, ManifestEntry};
use tools::is_steam_tool;

pub use types::{InstalledSteamGame, SkippedSteamApp, SteamAppSkipReason, SteamLibraryScan};

/// `StateFlags` bit Steam sets once an app is fully installed.
const STATE_FLAG_FULLY_INSTALLED: u32 = 4;

/// Discovers the Steam roots and libraries from `steam_client_install_path`
/// (falling back to the default roots) and scans them.
pub fn scan_installed_games(steam_client_install_path: impl AsRef<Path>) -> SteamLibraryScan {
    let mut diagnostics = Vec::new();
    let steam_roots =
        discover_steam_root_candidates(steam_client_install_path.as_ref(), &mut diagnostics);
    let libraries = discover_steam_libraries(&steam_roots, &mut diagnostics);

    let mut scan = scan_libraries(&steam_roots, &libraries);
    diagnostics.append(&mut scan.diagnostics);
    scan.diagnostics = diagnostics;
    scan
}

/// Scans already-discovered `libraries`; `steam_roots` supply the Proton
/// mappings and installed tools, loaded once for the whole scan.
pub fn scan_libraries(steam_roots: &[PathBuf], libraries: &[SteamLibrary]) -> SteamLibraryScan {
    let mut scan = SteamLibraryScan::default();
    let proton = ProtonCatalog {
        mappings: collect_compat_tool_mappings(steam_roots, &mut scan.diagnostics),
        installed: discover_compat_tools(steam_roots, &mut scan.diagnostics),
    };
    let mut accepted_app_ids = HashSet::new();

    for library in libraries {
        let manifest_paths = list_manifest_paths(&library.steamapps_path, &mut scan.diagnostics);
        for manifest_path in manifest_paths {
            scan_manifest(
                library,
                &manifest_path,
                &proton,
                &mut accepted_app_ids,
                &mut scan,
            );
        }
    }

    scan.games.sort_by(|left, right| {
        left.name
            .to_lowercase()
            .cmp(&right.name.to_lowercase())
            .then_with(|| {
                (left.app_id.len(), &left.app_id).cmp(&(right.app_id.len(), &right.app_id))
            })
    });
    scan
}

struct ProtonCatalog {
    mappings: CompatToolMappings,
    installed: Vec<ProtonInstall>,
}

fn scan_manifest(
    library: &SteamLibrary,
    manifest_path: &Path,
    proton: &ProtonCatalog,
    accepted_app_ids: &mut HashSet<String>,
    scan: &mut SteamLibraryScan,
) {
    let file_name = manifest_path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();

    let entry = match read_manifest_entry(manifest_path) {
        Ok(entry) => entry,
        Err(rejection) => {
            scan.diagnostics
                .push(format!("Skipped manifest {file_name}: {}", rejection.kind));
            skip(
                scan,
                rejection.app_id.unwrap_or_default(),
                rejection.name.unwrap_or(file_name),
                SteamAppSkipReason::InvalidManifest,
            );
            return;
        }
    };

    if is_steam_tool(&entry.app_id, &entry.name) {
        return skip_entry(scan, entry, SteamAppSkipReason::Tool);
    }
    if entry.state_flags.unwrap_or(0) & STATE_FLAG_FULLY_INSTALLED == 0 {
        return skip_entry(scan, entry, SteamAppSkipReason::NotFullyInstalled);
    }
    if accepted_app_ids.contains(&entry.app_id) {
        return skip_entry(scan, entry, SteamAppSkipReason::Duplicate);
    }

    let Some(install_dir) = resolve_install_dir(&library.steamapps_path, &entry.install_dir_name)
    else {
        scan.diagnostics.push(format!(
            "Skipped manifest {file_name}: the install directory is missing or outside the library"
        ));
        return skip_entry(scan, entry, SteamAppSkipReason::InvalidManifest);
    };

    let executable_path =
        match detect_game_executable(&install_dir, &entry.name, &entry.install_dir_name) {
            ExecutableDetection::NoWindowsExecutable => {
                return skip_entry(scan, entry, SteamAppSkipReason::NativeLinux);
            }
            ExecutableDetection::Detected(path) => Some(path),
            ExecutableDetection::Ambiguous => None,
        };

    accepted_app_ids.insert(entry.app_id.clone());
    scan.games.push(InstalledSteamGame {
        compatdata_path: library
            .steamapps_path
            .join("compatdata")
            .join(&entry.app_id),
        proton_path: resolve_proton(&entry.app_id, proton),
        executable_path,
        install_dir,
        library_path: library.path.clone(),
        name: entry.name,
        app_id: entry.app_id,
    });
}

/// Canonical install directory, only when it is a directory that is the direct
/// child of the canonical `steamapps/common` named `install_dir_name` (so
/// `Game -> .` or `Game -> ../common/Other` is rejected).
fn resolve_install_dir(steamapps_path: &Path, install_dir_name: &str) -> Option<PathBuf> {
    let common = steamapps_path.join("common");
    let canonical_common = fs::canonicalize(&common).ok()?;
    let canonical = ensure_within_workspace(&common, &common.join(install_dir_name)).ok()?;
    let is_direct_child = canonical.parent() == Some(canonical_common.as_path())
        && canonical.file_name() == Some(OsStr::new(install_dir_name));
    (canonical.is_dir() && is_direct_child).then_some(canonical)
}

fn resolve_proton(app_id: &str, proton: &ProtonCatalog) -> Option<PathBuf> {
    // Per-app resolution detail is not useful scan output; discard it.
    let mut scratch = Vec::new();
    let resolution =
        resolve_proton_path_from(app_id, &proton.mappings, &proton.installed, &mut scratch);
    (resolution.state == SteamAutoPopulateFieldState::Found).then_some(resolution.proton_path)
}

fn skip_entry(scan: &mut SteamLibraryScan, entry: ManifestEntry, reason: SteamAppSkipReason) {
    skip(scan, entry.app_id, entry.name, reason);
}

fn skip(scan: &mut SteamLibraryScan, app_id: String, name: String, reason: SteamAppSkipReason) {
    scan.skipped.push(SkippedSteamApp {
        app_id,
        name,
        reason,
    });
}

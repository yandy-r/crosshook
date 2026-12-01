//! Hardened reading of `appmanifest_<id>.acf` files for the library scan.
//!
//! Manifests live in user-writable library directories, so every entry is
//! treated as untrusted: only regular files are opened (never through a
//! symlink, never a FIFO), the read is size-bounded, and errors carry fixed
//! texts without any file content.

use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Component, Path, PathBuf};

use crate::steam::app_id::validate_steam_app_id;
use crate::steam::vdf::{parse_vdf, VdfNode};

/// Largest manifest the scan reads; real manifests are a few KiB.
pub(super) const MAX_MANIFEST_BYTES: u64 = 256 * 1024;

/// Most manifests listed per library; a library holds a few hundred at most.
pub(super) const MAX_MANIFESTS_PER_LIBRARY: usize = 10_000;
/// Longest manifest name kept, in characters.
const MAX_NAME_CHARS: usize = 256;

const MANIFEST_PREFIX: &str = "appmanifest_";
const MANIFEST_SUFFIX: &str = ".acf";

/// The fields of an app manifest the scan needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ManifestEntry {
    pub(super) app_id: String,
    pub(super) name: String,
    pub(super) install_dir_name: String,
    pub(super) state_flags: Option<u32>,
}

/// Why a manifest was rejected. Display texts are fixed and path-free.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ManifestErrorKind {
    Unreadable,
    TooLarge,
    Malformed,
    InvalidAppId,
    AppIdMismatch,
    InvalidInstallDir,
}

impl fmt::Display for ManifestErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Unreadable => "the manifest could not be read",
            Self::TooLarge => "the manifest is larger than the size limit",
            Self::Malformed => "the manifest is not valid VDF",
            Self::InvalidAppId => "the manifest has a missing or invalid App ID",
            Self::AppIdMismatch => "the manifest App ID does not match its file name",
            Self::InvalidInstallDir => {
                "the manifest install directory is not a plain directory name"
            }
        })
    }
}

/// A rejected manifest plus whatever identity was read before the rejection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ManifestRejection {
    pub(super) kind: ManifestErrorKind,
    /// The validated App ID, when the manifest got that far.
    pub(super) app_id: Option<String>,
    /// The sanitized manifest name, when the manifest got that far.
    pub(super) name: Option<String>,
}

impl ManifestRejection {
    fn new(kind: ManifestErrorKind) -> Self {
        Self {
            kind,
            app_id: None,
            name: None,
        }
    }
}

/// Lists `appmanifest_*.acf` regular files in `steamapps_path`, sorted.
///
/// Symlinks, FIFOs, directories and other non-regular entries are skipped. At
/// most [`MAX_MANIFESTS_PER_LIBRARY`] are returned; hitting the cap adds one
/// diagnostic.
pub(super) fn list_manifest_paths(
    steamapps_path: &Path,
    diagnostics: &mut Vec<String>,
) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(steamapps_path) else {
        diagnostics.push(format!(
            "Unable to enumerate manifests in {}",
            steamapps_path.display()
        ));
        return Vec::new();
    };

    let mut paths = Vec::new();
    for entry in entries.flatten() {
        let file_name = entry.file_name();
        let Some(file_name) = file_name.to_str() else {
            continue;
        };
        if !(file_name.starts_with(MANIFEST_PREFIX) && file_name.ends_with(MANIFEST_SUFFIX)) {
            continue;
        }
        // `DirEntry::file_type` does not follow symlinks.
        if !entry.file_type().is_ok_and(|file_type| file_type.is_file()) {
            continue;
        }
        if paths.len() >= MAX_MANIFESTS_PER_LIBRARY {
            diagnostics.push(format!(
                "Too many manifests in {}; only the first {MAX_MANIFESTS_PER_LIBRARY} are scanned",
                steamapps_path.display()
            ));
            break;
        }
        paths.push(entry.path());
    }

    paths.sort();
    paths
}

/// Reads, size-bounds and parses one manifest into a [`ManifestEntry`].
pub(super) fn read_manifest_entry(path: &Path) -> Result<ManifestEntry, ManifestRejection> {
    let content = read_bounded(path)?;
    let root =
        parse_vdf(&content).map_err(|_| ManifestRejection::new(ManifestErrorKind::Malformed))?;
    let state = root.get_child("appstate").unwrap_or(&root);

    let name = trimmed_value(state, "name")
        .map(|name| sanitize_name(&name))
        .filter(|name| !name.is_empty());
    let reject = |kind, app_id: Option<&str>| ManifestRejection {
        kind,
        app_id: app_id.map(str::to_string),
        name: name.clone(),
    };

    let app_id = trimmed_value(state, "appid").unwrap_or_default();
    if app_id.is_empty() || validate_steam_app_id(&app_id).is_err() {
        return Err(reject(ManifestErrorKind::InvalidAppId, None));
    }
    if file_name_app_id(path) != Some(app_id.as_str()) {
        return Err(reject(ManifestErrorKind::AppIdMismatch, Some(&app_id)));
    }

    let install_dir_name = trimmed_value(state, "installdir").unwrap_or_default();
    if !is_single_normal_component(&install_dir_name) {
        return Err(reject(ManifestErrorKind::InvalidInstallDir, Some(&app_id)));
    }

    let state_flags = trimmed_value(state, "stateflags").and_then(|value| value.parse().ok());
    Ok(ManifestEntry {
        name: name.unwrap_or_else(|| install_dir_name.clone()),
        app_id,
        install_dir_name,
        state_flags,
    })
}

fn read_bounded(path: &Path) -> Result<String, ManifestRejection> {
    let unreadable = || ManifestRejection::new(ManifestErrorKind::Unreadable);

    // O_NOFOLLOW refuses a symlink swapped in after listing; O_NONBLOCK keeps
    // a FIFO swapped in after listing from blocking the open.
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(nix::libc::O_NOFOLLOW | nix::libc::O_NONBLOCK)
        .open(path)
        .map_err(|_| unreadable())?;
    if !file.metadata().is_ok_and(|metadata| metadata.is_file()) {
        return Err(unreadable());
    }

    let mut bytes = Vec::new();
    file.take(MAX_MANIFEST_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| unreadable())?;
    if bytes.len() as u64 > MAX_MANIFEST_BYTES {
        return Err(ManifestRejection::new(ManifestErrorKind::TooLarge));
    }

    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn trimmed_value(node: &VdfNode, key: &str) -> Option<String> {
    node.get_child(key)
        .and_then(|child| child.value.as_deref())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

/// Drops control characters, collapses whitespace runs to one space and caps
/// the length so a manifest name is safe to display.
fn sanitize_name(name: &str) -> String {
    let spaced: String = name
        .chars()
        .filter_map(|character| {
            if character.is_whitespace() {
                Some(' ')
            } else if character.is_control() {
                None
            } else {
                Some(character)
            }
        })
        .collect();
    let collapsed = spaced.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed
        .chars()
        .take(MAX_NAME_CHARS)
        .collect::<String>()
        .trim_end()
        .to_string()
}

fn file_name_app_id(path: &Path) -> Option<&str> {
    path.file_name()?
        .to_str()?
        .strip_prefix(MANIFEST_PREFIX)?
        .strip_suffix(MANIFEST_SUFFIX)
}

fn is_single_normal_component(install_dir_name: &str) -> bool {
    let mut components = Path::new(install_dir_name).components();
    matches!(
        (components.next(), components.next()),
        (Some(Component::Normal(_)), None)
    )
}

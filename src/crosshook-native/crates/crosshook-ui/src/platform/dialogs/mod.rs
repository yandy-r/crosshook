//! File dialogs through xdg-desktop-portal (M1-22): the request and outcome
//! types views use, the [`FileDialogs`] seam, the lexical check of a typed
//! path, and ([`fallback`]) the flow that shows the typed-path fallback when
//! the portal is missing.
//!
//! The portal call, host-path resolution and recent-files update run in
//! `bridge::dialogs` (the only module that reaches `crosshook-app` or
//! `crosshook-core`). Nothing here links gtk3/glib or `rfd`: the FileChooser
//! portal is the only native dialog (GitHub #26).
//!
//! Picks resolve to host paths for display, host tools and persistence.
//! In-process exchange I/O can also use the document path granted by the
//! picker. Typed paths use the resolved host path.
//!
//! Requests and outcomes are runtime-only; only the recent-files lists
//! (`recent.toml`, unchanged format) persist.

pub mod fallback;

use std::path::{Path, PathBuf};

use crosshook_view_model::file_dialog::TypedPath;
use gpui::App;

use crate::bridge::LocalFuture;
pub use crate::bridge::PickedFile;

pub use fallback::{choose, choose_with_access};

const IMAGE_MIME_TYPES: &[&str] = &["image/png", "image/jpeg", "image/webp"];

/// Longest typed path accepted, in bytes (Linux `PATH_MAX`).
pub const MAX_TYPED_PATH_LEN: usize = 4096;

/// What the dialog picks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DialogKind {
    /// One existing file, or several with `multiple`.
    OpenFile {
        /// Whether several files may be picked.
        multiple: bool,
    },
    /// One existing directory.
    OpenDirectory,
    /// A file to write, existing or not.
    SaveFile {
        /// File name proposed in the dialog.
        suggested_name: Option<String>,
    },
}

/// A named group of file extensions, shown as a filter in the dialog, with
/// optional MIME types offered alongside them.
///
/// The portal receives both the case-insensitive globs and the MIME types
/// ([`FileFilter::globs`], `bridge::portals`); a typed path is still checked by
/// extension only ([`FileFilter::matches`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileFilter {
    /// The filter's label, for example `Windows executables`.
    pub label: String,
    /// Extensions without the dot, lowercase, for example `exe`.
    pub extensions: Vec<String>,
    /// MIME types such as `image/png`, trimmed, in the order given.
    pub mime_types: Vec<String>,
}

impl FileFilter {
    /// A filter named `label` for `extensions` (a leading dot is dropped,
    /// letters are lowercased), without MIME types.
    pub fn new(label: impl Into<String>, extensions: &[&str]) -> Self {
        Self {
            label: label.into(),
            extensions: extensions
                .iter()
                .map(|ext| ext.trim_start_matches('.').to_ascii_lowercase())
                .filter(|ext| !ext.is_empty())
                .collect(),
            mime_types: Vec::new(),
        }
    }

    /// A filter for the image kinds core accepts as art: `png`, `jpg`, `jpeg`
    /// and `webp` files, with the `image/png`, `image/jpeg` and `image/webp`
    /// MIME types for the portal.
    pub fn images(label: impl Into<String>) -> Self {
        Self::new(label, &["png", "jpg", "jpeg", "webp"]).with_image_mimes()
    }

    /// Adds the image MIME types core accepts, preserving custom extensions.
    pub fn with_image_mimes(self) -> Self {
        self.with_mime_types(IMAGE_MIME_TYPES)
    }

    /// Sets the filter's MIME types (trimmed; blank entries dropped), offered
    /// to the portal alongside the extension globs.
    pub fn with_mime_types(mut self, mime_types: &[&str]) -> Self {
        self.mime_types = mime_types
            .iter()
            .map(|mime| mime.trim())
            .filter(|mime| !mime.is_empty())
            .map(str::to_owned)
            .collect();
        self
    }

    /// Case-insensitive glob patterns for the portal: `exe` → `*.[eE][xX][eE]`.
    pub fn globs(&self) -> Vec<String> {
        self.extensions
            .iter()
            .map(|ext| {
                let mut glob = String::from("*.");
                for c in ext.chars() {
                    if c.is_ascii_alphabetic() {
                        glob.push('[');
                        glob.push(c.to_ascii_lowercase());
                        glob.push(c.to_ascii_uppercase());
                        glob.push(']');
                    } else {
                        glob.push(c);
                    }
                }
                glob
            })
            .collect()
    }

    /// Whether `path`'s extension is one of this filter's.
    pub fn matches(&self, path: &Path) -> bool {
        path.extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| {
                self.extensions
                    .iter()
                    .any(|allowed| allowed.eq_ignore_ascii_case(ext))
            })
    }
}

/// Which recent-files list a successful pick is remembered in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecentList {
    /// Game executables.
    Game,
    /// Trainer executables.
    Trainer,
    /// Injected DLLs.
    Dll,
}

/// One file dialog: what to pick, how to filter it, and where to start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileDialogRequest {
    /// The dialog title, also the fallback dialog's heading.
    pub title: String,
    /// What is picked.
    pub kind: DialogKind,
    /// Filters offered by the dialog; a typed path must match one of them.
    pub filters: Vec<FileFilter>,
    /// The folder the dialog opens in.
    pub start_dir: Option<PathBuf>,
    /// The recent-files list a pick is added to, if any.
    pub recent: Option<RecentList>,
}

impl FileDialogRequest {
    fn new(title: impl Into<String>, kind: DialogKind) -> Self {
        Self {
            title: title.into(),
            kind,
            filters: Vec::new(),
            start_dir: None,
            recent: None,
        }
    }

    /// Picks one existing file.
    pub fn open_file(title: impl Into<String>) -> Self {
        Self::new(title, DialogKind::OpenFile { multiple: false })
    }

    /// Picks one or more existing files.
    pub fn open_files(title: impl Into<String>) -> Self {
        Self::new(title, DialogKind::OpenFile { multiple: true })
    }

    /// Picks one existing directory.
    pub fn open_directory(title: impl Into<String>) -> Self {
        Self::new(title, DialogKind::OpenDirectory)
    }

    /// Picks a file to write, proposing `suggested_name`.
    pub fn save_file(title: impl Into<String>, suggested_name: Option<&str>) -> Self {
        Self::new(
            title,
            DialogKind::SaveFile {
                suggested_name: suggested_name.map(str::to_owned),
            },
        )
    }

    /// Adds a filter.
    pub fn filter(mut self, filter: FileFilter) -> Self {
        self.filters.push(filter);
        self
    }

    /// Opens the dialog in `dir`.
    pub fn start_in(mut self, dir: impl Into<PathBuf>) -> Self {
        self.start_dir = Some(dir.into());
        self
    }

    /// Adds every successful pick to the `list` recent-files list.
    pub fn remember_in(mut self, list: RecentList) -> Self {
        self.recent = Some(list);
        self
    }
}

/// Why the portal could not show a dialog. Either way the typed-path
/// fallback is offered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortalProblem {
    /// No xdg-desktop-portal, or no FileChooser in its backend.
    Missing,
    /// The portal answered with an error.
    Failed,
}

/// The result of [`FileDialogs::pick`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PickOutcome {
    /// Picked files or directory, in dialog order.
    Picked(Vec<PickedFile>),
    /// The user closed the dialog.
    Cancelled,
    /// The portal could not show the dialog; offer the typed-path fallback.
    PortalUnavailable(PortalProblem),
    /// The pick could not be turned into a host path (Flatpak document
    /// portal); nothing was returned.
    Unresolved,
}

/// Why a typed path was refused. Messages are fixed and never echo the path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypedPathError {
    /// Nothing was typed.
    Empty,
    /// Longer than [`MAX_TYPED_PATH_LEN`].
    TooLong,
    /// Control characters (NUL, newline, …).
    UnexpectedCharacters,
    /// Not an absolute path.
    NotAbsolute,
    /// Holds `.` or `..` components or repeated slashes.
    NotCanonical,
    /// The extension matches none of the request's filters.
    WrongType,
    /// The file or directory does not exist on the host.
    NotFound,
    /// The folder to save into does not exist on the host.
    FolderNotFound,
    /// An existing save entry is a symlink or another non-regular file.
    InvalidSaveTarget,
    /// The save entry could not be inspected.
    InspectionFailed,
    /// A Flatpak document-portal path that could not be mapped to the host.
    Unresolved,
}

impl TypedPathError {
    /// Fixed, path-free text for the field's error line.
    pub fn message(self) -> &'static str {
        match self {
            Self::Empty => "Enter a path.",
            Self::TooLong => "That path is too long.",
            Self::UnexpectedCharacters => "The path contains characters that are not allowed.",
            Self::NotAbsolute => "Enter a full path starting with /.",
            Self::NotCanonical => "Enter the path without `.`, `..` or repeated slashes.",
            Self::WrongType => "That file type is not supported here.",
            Self::NotFound => "Nothing exists at that path.",
            Self::FolderNotFound => "The folder to save into does not exist.",
            Self::InvalidSaveTarget => {
                "Choose a regular file or a new path. Symbolic links cannot be replaced."
            }
            Self::InspectionFailed => "Could not check the file at that path.",
            Self::Unresolved => "That path could not be resolved to a host path.",
        }
    }
}

/// The lexical check of a typed path, before the bridge resolves it to a
/// host path and checks that it exists. Returns the trimmed path.
///
/// Rules: trimmed non-empty, at most [`MAX_TYPED_PATH_LEN`] bytes, no
/// control characters, absolute, canonical ([`is_canonical_absolute`]), and
/// (files only) an extension matching one
/// of the request's filters when it has any.
pub fn check_typed_path<'a>(
    request: &FileDialogRequest,
    input: &'a str,
) -> Result<&'a str, TypedPathError> {
    let path = input.trim();
    if path.is_empty() {
        return Err(TypedPathError::Empty);
    }
    if path.len() > MAX_TYPED_PATH_LEN {
        return Err(TypedPathError::TooLong);
    }
    if path.chars().any(char::is_control) {
        return Err(TypedPathError::UnexpectedCharacters);
    }
    if !path.starts_with('/') {
        return Err(TypedPathError::NotAbsolute);
    }
    if !is_canonical_absolute(path) {
        return Err(TypedPathError::NotCanonical);
    }
    let is_file = !matches!(request.kind, DialogKind::OpenDirectory);
    if is_file
        && !request.filters.is_empty()
        && !request.filters.iter().any(|f| f.matches(Path::new(path)))
    {
        return Err(TypedPathError::WrongType);
    }
    Ok(path)
}

/// Whether `path` is absolute and lexically canonical: no `.` or `..`
/// component, no repeated slash, no trailing slash (other than `/` itself).
///
/// Host-path resolution classifies Flatpak document-portal and `/run/host`
/// paths by their leading components, so a path such as
/// `/home/../run/user/1000/doc/…` or `//run/user/1000/doc/…` must never reach
/// it; typed and picked paths are refused unless canonical.
pub fn is_canonical_absolute(path: &str) -> bool {
    if path == "/" {
        return true;
    }
    match path.strip_prefix('/') {
        Some(rest) => rest
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != ".."),
        None => false,
    }
}

/// The file-dialog backend views use: the portal through the bridge in the
/// app (`bridge::PortalDialogs`), a fake in tests.
pub trait FileDialogs: 'static {
    /// Shows the portal dialog for `request`, modal to the focused window
    /// (`cx` reads it; with none the dialog has no parent).
    fn pick(&self, request: FileDialogRequest, cx: &mut App) -> LocalFuture<PickOutcome>;
    /// Checks a path typed into the fallback, resolves it to a host path and
    /// checks it exists.
    fn resolve_typed(
        &self,
        request: FileDialogRequest,
        input: String,
    ) -> LocalFuture<Result<TypedPath, TypedPathError>>;
    /// Adds accepted `paths` to the `list` recent-files list, in the
    /// background. [`choose`] calls it only once the paths are handed to the
    /// caller, so a cancelled flow never updates `recent.toml`.
    fn remember(&self, list: RecentList, paths: Vec<PathBuf>);
}

#[cfg(test)]
mod tests;

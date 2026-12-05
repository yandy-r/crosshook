//! Tap-workspace containment for community manifest reads.
//!
//! Every read opens the manifest beneath a held directory handle of the tap
//! workspace ([`PinnedRoot`]), so a directory swapped after the path check
//! cannot redirect the open outside the workspace.

use std::fs::File;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use crosshook_core::community::CommunityTapWorkspace;
use crosshook_core::fs_util::{ContainedFile, PinnedRoot, WorkspacePathError};

use crate::{AppError, AppErrorKind};

/// A manifest read from inside a subscribed tap workspace.
pub(super) struct TapManifest {
    /// Canonical path of the manifest that was read.
    pub(super) path: PathBuf,
    /// The manifest text, read through the pinned handle.
    pub(super) contents: String,
}

/// Opens `path` beneath the first tap workspace that contains it.
pub(super) fn open_in_taps(
    workspaces: &[CommunityTapWorkspace],
    path: &Path,
) -> Result<ContainedFile, AppError> {
    if path.components().any(|part| part == Component::ParentDir) {
        return Err(outside_workspace());
    }
    let mut missing = false;
    let mut resolution_failed = false;
    for workspace in workspaces {
        let opened = PinnedRoot::open(&workspace.local_path).and_then(|root| root.open_file(path));
        match opened {
            Ok(contained) => return Ok(contained),
            Err(WorkspacePathError::NotFound) => missing = true,
            Err(WorkspacePathError::Io { .. }) => resolution_failed = true,
            Err(
                WorkspacePathError::InvalidRoot
                | WorkspacePathError::Traversal
                | WorkspacePathError::OutsideWorkspace,
            ) => {}
        }
    }
    if missing {
        Err(AppError::new(
            AppErrorKind::NotFound,
            "community profile path was not found",
        ))
    } else if resolution_failed {
        Err(AppError::new(
            AppErrorKind::Io,
            "failed to resolve community profile path",
        ))
    } else {
        Err(outside_workspace())
    }
}

/// Opens `path` inside a tap workspace, requires a regular `.json` file and
/// reads it through the opened handle.
pub(super) fn read_tap_manifest(
    workspaces: &[CommunityTapWorkspace],
    path: &Path,
) -> Result<TapManifest, AppError> {
    read_contained_manifest(open_in_taps(workspaces, path)?)
}

/// Requires a regular `.json` file and reads it through the opened handle.
pub(super) fn read_contained_manifest(contained: ContainedFile) -> Result<TapManifest, AppError> {
    let ContainedFile { path, file } = contained;
    require_regular_json(&path, Some(&file))?;
    Ok(TapManifest {
        contents: read_text(file)?,
        path,
    })
}

fn read_text(mut file: File) -> Result<String, AppError> {
    let mut contents = String::new();
    file.read_to_string(&mut contents)
        .map_err(|_| AppError::new(AppErrorKind::Io, "failed to read community profile JSON"))?;
    Ok(contents)
}

fn outside_workspace() -> AppError {
    AppError::validation(
        "path",
        "community profile path is not inside a known tap workspace",
    )
}

/// Requires a regular file named `*.json`. With `file`, the type comes from
/// the opened handle (`fstat`), never from a second lookup of `path`.
pub(super) fn require_regular_json(path: &Path, file: Option<&File>) -> Result<(), AppError> {
    let is_file = match file {
        Some(file) => file.metadata().is_ok_and(|meta| meta.is_file()),
        None => path.is_file(),
    };
    if !is_file {
        return Err(AppError::validation(
            "path",
            "community profile path is not a regular file",
        ));
    }
    if !path
        .extension()
        .and_then(|value| value.to_str())
        .is_some_and(|value| value.eq_ignore_ascii_case("json"))
    {
        return Err(AppError::validation(
            "path",
            "community profile path must point to a .json file",
        ));
    }
    Ok(())
}

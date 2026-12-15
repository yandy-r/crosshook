//! Private default directory for diagnostic bundles.
//!
//! A bundle exported without a user-chosen location lands in
//! `$XDG_STATE_HOME/crosshook/diagnostics` (per app under Flatpak), a `0700`
//! directory owned by the current user, never in the shared `/tmp`. The state
//! directory (not the runtime one) keeps the bundle across logout so it can
//! still be attached to a bug report later.

use super::location::{CandidateRoot, LogDirCandidate, RuntimeDirInputs};
use super::{open_private_dir, PrivateDir, RuntimeDirError, NATIVE_SUBDIR};

/// Subdirectory under `$XDG_STATE_HOME/crosshook` that holds default bundles.
pub const DIAGNOSTICS_SUBDIR: &str = "diagnostics";

/// Opens (creating missing components) the private diagnostics directory.
///
/// [`RuntimeDirError::NoUsableDir`] when the state directory is unknown, not
/// absolute, or not a usable directory of the current user.
pub fn diagnostics_dir() -> Result<PrivateDir, RuntimeDirError> {
    let candidate = diagnostics_dir_candidate(&RuntimeDirInputs::detect())
        .ok_or(RuntimeDirError::NoUsableDir)?;
    open_private_dir(&candidate)
}

/// The diagnostics directory for `inputs`, or `None` without an absolute
/// state directory.
pub(crate) fn diagnostics_dir_candidate(inputs: &RuntimeDirInputs) -> Option<LogDirCandidate> {
    let state = inputs
        .state_dir
        .as_ref()
        .filter(|path| path.is_absolute())?;
    Some(LogDirCandidate {
        root: state.clone(),
        relative: vec![NATIVE_SUBDIR, DIAGNOSTICS_SUBDIR],
        kind: CandidateRoot::State,
    })
}

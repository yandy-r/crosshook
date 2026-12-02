//! Which data tree the CLI reads inside the Flatpak sandbox.
//!
//! The GUI decides this in `crosshook_app::bootstrap::pre_runtime` (ADR-0004).
//! The CLI does not run that bootstrap (it must not take the instance lock,
//! so it can run beside the GUI), so it repeats the two Flatpak steps that
//! decide where data lives, in the same order:
//!
//! - Host-XDG shared mode (`CROSSHOOK_FLATPAK_HOST_XDG=1`): point the XDG
//!   variables at the host tree, as the GUI does, or the CLI would read and
//!   write a different profile and metadata tree than the GUI.
//! - Per-app isolation (the default): run the idempotent first-run import of
//!   host data. Without it, a CLI write before the GUI's first start would
//!   populate the sandbox tree and make the GUI skip its import for good.
//!
//! The import stages each copy and renames it into place, so a destination
//! is never left half-written; when the GUI runs its own import at the same
//! moment, one of the two logs an error and the other completes. Import
//! failures are reported on stderr and never stop the command, like the GUI.

/// How the CLI resolves its data directories.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DataMode {
    /// Not under Flatpak: XDG as set.
    Native,
    /// Flatpak per-app isolation: sandbox XDG, after the first-run import.
    Isolated,
    /// Flatpak host-XDG shared mode: point XDG at the host tree.
    HostXdg,
}

fn data_mode(is_flatpak: bool, host_xdg_opt_in: bool) -> DataMode {
    match (is_flatpak, host_xdg_opt_in) {
        (false, _) => DataMode::Native,
        (true, false) => DataMode::Isolated,
        (true, true) => DataMode::HostXdg,
    }
}

/// Applies the GUI's Flatpak data-directory choice to this process.
///
/// Call first thing in `main`, before the Tokio runtime or any other thread
/// starts and before anything reads an XDG variable.
pub fn apply_flatpak_data_mode() {
    let mode = data_mode(
        crosshook_core::platform::is_flatpak(),
        crosshook_core::flatpak_migration::is_host_xdg_opt_in(),
    );
    match mode {
        DataMode::Native => {}
        DataMode::HostXdg => {
            // SAFETY: called from `main` before the Tokio runtime is built, so
            // CrossHook has started no other thread and nothing has read the
            // XDG variables yet.
            unsafe { crosshook_core::platform::override_xdg_for_flatpak_host_access() }
        }
        DataMode::Isolated => {
            if let Err(error) = crosshook_core::flatpak_migration::run() {
                eprintln!("CrossHook: flatpak first-run import failed: {error}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flatpak_mode_follows_the_gui_gate() {
        assert_eq!(data_mode(false, false), DataMode::Native);
        assert_eq!(data_mode(false, true), DataMode::Native);
        assert_eq!(data_mode(true, false), DataMode::Isolated);
        assert_eq!(data_mode(true, true), DataMode::HostXdg);
    }
}

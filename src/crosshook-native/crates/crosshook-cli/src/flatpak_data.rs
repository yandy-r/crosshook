//! Which data tree the CLI reads inside the Flatpak sandbox.
//!
//! The GUI decides this in `crosshook_app::bootstrap::pre_runtime` (ADR-0004).
//! The CLI does not run that bootstrap (it must not take the instance lock,
//! so it can run beside the GUI), so it repeats the one decision that changes
//! where data lives: in the opt-in host-XDG shared mode
//! (`CROSSHOOK_FLATPAK_HOST_XDG=1`) the GUI points the XDG variables at the
//! host tree, and the CLI must do the same or it would read and write a
//! different profile and metadata tree than the GUI. In the default per-app
//! isolation mode both use the sandbox XDG variables as Flatpak sets them, so
//! nothing changes. The CLI never runs the first-run import; the GUI does.

/// How the CLI resolves its data directories.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DataMode {
    /// Not under Flatpak, or Flatpak per-app isolation: XDG as set.
    AsIs,
    /// Flatpak host-XDG shared mode: point XDG at the host tree.
    HostXdg,
}

fn data_mode(is_flatpak: bool, host_xdg_opt_in: bool) -> DataMode {
    if is_flatpak && host_xdg_opt_in {
        DataMode::HostXdg
    } else {
        DataMode::AsIs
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
    if mode == DataMode::HostXdg {
        // SAFETY: called from `main` before the Tokio runtime is built, so no
        // other thread exists yet and nothing has read the XDG variables.
        unsafe { crosshook_core::platform::override_xdg_for_flatpak_host_access() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_xdg_override_needs_flatpak_and_the_opt_in() {
        assert_eq!(data_mode(true, true), DataMode::HostXdg);
        assert_eq!(data_mode(true, false), DataMode::AsIs);
        assert_eq!(data_mode(false, true), DataMode::AsIs);
        assert_eq!(data_mode(false, false), DataMode::AsIs);
    }
}

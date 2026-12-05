//! How launcher export reads the global umu preference, and what a settings
//! load failure does on each path (YAN-1679).
//!
//! The global preference only fills in for a profile without its own
//! `runtime.umu_preference`. One rule decides each path:
//!
//! - **Read-only paths fall back.** `check_for_profile`, the stale flags of
//!   `list`, and the export panel's load (`profile_launcher`) use
//!   [`UmuPreference::Auto`] and log a `warn!` with the redacted error. A
//!   wrong default there can at worst mislabel a launcher as stale; nothing
//!   is written.
//! - **Paths whose output is written fail.** `reexport_by_slug` (its slug
//!   match included) and the panel's export and preview
//!   (`profile_launcher_for_export`; a preview can be saved to a file) return
//!   the settings error and write nothing: falling back would write a
//!   launcher with an umu mode the user never chose. Data integrity wins over
//!   availability; the user fixes the settings file and retries.

use crosshook_core::settings::{SettingsStore, UmuPreference};

use crate::AppError;

/// The global umu preference for a read-only path: `Auto` with a warning
/// when the settings cannot be loaded. `context` names the path in the log.
pub(super) fn umu_preference_or_auto(
    settings: &SettingsStore,
    context: &'static str,
) -> UmuPreference {
    settings
        .load()
        .map(|settings| settings.umu_preference)
        .unwrap_or_else(|error| {
            tracing::warn!(
                error = error.redacted_summary(),
                context,
                "failed to load settings for launcher export; using the Auto umu preference"
            );
            UmuPreference::Auto
        })
}

/// The global umu preference for a path that writes a launcher: a settings
/// load failure is returned (`Validation { field: "settings" }` for a parse
/// error, `Io` otherwise).
pub(super) fn umu_preference_for_write(
    settings: &SettingsStore,
) -> Result<UmuPreference, AppError> {
    Ok(settings.load()?.umu_preference)
}

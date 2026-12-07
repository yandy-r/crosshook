mod content;
mod names;
mod paths;
mod preview;
mod profile;
mod service;
mod types;

pub use names::{derive_launcher_name, sanitize_launcher_slug};
pub use paths::resolve_target_home_path;
pub use preview::{
    preview_desktop_entry_content, preview_trainer_script, preview_trainer_script_content,
    TrainerScriptPreview,
};
pub use profile::{build_profile_request, export_method};
pub use service::export_launchers;
pub use types::{
    validate, SteamExternalLauncherExportError, SteamExternalLauncherExportRequest,
    SteamExternalLauncherExportResult, SteamExternalLauncherExportValidationError,
};

#[cfg(test)]
pub(crate) use content::build_desktop_entry_content;
pub(crate) use content::build_trainer_script_content;
pub(crate) use names::{resolve_display_name, strip_trainer_suffix};
pub(crate) use paths::combine_host_unix_path;

#[cfg(test)]
mod tests;

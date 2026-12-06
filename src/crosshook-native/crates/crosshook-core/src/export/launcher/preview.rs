use super::content::{build_desktop_entry_content, build_trainer_script_content};
use super::service::validated_launcher_paths;
use super::types::{SteamExternalLauncherExportError, SteamExternalLauncherExportRequest};

/// A generated launcher script and its placement guidance.
pub struct TrainerScriptPreview {
    /// The executable bytes, starting with the shebang.
    pub body: String,
    placement: String,
}

impl TrainerScriptPreview {
    /// Combines the placement guidance and body for display and clipboard copy.
    pub fn with_placement(&self) -> String {
        format!("{}\n\n{}", self.placement, self.body)
    }
}

/// Generates the trainer launcher script content with placement comment headers,
/// suitable for clipboard copy. Does NOT write to disk.
pub fn preview_trainer_script_content(
    request: &SteamExternalLauncherExportRequest,
) -> Result<String, SteamExternalLauncherExportError> {
    Ok(preview_trainer_script(request)?.with_placement())
}

/// Generates both parts of a trainer script preview without writing to disk.
pub fn preview_trainer_script(
    request: &SteamExternalLauncherExportRequest,
) -> Result<TrainerScriptPreview, SteamExternalLauncherExportError> {
    let resolved = validated_launcher_paths(request)?;
    let body = build_trainer_script_content(request, &resolved.display_name);
    let placement = format!(
        "# Save this file to: {0}\n# Make executable: chmod +x {0}",
        resolved.script_path
    );
    Ok(TrainerScriptPreview { body, placement })
}

/// Generates the desktop entry content with placement comment headers,
/// suitable for clipboard copy. Does NOT write to disk.
pub fn preview_desktop_entry_content(
    request: &SteamExternalLauncherExportRequest,
) -> Result<String, SteamExternalLauncherExportError> {
    let resolved = validated_launcher_paths(request)?;
    let body = build_desktop_entry_content(
        &resolved.display_name,
        &resolved.launcher_slug,
        &resolved.script_path,
        &request.launcher_icon_path,
    );
    Ok(format!(
        "# Save this file to: {}\n\
         # Permissions: 644 (not executable)\n\
         \n\
         {body}",
        resolved.desktop_entry_path
    ))
}

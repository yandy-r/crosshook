//! New-profile creation defaults and custom-art auto-import for full saves

use crosshook_core::game_images::{
    import_custom_art, import_custom_cover_art, is_auto_import_source_allowed,
    is_in_managed_media_dir, GameImageType,
};
use crosshook_core::metadata::MetadataStore;
use crosshook_core::profile::{
    apply_profile_creation_defaults_from_settings, bundled_optimization_preset_toml_key,
    GameProfile, LaunchOptimizationsSection,
};
use crosshook_core::settings::AppSettingsData;

/// Applies settings creation defaults to a **new** profile, then the default
/// bundled optimization preset when the draft has not selected one (an
/// explicit wizard selection is never clobbered). Preset lookup is fail-soft.
pub(super) fn apply_new_profile_defaults(
    profile: &mut GameProfile,
    settings: &AppSettingsData,
    metadata: &MetadataStore,
) {
    apply_profile_creation_defaults_from_settings(profile, settings);

    let pid = settings.default_bundled_optimization_preset_id.trim();
    if pid.is_empty() || !metadata.is_available() || !profile.launch.active_preset.trim().is_empty()
    {
        return;
    }
    match metadata.get_bundled_optimization_preset(pid) {
        Ok(Some(row)) => {
            let enabled_option_ids: Vec<String> =
                serde_json::from_str(&row.option_ids_json).unwrap_or_default();
            let toml_key = bundled_optimization_preset_toml_key(pid);
            profile.launch.presets.insert(
                toml_key.clone(),
                LaunchOptimizationsSection {
                    extra: toml::Table::new(),
                    enabled_option_ids: enabled_option_ids.clone(),
                },
            );
            profile.launch.active_preset = toml_key;
            profile.launch.optimizations = LaunchOptimizationsSection {
                extra: toml::Table::new(),
                enabled_option_ids,
            };
        }
        Ok(None) => {
            tracing::debug!(
                preset_id = %pid,
                "default bundled optimization preset not found in metadata; skipping"
            );
        }
        Err(e) => {
            tracing::warn!(
                %e,
                preset_id = %pid,
                "failed to read default bundled optimization preset from metadata"
            );
        }
    }
}

/// Copies cover, portrait and background art that point outside the managed
/// media directory into it. A failed import keeps the original path.
pub(super) fn auto_import_custom_art(profile_name: &str, profile: &mut GameProfile) {
    let cover = profile.game.custom_cover_art_path.trim().to_string();
    if let Some(imported) = auto_import_one(profile_name, "cover", &cover, |source| {
        import_custom_cover_art(source)
    }) {
        profile.game.custom_cover_art_path = imported;
    }
    let portrait = profile.game.custom_portrait_art_path.trim().to_string();
    if let Some(imported) = auto_import_one(profile_name, "portrait", &portrait, |source| {
        import_custom_art(source, GameImageType::Portrait)
    }) {
        profile.game.custom_portrait_art_path = imported;
    }
    let background = profile.game.custom_background_art_path.trim().to_string();
    if let Some(imported) = auto_import_one(profile_name, "background", &background, |source| {
        import_custom_art(source, GameImageType::Background)
    }) {
        profile.game.custom_background_art_path = imported;
    }
}

/// Imports one art path into the managed media directory, or returns `None`
/// to keep the original path. Sources outside the home directory (and not
/// portal-provided) are refused with a warning: auto-import runs on save
/// without a fresh user pick, so it must not copy arbitrary readable files
/// into asset-served storage.
fn auto_import_one(
    profile_name: &str,
    label: &str,
    source: &str,
    import: impl FnOnce(&str) -> Result<String, String>,
) -> Option<String> {
    if source.is_empty() || is_in_managed_media_dir(source) {
        return None;
    }
    if !is_auto_import_source_allowed(source) {
        tracing::warn!(
            profile_name = %profile_name,
            art = label,
            "custom art source is outside the home directory; keeping original path"
        );
        return None;
    }
    match import(source) {
        Ok(imported) => Some(imported),
        Err(e) => {
            tracing::warn!(profile_name = %profile_name, art = label, %e, "failed to auto-import custom art; keeping original path");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR\x00\x00\x00\x01\x00\x00\x00\x01";

    #[test]
    fn auto_import_keeps_an_outside_home_source_unchanged() {
        // A real, valid image outside $HOME (a temp dir) must not be copied
        // into the managed media directory by a profile save.
        let tmp = tempfile::tempdir().unwrap();
        let source = tmp.path().join("cover.png");
        std::fs::write(&source, PNG).unwrap();
        let source = source.to_str().unwrap().to_string();

        let mut profile = GameProfile::default();
        profile.game.custom_cover_art_path = source.clone();
        profile.game.custom_portrait_art_path = source.clone();
        profile.game.custom_background_art_path = source.clone();

        auto_import_custom_art("test-profile", &mut profile);

        assert_eq!(profile.game.custom_cover_art_path, source);
        assert_eq!(profile.game.custom_portrait_art_path, source);
        assert_eq!(profile.game.custom_background_art_path, source);
    }
}

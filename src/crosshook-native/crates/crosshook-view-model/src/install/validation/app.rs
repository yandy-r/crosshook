//! Conversions from the backend's validation errors (`app` feature), and
//! the parity tests that pin every view-model variant to core's text, field
//! id and wire name.
//!
//! Every enum `match` is exhaustive on purpose: a new core variant must
//! fail to compile here instead of silently mapping to something else.

use crosshook_core::install::InstallGameValidationError as CoreInstall;
use crosshook_core::update::UpdateGameValidationError as CoreUpdate;

use super::{InstallValidationError, UpdateValidationError};

impl From<CoreInstall> for InstallValidationError {
    fn from(error: CoreInstall) -> Self {
        use InstallValidationError as V;
        match error {
            CoreInstall::ProfileNameRequired => V::ProfileNameRequired,
            CoreInstall::ProfileNameInvalid => V::ProfileNameInvalid,
            CoreInstall::InstallerPathRequired => V::InstallerPathRequired,
            CoreInstall::InstallerPathNotAbsolute => V::InstallerPathNotAbsolute,
            CoreInstall::InstallerPathMissing => V::InstallerPathMissing,
            CoreInstall::InstallerPathNotFile => V::InstallerPathNotFile,
            CoreInstall::InstallerPathNotWindowsExecutable => V::InstallerPathNotWindowsExecutable,
            CoreInstall::TrainerPathMissing => V::TrainerPathMissing,
            CoreInstall::TrainerPathNotFile => V::TrainerPathNotFile,
            CoreInstall::ProtonPathRequired => V::ProtonPathRequired,
            CoreInstall::ProtonPathNotAbsolute => V::ProtonPathNotAbsolute,
            CoreInstall::ProtonPathMissing => V::ProtonPathMissing,
            CoreInstall::ProtonPathNotExecutable => V::ProtonPathNotExecutable,
            CoreInstall::PrefixPathRequired => V::PrefixPathRequired,
            CoreInstall::PrefixPathNotAbsolute => V::PrefixPathNotAbsolute,
            CoreInstall::PrefixPathMissing => V::PrefixPathMissing,
            CoreInstall::PrefixPathNotDirectory => V::PrefixPathNotDirectory,
            CoreInstall::InstalledGameExecutablePathMissing => {
                V::InstalledGameExecutablePathMissing
            }
            CoreInstall::InstalledGameExecutablePathNotFile => {
                V::InstalledGameExecutablePathNotFile
            }
            CoreInstall::CustomCoverArtPathMissing => V::CustomCoverArtPathMissing,
            CoreInstall::CustomCoverArtPathNotFile => V::CustomCoverArtPathNotFile,
            CoreInstall::CustomPortraitArtPathMissing => V::CustomPortraitArtPathMissing,
            CoreInstall::CustomPortraitArtPathNotFile => V::CustomPortraitArtPathNotFile,
            CoreInstall::CustomBackgroundArtPathMissing => V::CustomBackgroundArtPathMissing,
            CoreInstall::CustomBackgroundArtPathNotFile => V::CustomBackgroundArtPathNotFile,
        }
    }
}

impl From<&CoreInstall> for InstallValidationError {
    fn from(error: &CoreInstall) -> Self {
        Self::from(error.clone())
    }
}

impl From<CoreUpdate> for UpdateValidationError {
    fn from(error: CoreUpdate) -> Self {
        use UpdateValidationError as V;
        match error {
            CoreUpdate::UpdaterPathRequired => V::UpdaterPathRequired,
            CoreUpdate::UpdaterPathNotAbsolute => V::UpdaterPathNotAbsolute,
            CoreUpdate::UpdaterPathMissing => V::UpdaterPathMissing,
            CoreUpdate::UpdaterPathNotFile => V::UpdaterPathNotFile,
            CoreUpdate::UpdaterPathNotWindowsExecutable => V::UpdaterPathNotWindowsExecutable,
            CoreUpdate::ProtonPathRequired => V::ProtonPathRequired,
            CoreUpdate::ProtonPathNotAbsolute => V::ProtonPathNotAbsolute,
            CoreUpdate::ProtonPathMissing => V::ProtonPathMissing,
            CoreUpdate::ProtonPathNotExecutable => V::ProtonPathNotExecutable,
            CoreUpdate::PrefixPathRequired => V::PrefixPathRequired,
            CoreUpdate::PrefixPathNotAbsolute => V::PrefixPathNotAbsolute,
            CoreUpdate::PrefixPathMissing => V::PrefixPathMissing,
            CoreUpdate::PrefixPathNotDirectory => V::PrefixPathNotDirectory,
        }
    }
}

impl From<&CoreUpdate> for UpdateValidationError {
    fn from(error: &CoreUpdate) -> Self {
        Self::from(error.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The backend's snake_case names, in `Core`'s declaration order.
    fn install_wire_names() -> [&'static str; 25] {
        [
            "profile_name_required",
            "profile_name_invalid",
            "installer_path_required",
            "installer_path_not_absolute",
            "installer_path_missing",
            "installer_path_not_file",
            "installer_path_not_windows_executable",
            "trainer_path_missing",
            "trainer_path_not_file",
            "proton_path_required",
            "proton_path_not_absolute",
            "proton_path_missing",
            "proton_path_not_executable",
            "prefix_path_required",
            "prefix_path_not_absolute",
            "prefix_path_missing",
            "prefix_path_not_directory",
            "installed_game_executable_path_missing",
            "installed_game_executable_path_not_file",
            "custom_cover_art_path_missing",
            "custom_cover_art_path_not_file",
            "custom_portrait_art_path_missing",
            "custom_portrait_art_path_not_file",
            "custom_background_art_path_missing",
            "custom_background_art_path_not_file",
        ]
    }

    fn update_wire_names() -> [&'static str; 13] {
        [
            "updater_path_required",
            "updater_path_not_absolute",
            "updater_path_missing",
            "updater_path_not_file",
            "updater_path_not_windows_executable",
            "proton_path_required",
            "proton_path_not_absolute",
            "proton_path_missing",
            "proton_path_not_executable",
            "prefix_path_required",
            "prefix_path_not_absolute",
            "prefix_path_missing",
            "prefix_path_not_directory",
        ]
    }

    /// The fixed texts are the backend's own: a drifted message would show
    /// the UI's wording for one path and the backend's for another. The
    /// field id must be the one the app service reports, so the structured
    /// `Validation { field }` lands on the same field as the typed variant.
    #[test]
    fn every_install_variant_mirrors_core_text_field_and_wire_name() {
        for (index, variant) in InstallValidationError::ALL.iter().copied().enumerate() {
            let name = install_wire_names()[index];
            let core: CoreInstall =
                serde_json::from_value(serde_json::json!(name)).expect("wire fixture deserializes");
            assert_eq!(
                InstallValidationError::from(core.clone()),
                variant,
                "{core:?}"
            );
            assert_eq!(InstallValidationError::from(&core), variant, "{core:?}");
            assert_eq!(variant.message(), core.message(), "{core:?}");
            assert_eq!(variant.field().id(), core_field(name), "{core:?}");
            assert_eq!(
                InstallValidationError::from_message(&core.message()),
                Some(variant),
                "{core:?}"
            );
            assert_eq!(
                serde_json::to_value(&core).expect("serializes"),
                serde_json::json!(name),
                "{core:?}"
            );
        }
    }

    #[test]
    fn every_update_variant_mirrors_core_text_field_and_wire_name() {
        for (index, variant) in UpdateValidationError::ALL.iter().copied().enumerate() {
            let name = update_wire_names()[index];
            let core: CoreUpdate =
                serde_json::from_value(serde_json::json!(name)).expect("wire fixture deserializes");
            assert_eq!(
                UpdateValidationError::from(core.clone()),
                variant,
                "{core:?}"
            );
            assert_eq!(UpdateValidationError::from(&core), variant, "{core:?}");
            assert_eq!(variant.message(), core.message(), "{core:?}");
            assert_eq!(variant.field().id(), core_field(name), "{core:?}");
            assert_eq!(
                UpdateValidationError::from_message(&core.message()),
                Some(variant),
                "{core:?}"
            );
            assert_eq!(
                serde_json::to_value(&core).expect("serializes"),
                serde_json::json!(name),
                "{core:?}"
            );
        }
    }

    /// The app services' `validation_field` / `validation_error` tables,
    /// keyed by wire name.
    fn core_field(wire: &str) -> &'static str {
        match wire {
            "profile_name_required" | "profile_name_invalid" => "profile_name",
            s if s.starts_with("installer_path") => "installer_path",
            s if s.starts_with("trainer_path") => "trainer_path",
            s if s.starts_with("proton_path") => "proton_path",
            s if s.starts_with("prefix_path") => "prefix_path",
            s if s.starts_with("installed_game_executable_path") => {
                "installed_game_executable_path"
            }
            s if s.starts_with("custom_cover_art_path") => "custom_cover_art_path",
            s if s.starts_with("custom_portrait_art_path") => "custom_portrait_art_path",
            s if s.starts_with("custom_background_art_path") => "custom_background_art_path",
            s if s.starts_with("updater_path") => "updater_path",
            other => panic!("unknown wire name {other}"),
        }
    }
}

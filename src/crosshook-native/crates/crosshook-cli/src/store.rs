use std::path::PathBuf;

use crosshook_core::profile::ProfileStore;
use crosshook_core::settings::{AppSettingsData, SettingsStore};

use crate::cli_error::CliError;

pub(crate) fn profile_store(profile_dir: Option<PathBuf>) -> Result<ProfileStore, CliError> {
    match profile_dir {
        Some(path) => Ok(ProfileStore::with_base_path(path)),
        None => {
            let settings_store = SettingsStore::try_new()
                .map_err(|e| CliError::General(format!("settings store: {e}")))?;
            let settings = settings_store
                .load()
                .map_err(|e| CliError::General(format!("settings load: {e}")))?;
            ProfileStore::try_new_with_settings_data(&settings, &settings_store.base_path)
                .map_err(|e| CliError::General(format!("failed to initialize profile store: {e}")))
        }
    }
}

/// Whether `store` is the profiles directory the settings name, which is the
/// one the metadata database describes.
pub(crate) fn is_configured_profiles_dir(
    store: &ProfileStore,
    settings: &AppSettingsData,
    settings_store: &SettingsStore,
) -> bool {
    let Ok(configured) =
        ProfileStore::try_new_with_settings_data(settings, &settings_store.base_path)
    else {
        return false;
    };
    match (
        store.base_path.canonicalize(),
        configured.base_path.canonicalize(),
    ) {
        (Ok(store), Ok(configured)) => store == configured,
        _ => store.base_path == configured.base_path,
    }
}

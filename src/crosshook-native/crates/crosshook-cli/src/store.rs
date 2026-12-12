use std::path::Path;

use crosshook_core::profile::ProfileStore;
use crosshook_core::settings::{
    resolve_profiles_directory_from_config, AppSettingsData, SettingsStore, SettingsStoreError,
};

use crate::cli_error::CliError;

pub(crate) fn settings_store(config: Option<&Path>) -> Result<SettingsStore, CliError> {
    let store = SettingsStore::try_new().map_err(|e| format!("settings store: {e}"))?;
    Ok(match config {
        Some(path) => store.with_settings_path(path.to_owned()),
        None => store,
    })
}

pub(crate) fn load_settings(store: &SettingsStore) -> Result<AppSettingsData, CliError> {
    store.load().map_err(|error| {
        let detail = match error {
            SettingsStoreError::TomlDe(_) => error.redacted_summary().to_owned(),
            _ => error.to_string(),
        };
        CliError::General(format!(
            "settings load ({}): {detail}",
            store.settings_path().display()
        ))
    })
}

pub(crate) fn profile_store(
    settings: &AppSettingsData,
    settings_store: &SettingsStore,
) -> Result<ProfileStore, CliError> {
    ProfileStore::try_new_with_settings_data(settings, &settings_store.base_path)
        .map_err(|e| CliError::General(format!("failed to initialize profile store: {e}")))
}

/// Whether writes to `store` may touch the installed metadata database.
///
/// Records are keyed by profile name, so a profile from another directory
/// must not write to the same-named profile's records. With `--config`
/// (`config_overridden`), the installed settings decide which directory the
/// database describes; when they cannot be loaded, a warning naming
/// `feature` is printed and the answer is `false`.
pub(crate) fn shares_installed_metadata(
    store: &ProfileStore,
    active_settings: &AppSettingsData,
    installed_settings_store: &SettingsStore,
    config_overridden: bool,
    feature: &str,
) -> bool {
    if !config_overridden {
        return is_configured_profiles_dir(store, active_settings, installed_settings_store);
    }
    match load_settings(installed_settings_store) {
        Ok(installed) => is_configured_profiles_dir(store, &installed, installed_settings_store),
        Err(error) => {
            eprintln!(
                "warning: {feature} is disabled because the installed settings could not be loaded ({error})"
            );
            false
        }
    }
}

/// Whether `store` is the profiles directory the settings name, which is the
/// one the metadata database describes.
fn is_configured_profiles_dir(
    store: &ProfileStore,
    settings: &AppSettingsData,
    settings_store: &SettingsStore,
) -> bool {
    let Ok(configured) =
        resolve_profiles_directory_from_config(settings, &settings_store.base_path)
    else {
        return false;
    };
    match (store.base_path.canonicalize(), configured.canonicalize()) {
        (Ok(store), Ok(configured)) => store == configured,
        _ => store.base_path == configured,
    }
}

//! The native updater child starts from an isolated environment (YAN-1757).

use super::*;
use crate::platform::tests::isolated_env::{
    assert_isolated_job_env, spawned_env, write_env_dump_script, HOST_ENV_KEYS,
    OPTIONAL_HOST_ENV_KEYS,
};
use tempfile::tempdir;

#[tokio::test]
async fn update_command_native_child_env_is_isolated() {
    let temp_dir = tempdir().expect("temp dir");
    let updater_path = temp_dir.path().join("updater.exe");
    std::fs::write(&updater_path, b"updater").expect("updater file");
    let proton_path = write_env_dump_script(&temp_dir.path().join("proton"));
    let request = UpdateGameRequest {
        profile_name: "example".to_string(),
        updater_path: updater_path.to_string_lossy().into_owned(),
        proton_path: proton_path.to_string_lossy().into_owned(),
        prefix_path: temp_dir
            .path()
            .join("prefix")
            .to_string_lossy()
            .into_owned(),
        steam_client_install_path: String::new(),
    };

    let child_env = spawned_env(build_update_command_with(&request, false)).await;

    let required = [HOST_ENV_KEYS, &["WINEPREFIX", "STEAM_COMPAT_DATA_PATH"]].concat();
    let optional = [
        OPTIONAL_HOST_ENV_KEYS,
        &["STEAM_COMPAT_CLIENT_INSTALL_PATH"],
    ]
    .concat();
    assert_isolated_job_env(&child_env, &required, &optional);
}

//! The native run-executable child starts from an isolated environment
//! (YAN-1757).

use super::command_builder::build_run_executable_command_with;
use crate::platform::tests::isolated_env::{
    assert_isolated_job_env, spawned_env, write_env_dump_script, HOST_ENV_KEYS,
    OPTIONAL_HOST_ENV_KEYS,
};
use crate::run_executable::RunExecutableRequest;
use tempfile::tempdir;

#[tokio::test]
async fn run_executable_command_native_child_env_is_isolated() {
    let temp_dir = tempdir().expect("temp dir");
    let executable_path = temp_dir.path().join("tool.exe");
    std::fs::write(&executable_path, b"tool").expect("executable file");
    let proton_path = write_env_dump_script(&temp_dir.path().join("proton"));
    let prefix_path = temp_dir.path().join("prefix");
    std::fs::create_dir_all(&prefix_path).expect("prefix directory");
    let request = RunExecutableRequest {
        executable_path: executable_path.to_string_lossy().into_owned(),
        proton_path: proton_path.to_string_lossy().into_owned(),
        prefix_path: prefix_path.to_string_lossy().into_owned(),
        working_directory: String::new(),
        steam_client_install_path: String::new(),
    };

    let command = build_run_executable_command_with(&request, &prefix_path, false);
    let child_env = spawned_env(command).await;

    let required = [HOST_ENV_KEYS, &["WINEPREFIX", "STEAM_COMPAT_DATA_PATH"]].concat();
    let optional = [
        OPTIONAL_HOST_ENV_KEYS,
        &["STEAM_COMPAT_CLIENT_INSTALL_PATH"],
    ]
    .concat();
    assert_isolated_job_env(&child_env, &required, &optional);
}

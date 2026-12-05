//! Native winetricks/protontricks children start from an isolated
//! environment (YAN-1757).

use std::fs;

use tempfile::tempdir;

use super::fake_proton;
use crate::platform::tests::isolated_env::{
    assert_isolated_job_env, spawned_env, write_env_dump_script, HOST_ENV_KEYS,
    OPTIONAL_HOST_ENV_KEYS,
};
use crate::prefix_deps::runner::check::build_check_command_with;
use crate::prefix_deps::runner::command::{
    build_prefix_dep_command_with, CommandPurpose, ToolCommand,
};
use crate::prefix_deps::runner::CHECK_SCOPE_ENV;
use crate::prefix_deps::PrefixDepsTool;

const WINETRICKS_KEYS: &[&str] = &[
    "WINE",
    "WINELOADER",
    "WINESERVER",
    "WINEPREFIX",
    VERSION_CHECK_KEY,
];

/// winetricks' online latest-version check is off for every tool run.
const VERSION_CHECK_KEY: &str = "WINETRICKS_LATEST_VERSION_CHECK";

#[tokio::test]
async fn winetricks_mutation_native_child_env_is_isolated() {
    let tmp = tempdir().unwrap();
    fs::create_dir_all(tmp.path().join("pfx")).unwrap();
    let binary = write_env_dump_script(&tmp.path().join("winetricks"));
    let proton = fake_proton(tmp.path());
    let spec = ToolCommand {
        binary_path: binary.to_str().unwrap(),
        prefix_path: tmp.path().to_str().unwrap(),
        tool: PrefixDepsTool::Winetricks,
        proton_path: Some(&proton),
    };

    let (command, _) =
        build_prefix_dep_command_with(spec, CommandPurpose::Mutation, false).unwrap();
    let child_env = spawned_env(command).await;

    let required = [HOST_ENV_KEYS, WINETRICKS_KEYS].concat();
    assert_isolated_job_env(&child_env, &required, OPTIONAL_HOST_ENV_KEYS);
    assert_eq!(child_env[VERSION_CHECK_KEY], "disabled");
}

#[tokio::test]
async fn winetricks_check_native_child_env_is_isolated() {
    let tmp = tempdir().unwrap();
    fs::create_dir_all(tmp.path().join("pfx")).unwrap();
    let binary = write_env_dump_script(&tmp.path().join("winetricks"));
    let proton = fake_proton(tmp.path());

    let command = build_check_command_with(
        binary.to_str().unwrap(),
        tmp.path().to_str().unwrap(),
        PrefixDepsTool::Winetricks,
        None,
        Some(&proton),
        Some("scope-1"),
        false,
    )
    .unwrap();
    let child_env = spawned_env(command).await;

    let required = [
        HOST_ENV_KEYS,
        WINETRICKS_KEYS,
        &["WINEDLLOVERRIDES", CHECK_SCOPE_ENV],
    ]
    .concat();
    assert_isolated_job_env(&child_env, &required, OPTIONAL_HOST_ENV_KEYS);
    assert_eq!(child_env[CHECK_SCOPE_ENV], "scope-1");
}

#[tokio::test]
async fn protontricks_native_child_env_is_isolated() {
    let tmp = tempdir().unwrap();
    fs::create_dir_all(tmp.path().join("pfx")).unwrap();
    let binary = write_env_dump_script(&tmp.path().join("protontricks"));

    let command = build_check_command_with(
        binary.to_str().unwrap(),
        tmp.path().to_str().unwrap(),
        PrefixDepsTool::Protontricks,
        Some("12345"),
        None,
        None,
        false,
    )
    .unwrap();
    let child_env = spawned_env(command).await;

    let required = [HOST_ENV_KEYS, &["WINEPREFIX", VERSION_CHECK_KEY]].concat();
    assert_isolated_job_env(&child_env, &required, OPTIONAL_HOST_ENV_KEYS);
}

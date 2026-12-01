//! YAN-2521: games and trainers never inherit the loader variables a UI shell
//! set on its own process; the user's own values come back, and the profile's
//! `custom_env_vars` still win.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::os::unix::fs::PermissionsExt;

use crosshook_core::launch::{LaunchRequest, METHOD_NATIVE};
use crosshook_core::platform::inherited_env::InheritedEnvRestore;
use crosshook_core::profile::{HookStage, LaunchHook};

use super::super::InheritedEnvSource;
use super::helpers::{CapturedCommand, Harness, Metadata};
use crate::services::inherited_env_probe::{install_probe, KEY, VALUE};

const VK_ICD: &str = "VK_ICD_FILENAMES";
const VK_DRIVERS: &str = "VK_DRIVER_FILES";
const EGL_VENDORS: &str = "__EGL_VENDOR_LIBRARY_FILENAMES";
const SOFTWARE_GL: &str = "LIBGL_ALWAYS_SOFTWARE";
const DEVICE: &str = "ZED_DEVICE_ID";

/// What `crosshook-ui --renderer llvmpipe-gl` changes when the user exported
/// only `VK_ICD_FILENAMES`, after a forced fallback replaced it.
fn llvmpipe_restore() -> InheritedEnvRestore {
    let mut restore = InheritedEnvRestore::new();
    restore.record(VK_DRIVERS, None);
    restore.record(VK_ICD, Some(OsString::from("/user/icd.json")));
    restore.record(EGL_VENDORS, None);
    restore.record(SOFTWARE_GL, None);
    restore.record(DEVICE, None);
    restore
}

fn env<'a>(command: &'a CapturedCommand, key: &str) -> Option<Option<&'a OsStr>> {
    command
        .envs
        .get(OsStr::new(key))
        .map(|value| value.as_deref())
}

fn with_profile_egl(mut request: LaunchRequest) -> LaunchRequest {
    request
        .custom_env_vars
        .insert(EGL_VENDORS.to_owned(), "/profile/egl.json".to_owned());
    request
}

#[tokio::test]
async fn games_and_trainers_get_the_user_loader_env_back_on_every_launch_path() {
    let mut harness = Harness::new(Metadata::Disabled);
    harness.service = harness
        .service
        .clone()
        .with_inherited_env(InheritedEnvSource::Fixed(llvmpipe_restore()));

    let mut native = harness.steam_request("native-game");
    native.method = METHOD_NATIVE.to_owned();
    let cases = [
        ("native game", native, false),
        ("proton game", harness.proton_request("proton-game"), false),
        (
            "proton trainer",
            harness.proton_request("proton-trainer"),
            true,
        ),
        (
            "steam helper game",
            harness.steam_request("steam-game"),
            false,
        ),
        (
            "steam trainer",
            harness.steam_request("steam-trainer"),
            true,
        ),
    ];
    for (label, request, trainer) in cases {
        let request = with_profile_egl(request);
        let session = if trainer {
            harness.service.start_trainer(request).await
        } else {
            harness.service.start_game(request).await
        }
        .unwrap_or_else(|error| panic!("{label}: {error:?}"));
        Harness::collect(session).await;
        let captured = harness.spawner.captured();
        let command = captured.last().expect("a spawned command");

        for removed in [VK_DRIVERS, SOFTWARE_GL, DEVICE] {
            assert_eq!(env(command, removed), Some(None), "{label}: {removed}");
        }
        assert_eq!(
            env(command, VK_ICD),
            Some(Some(OsStr::new("/user/icd.json"))),
            "{label}: the user-exported value reaches the child"
        );
        assert_eq!(
            env(command, EGL_VENDORS),
            Some(Some(OsStr::new("/profile/egl.json"))),
            "{label}: profile custom_env_vars win"
        );
    }
}

#[tokio::test]
async fn nothing_changes_when_no_shell_recorded_anything() {
    // The harness default: an empty fixed record.
    let harness = Harness::new(Metadata::Disabled);
    let session = harness
        .service
        .start_game(harness.proton_request("untouched"))
        .await
        .unwrap();
    Harness::collect(session).await;
    let captured = harness.spawner.captured();
    let command = captured.last().expect("a spawned command");
    for key in [VK_DRIVERS, VK_ICD, EGL_VENDORS, SOFTWARE_GL, DEVICE] {
        assert_eq!(env(command, key), None, "{key}");
    }
}

#[tokio::test]
async fn launch_hooks_apply_the_installed_inherited_env_restore() {
    install_probe();
    let harness = Harness::new(Metadata::Disabled);
    let mut request = harness.proton_request("hook-env");
    let dir = tempfile::tempdir().unwrap();
    let dump = dir.path().join("hook.env");
    let script = dir.path().join("hook.sh");
    fs::write(
        &script,
        format!("#!/bin/sh\nprintf '%s' \"${KEY}\" > '{}'\n", dump.display()),
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    request.pre_launch_hooks.push(LaunchHook {
        id: "env-probe".into(),
        name: "env probe".into(),
        path: script.to_string_lossy().into_owned(),
        stage: HookStage::PreLaunch,
        enabled: true,
        ..Default::default()
    });
    let session = harness.service.start_game(request).await.unwrap();
    Harness::collect(session).await;
    assert_eq!(fs::read_to_string(&dump).unwrap(), VALUE);
}

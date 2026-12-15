#![cfg(test)]

use std::fs;
use std::path::Path;

use super::super::*;
use crate::launch::request::{LaunchRequest, METHOD_PROTON_RUN, METHOD_STEAM_APPLAUNCH};
use crate::launch::test_support::*;
use crate::profile::TrainerLoadingMode;

#[test]
fn preview_runtime_environment_matches_proton_setup_for_compat_root() {
    let (_td, mut request) = proton_request();
    // Direct Proton: umu-run gets the compat-data root as WINEPREFIX instead.
    request.umu_preference = crate::settings::UmuPreference::Proton;
    let preview = build_launch_preview(&request).expect("preview");
    let environment = preview.environment.expect("environment");
    let proton_setup = preview.proton_setup.expect("proton setup");

    let wine_prefix = environment
        .iter()
        .find(|variable| variable.key == "WINEPREFIX")
        .expect("WINEPREFIX");
    let compat_path = environment
        .iter()
        .find(|variable| variable.key == "STEAM_COMPAT_DATA_PATH")
        .expect("STEAM_COMPAT_DATA_PATH");

    assert_eq!(wine_prefix.value, proton_setup.wine_prefix_path);
    assert_eq!(compat_path.value, proton_setup.compat_data_path);
}

#[test]
fn preview_runtime_environment_matches_proton_setup_for_pfx_root() {
    let (_td, mut request) = proton_request();
    // Direct Proton: umu-run gets the compat-data root as WINEPREFIX instead.
    request.umu_preference = crate::settings::UmuPreference::Proton;
    let prefix_path = Path::new(&request.runtime.prefix_path).join("pfx");
    fs::create_dir_all(&prefix_path).expect("create pfx dir");
    request.runtime.prefix_path = prefix_path.to_string_lossy().into_owned();

    let preview = build_launch_preview(&request).expect("preview");
    let environment = preview.environment.expect("environment");
    let proton_setup = preview.proton_setup.expect("proton setup");

    let wine_prefix = environment
        .iter()
        .find(|variable| variable.key == "WINEPREFIX")
        .expect("WINEPREFIX");
    let compat_path = environment
        .iter()
        .find(|variable| variable.key == "STEAM_COMPAT_DATA_PATH")
        .expect("STEAM_COMPAT_DATA_PATH");

    assert_eq!(wine_prefix.value, proton_setup.wine_prefix_path);
    assert_eq!(compat_path.value, proton_setup.compat_data_path);
    assert_eq!(
        compat_path.value,
        prefix_path
            .parent()
            .expect("compatdata parent")
            .to_string_lossy()
            .into_owned()
    );
}

#[test]
fn preview_proton_dxvk_custom_matches_runtime_command_env() {
    use std::collections::BTreeMap;

    let (_td, mut request) = proton_request();
    request.optimizations.enabled_option_ids = vec!["enable_dxvk_async".to_string()];
    request.custom_env_vars = BTreeMap::from([("DXVK_ASYNC".to_string(), "0".to_string())]);

    let preview = build_launch_preview(&request).expect("preview");
    let log_path = _td.path().join("parity.log");
    let command = crate::launch::script_runner::build_proton_game_command(&request, &log_path)
        .expect("command");

    let dxvk = preview
        .environment
        .as_ref()
        .expect("environment")
        .iter()
        .find(|v| v.key == "DXVK_ASYNC")
        .expect("DXVK_ASYNC in preview");
    assert_eq!(dxvk.value, "0");
    assert_eq!(dxvk.source, EnvVarSource::ProfileCustom);

    let cmd_val = command
        .as_std()
        .get_envs()
        .find_map(|(k, v)| {
            (k == std::ffi::OsStr::new("DXVK_ASYNC"))
                .then(|| v.map(|x| x.to_string_lossy().into_owned()))
        })
        .flatten();
    assert_eq!(cmd_val.as_deref(), Some("0"));
}

/// Game previews show `waitforexitandrun`. A trainer shows `runinprefix` on
/// the umu path only, as the trainer builder sets it; a direct Proton trainer
/// gets no PROTON_VERB.
#[test]
fn preview_proton_verb_for_game_and_trainer() {
    let verb = |request: &crate::launch::LaunchRequest| {
        build_launch_preview(request)
            .expect("preview")
            .environment
            .expect("environment")
            .into_iter()
            .find(|v| v.key == "PROTON_VERB")
            .map(|v| (v.value, v.source))
    };

    let (_td, mut game) = proton_request();
    game.umu_preference = crate::settings::UmuPreference::Proton;
    let mut trainer = game.clone();
    trainer.launch_trainer_only = true;
    trainer.launch_game_only = false;
    assert_eq!(
        verb(&game),
        None,
        "direct Proton game takes the verb as an argument"
    );
    assert_eq!(verb(&trainer), None, "direct Proton trainer");

    let umu_dir = tempfile::tempdir().unwrap();
    let umu_stub = umu_dir.path().join("umu-run");
    crate::test_support::write_executable(&umu_stub, "#!/bin/sh\nexit 0\n");
    let _guard = ScopedCommandSearchPath::new(umu_dir.path());
    game.umu_preference = crate::settings::UmuPreference::Umu;
    trainer.umu_preference = crate::settings::UmuPreference::Umu;
    assert_eq!(
        verb(&game),
        Some(("waitforexitandrun".to_string(), EnvVarSource::ProtonRuntime))
    );
    assert_eq!(
        verb(&trainer),
        Some(("runinprefix".to_string(), EnvVarSource::ProtonRuntime))
    );
}

#[test]
fn preview_runtime_proton_env_includes_pressure_vessel_paths() {
    let (_td, mut request) = proton_request();
    let shared_root = Path::new(&request.game_path)
        .parent()
        .expect("game parent")
        .join("pressure-vessel");
    let game_dir = shared_root.join("game");
    let trainer_dir = shared_root.join("trainer");
    let working_dir = shared_root.join("working");

    fs::create_dir_all(&game_dir).expect("game dir");
    fs::create_dir_all(&trainer_dir).expect("trainer dir");
    fs::create_dir_all(&working_dir).expect("working dir");

    request.game_path = game_dir.join("game.exe").to_string_lossy().into_owned();
    request.trainer_host_path = trainer_dir
        .join("trainer.exe")
        .to_string_lossy()
        .into_owned();
    request.runtime.working_directory = working_dir.to_string_lossy().into_owned();
    fs::write(&request.game_path, b"game").expect("game exe");
    fs::write(&request.trainer_host_path, b"trainer").expect("trainer exe");

    let preview = build_launch_preview(&request).expect("preview");
    let env = preview.environment.expect("environment");
    let expected_paths = format!(
        "{}:{}:{}",
        game_dir.to_string_lossy(),
        trainer_dir.to_string_lossy(),
        working_dir.to_string_lossy()
    );

    let steam_compat_library_paths = env
        .iter()
        .find(|var| var.key == "STEAM_COMPAT_LIBRARY_PATHS")
        .expect("STEAM_COMPAT_LIBRARY_PATHS in preview env");
    assert_eq!(steam_compat_library_paths.value, expected_paths);
    assert_eq!(
        steam_compat_library_paths.source,
        EnvVarSource::ProtonRuntime
    );

    let pressure_vessel_filesystems_rw = env
        .iter()
        .find(|var| var.key == "PRESSURE_VESSEL_FILESYSTEMS_RW")
        .expect("PRESSURE_VESSEL_FILESYSTEMS_RW in preview env");
    assert_eq!(pressure_vessel_filesystems_rw.value, expected_paths);
    assert_eq!(
        pressure_vessel_filesystems_rw.source,
        EnvVarSource::ProtonRuntime
    );
}

#[test]
fn preview_runtime_proton_env_pressure_vessel_omits_trainer_under_copy_to_prefix() {
    let (_td, mut request) = proton_request();
    let shared_root = Path::new(&request.game_path)
        .parent()
        .expect("game parent")
        .join("pressure-vessel-copy");
    let game_dir = shared_root.join("game");
    let trainer_dir = shared_root.join("trainer");
    let working_dir = shared_root.join("working");

    fs::create_dir_all(&game_dir).expect("game dir");
    fs::create_dir_all(&trainer_dir).expect("trainer dir");
    fs::create_dir_all(&working_dir).expect("working dir");

    request.trainer_loading_mode = TrainerLoadingMode::CopyToPrefix;
    request.game_path = game_dir.join("game.exe").to_string_lossy().into_owned();
    request.trainer_host_path = trainer_dir
        .join("trainer.exe")
        .to_string_lossy()
        .into_owned();
    request.runtime.working_directory = working_dir.to_string_lossy().into_owned();
    fs::write(&request.game_path, b"game").expect("game exe");
    fs::write(&request.trainer_host_path, b"trainer").expect("trainer exe");

    let preview = build_launch_preview(&request).expect("preview");
    let env = preview.environment.expect("environment");
    let expected_paths = format!(
        "{}:{}",
        game_dir.to_string_lossy(),
        working_dir.to_string_lossy()
    );

    let steam_compat_library_paths = env
        .iter()
        .find(|var| var.key == "STEAM_COMPAT_LIBRARY_PATHS")
        .expect("STEAM_COMPAT_LIBRARY_PATHS in preview env");
    assert_eq!(steam_compat_library_paths.value, expected_paths);
    assert!(
        !steam_compat_library_paths
            .value
            .contains(trainer_dir.to_string_lossy().as_ref()),
        "copy_to_prefix should omit trainer dir: {}",
        steam_compat_library_paths.value
    );

    let pressure_vessel_filesystems_rw = env
        .iter()
        .find(|var| var.key == "PRESSURE_VESSEL_FILESYSTEMS_RW")
        .expect("PRESSURE_VESSEL_FILESYSTEMS_RW in preview env");
    assert_eq!(pressure_vessel_filesystems_rw.value, expected_paths);
    assert!(
        !pressure_vessel_filesystems_rw
            .value
            .contains(trainer_dir.to_string_lossy().as_ref()),
        "copy_to_prefix should omit trainer dir: {}",
        pressure_vessel_filesystems_rw.value
    );
}

#[test]
fn preview_pushes_protonpath_env_when_use_umu() {
    let dir = tempfile::tempdir().unwrap();
    let umu_stub = dir.path().join("umu-run");
    crate::test_support::write_executable(&umu_stub, "#!/bin/sh\nexit 0\n");
    let _guard = crate::launch::test_support::ScopedCommandSearchPath::new(dir.path());

    let mut request = LaunchRequest {
        method: METHOD_PROTON_RUN.to_string(),
        game_path: "/tmp/game.exe".to_string(),
        umu_preference: crate::settings::UmuPreference::Umu,
        ..Default::default()
    };
    request.runtime.proton_path = "/opt/proton/GE-Proton9-20/proton".to_string();

    let preview = build_launch_preview(&request).unwrap();
    let env = preview.environment.unwrap();
    let protonpath = env
        .iter()
        .find(|e| e.key == "PROTONPATH")
        .expect("expected PROTONPATH env entry");
    assert_eq!(protonpath.value, "/opt/proton/GE-Proton9-20");
    assert!(matches!(protonpath.source, EnvVarSource::ProtonRuntime));
}

#[test]
fn preview_steam_branch_does_not_push_protonpath() {
    let dir = tempfile::tempdir().unwrap();
    let umu_stub = dir.path().join("umu-run");
    crate::test_support::write_executable(&umu_stub, "#!/bin/sh\nexit 0\n");
    let _guard = crate::launch::test_support::ScopedCommandSearchPath::new(dir.path());

    let mut request = LaunchRequest {
        method: METHOD_STEAM_APPLAUNCH.to_string(),
        game_path: "/tmp/game.exe".to_string(),
        umu_preference: crate::settings::UmuPreference::Umu,
        ..Default::default()
    };
    request.steam.app_id = "70".to_string();
    request.steam.compatdata_path = "/tmp/compat".to_string();
    request.steam.proton_path = "/opt/steam/proton/proton".to_string();

    let preview = build_launch_preview(&request).unwrap();
    let env = preview.environment.unwrap();
    assert!(
        env.iter().find(|e| e.key == "PROTONPATH").is_none(),
        "Steam branch must not push PROTONPATH"
    );
    assert!(
        preview.proton_setup.unwrap().umu_run_path.is_none(),
        "Steam ProtonSetup.umu_run_path must be None"
    );
}

/// The preview lists the Steam app ID and umu's compat-data WINEPREFIX exactly
/// as the built game command carries them (YAN-2828, YAN-2829).
#[test]
fn preview_steam_identity_and_umu_prefix_match_the_runtime_command() {
    let dir = tempfile::tempdir().unwrap();
    let umu_stub = dir.path().join("umu-run");
    crate::test_support::write_executable(&umu_stub, "#!/bin/sh\nexit 0\n");

    for preference in [
        crate::settings::UmuPreference::Umu,
        crate::settings::UmuPreference::Proton,
    ] {
        let _guard = crate::launch::test_support::ScopedCommandSearchPath::new(dir.path());
        let (td, mut request) = proton_request();
        fs::create_dir_all(Path::new(&request.runtime.prefix_path).join("pfx")).unwrap();
        request.runtime.steam_app_id = "2322010".to_string();
        request.umu_preference = preference;

        let preview = build_launch_preview(&request).expect("preview");
        let environment = preview.environment.expect("environment");
        let command = crate::launch::script_runner::build_proton_game_command(
            &request,
            &td.path().join("parity.log"),
        )
        .expect("command");

        for key in [
            "WINEPREFIX",
            "STEAM_COMPAT_DATA_PATH",
            "SteamAppId",
            "SteamGameId",
            "STEAM_COMPAT_APP_ID",
        ] {
            let previewed = environment
                .iter()
                .find(|variable| variable.key == key)
                .map(|variable| variable.value.clone());
            let built = command
                .as_std()
                .get_envs()
                .find_map(|(k, v)| (k == key).then(|| v.map(|v| v.to_string_lossy().into_owned())));
            assert_eq!(previewed, built.flatten(), "{preference:?} {key}");
        }
    }
}

/// YAN-2822: the preview mirrors the launch, which drops reserved keys with a
/// warning instead of refusing.
#[test]
fn preview_drops_reserved_custom_env_keys_with_a_warning() {
    use std::collections::BTreeMap;

    let (_td, mut request) = proton_request();
    request.custom_env_vars = BTreeMap::from([
        ("ld_preload".to_string(), "/tmp/dropped.so".to_string()),
        ("DXVK_ASYNC".to_string(), "0".to_string()),
    ]);

    let preview = build_launch_preview(&request).expect("preview");

    let environment = preview.environment.expect("environment");
    assert!(environment.iter().all(|v| v.value != "/tmp/dropped.so"));
    assert!(environment.iter().any(|v| v.key == "DXVK_ASYNC"));
    let reserved: Vec<_> = preview
        .validation
        .issues
        .iter()
        .filter(|issue| issue.code.as_deref() == Some("custom_env_var_reserved_key"))
        .collect();
    assert_eq!(reserved.len(), 1);
    assert_eq!(
        reserved[0].severity,
        crate::launch::request::ValidationSeverity::Warning
    );
}

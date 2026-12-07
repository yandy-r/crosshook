//! The diagnostic sections of the builder-parity matrix (YAN-2864):
//! `cleared_variables`, `proton_setup`, `gamescope_active`/`gamescope_decision`
//! and `umu_decision` describe what the builder's command does.

use std::collections::BTreeMap;

use super::super::super::*;
use super::{request_for, stub_tools, Case, Executed, Mode, Runner};
use crate::launch::script_runner::{build_helper_command, proton_path_dirname};
use crate::launch::test_support::*;
use crate::profile::GamescopeConfig;

/// The variables `command` removes from the environment it inherits, sorted.
fn removed_env(command: &tokio::process::Command) -> Vec<String> {
    let mut removed: Vec<String> = command
        .as_std()
        .get_envs()
        .filter(|(_, value)| value.is_none())
        .map(|(key, _)| key.to_string_lossy().into_owned())
        .collect();
    removed.sort();
    removed
}

/// `cleared_variables`, `proton_setup`, `gamescope_*` and `umu_decision`
/// describe what `built` does (YAN-2864).
pub(super) fn assert_diagnostic_sections(
    case: Case,
    preview: &LaunchPreview,
    command: &tokio::process::Command,
    built: &Executed,
) {
    let removed = removed_env(command);
    let mut cleared = preview.cleared_variables.clone();
    cleared.sort();
    assert_eq!(cleared, removed, "cleared_variables: {case:?}");
    for key in &preview.cleared_variables {
        assert!(
            !built.environment.contains_key(key),
            "{key} is cleared and set: {case:?}"
        );
    }

    let runs_gamescope = built.argv.iter().any(|arg| arg == "gamescope");
    assert_eq!(
        preview.gamescope_active, runs_gamescope,
        "gamescope: {case:?}"
    );
    assert_eq!(
        preview.gamescope_decision.active, runs_gamescope,
        "gamescope_decision: {case:?}"
    );

    if case.runner == Runner::Native {
        assert_eq!(preview.proton_setup, None, "{case:?}");
        assert_eq!(preview.umu_decision, None, "{case:?}");
        return;
    }
    let setup = preview.proton_setup.as_ref().expect("proton_setup");
    let env = &built.environment;
    assert_eq!(
        Some(&setup.wine_prefix_path),
        env.get("WINEPREFIX"),
        "wine_prefix_path: {case:?}"
    );
    assert_eq!(
        Some(&setup.compat_data_path),
        env.get("STEAM_COMPAT_DATA_PATH"),
        "compat_data_path: {case:?}"
    );
    assert_eq!(
        setup.steam_client_install_path,
        env.get("STEAM_COMPAT_CLIENT_INSTALL_PATH")
            .cloned()
            .unwrap_or_default(),
        "steam_client_install_path: {case:?}"
    );
    match &setup.umu_run_path {
        Some(umu_run) => {
            assert!(built.argv.contains(umu_run), "umu-run: {case:?}");
            assert_eq!(
                env.get("PROTONPATH"),
                Some(&proton_path_dirname(&setup.proton_executable)),
                "proton_executable: {case:?}"
            );
        }
        None => assert!(
            built.argv.contains(&setup.proton_executable),
            "proton_executable {} not in {:?}: {case:?}",
            setup.proton_executable,
            built.argv
        ),
    }
    let umu_decision = preview.umu_decision.as_ref().expect("umu_decision");
    assert_eq!(
        umu_decision.will_use_umu,
        setup.umu_run_path.is_some(),
        "umu_decision: {case:?}"
    );
    if !umu_decision.will_use_umu {
        assert_eq!(umu_decision.gameid_resolution, None, "gameid: {case:?}");
    }
}

/// A Steam game's environment and `proton_setup` are what the Steam helper
/// sets, from Flatpak-normalized paths, and the helper clears nothing.
#[test]
fn steam_game_preview_matches_the_steam_helper() {
    let (_tools, _search_path) = stub_tools();
    let case = Case {
        runner: Runner::Steam,
        mode: Mode::Game,
        gamescope: false,
        mangohud_config: false,
        optimizations: false,
        network_isolation: false,
        flatpak: false,
    };
    for run_host in [false, true] {
        let work_dir = tempfile::tempdir().expect("work dir");
        let (_fixture_dir, mut request) = request_for(case, work_dir.path());
        if run_host {
            request.steam.compatdata_path = format!("/run/host{}", request.steam.compatdata_path);
            request.steam.steam_client_install_path =
                format!("/run/host{}", request.steam.steam_client_install_path);
        }
        let log_dir = tempfile::tempdir().expect("log dir");
        let helper = build_helper_command(
            &request,
            &log_dir.path().join("steam-launch-helper.sh"),
            &log_dir.path().join("launch.log"),
        )
        .expect("helper");
        let helper_env: BTreeMap<String, String> = helper
            .as_std()
            .get_envs()
            .filter_map(|(key, value)| {
                value.map(|value| {
                    (
                        key.to_string_lossy().into_owned(),
                        value.to_string_lossy().into_owned(),
                    )
                })
            })
            .collect();

        let preview = build_launch_preview(&request).expect("preview");

        assert_eq!(preview.cleared_variables, Vec::<String>::new());
        assert_eq!(removed_env(&helper), Vec::<String>::new());
        let setup = preview.proton_setup.as_ref().expect("proton_setup");
        let env = preview.environment.as_ref().expect("environment");
        for (key, value) in [
            ("WINEPREFIX", &setup.wine_prefix_path),
            ("STEAM_COMPAT_DATA_PATH", &setup.compat_data_path),
            (
                "STEAM_COMPAT_CLIENT_INSTALL_PATH",
                &setup.steam_client_install_path,
            ),
        ] {
            assert_eq!(helper_env.get(key), Some(value), "{key}: {run_host}");
            assert!(
                env.iter().any(|var| var.key == key && &var.value == value),
                "{key}: {run_host}"
            );
        }
        let args: Vec<String> = helper
            .as_std()
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert!(
            args.contains(&setup.proton_executable),
            "{} not in {args:?}",
            setup.proton_executable
        );
    }
}

/// Only a trainer outside Flatpak has variables removed, and never one its
/// command sets: inside Flatpak the host process starts from
/// `flatpak-spawn --clear-env`, so nothing is removed.
#[test]
fn cleared_variables_follow_the_trainer_builder() {
    use super::super::super::sections::build_cleared_variables;
    use crate::launch::env::WINE_ENV_VARS_TO_CLEAR;
    use crate::launch::request::{METHOD_NATIVE, METHOD_PROTON_RUN, METHOD_STEAM_APPLAUNCH};

    let (_fixture_dir, mut request) = proton_request();
    request.launch_trainer_only = true;
    request.custom_env_vars = BTreeMap::from([("WINEDEBUG".to_string(), "-all".to_string())]);
    let set = ["PROTON_VERB", "PROTONPATH"];

    let cleared = build_cleared_variables(&request, METHOD_PROTON_RUN, set, false);
    assert_eq!(
        cleared.len(),
        WINE_ENV_VARS_TO_CLEAR.len() - 3,
        "{cleared:?}"
    );
    for key in ["PROTON_VERB", "PROTONPATH", "WINEDEBUG"] {
        assert!(!cleared.iter().any(|cleared| cleared == key), "{key}");
    }
    assert!(build_cleared_variables(&request, METHOD_PROTON_RUN, set, true).is_empty());
    for method in [METHOD_NATIVE, METHOD_STEAM_APPLAUNCH] {
        assert!(build_cleared_variables(&request, method, set, false).is_empty());
    }
    request.launch_trainer_only = false;
    assert!(build_cleared_variables(&request, METHOD_PROTON_RUN, set, false).is_empty());
}

/// A Steam launch's `MANGOHUD_CONFIG=read_cfg` is what the Steam helper sets
/// (YAN-3025): never for a game-only run (Steam starts the game from its
/// launch options), and from the trainer gamescope when the helper also
/// starts the trainer.
#[test]
fn steam_preview_mangohud_read_cfg_matches_the_steam_helper() {
    let (_tools, _search_path) = stub_tools();
    for mode in [Mode::Game, Mode::GameAndTrainer] {
        for bits in 0..16u8 {
            let (game_gamescope, trainer_gamescope, mangohud_config, optimizations) =
                (bits & 1 != 0, bits & 2 != 0, bits & 4 != 0, bits & 8 != 0);
            let case = Case {
                runner: Runner::Steam,
                mode,
                gamescope: game_gamescope,
                mangohud_config,
                optimizations,
                network_isolation: false,
                flatpak: false,
            };
            let work_dir = tempfile::tempdir().expect("work dir");
            let (_fixture_dir, mut request) = request_for(case, work_dir.path());
            request.trainer_gamescope = Some(GamescopeConfig {
                enabled: trainer_gamescope,
                allow_nested: true,
                ..Default::default()
            });
            let log_dir = tempfile::tempdir().expect("log dir");
            let helper = build_helper_command(
                &request,
                &log_dir.path().join("steam-launch-helper.sh"),
                &log_dir.path().join("launch.log"),
            )
            .expect("helper");
            let helper_value = helper
                .as_std()
                .get_envs()
                .find(|(key, _)| *key == "MANGOHUD_CONFIG")
                .and_then(|(_, value)| value.map(|v| v.to_string_lossy().into_owned()));

            let preview = build_launch_preview(&request).expect("preview");
            let env = preview.environment.as_ref().expect("environment");
            let preview_value = env
                .iter()
                .find(|var| var.key == "MANGOHUD_CONFIG")
                .map(|var| var.value.clone());

            let label = format!("{mode:?} game={game_gamescope} trainer={trainer_gamescope} mangohud={mangohud_config} optimizations={optimizations}");
            assert_eq!(preview_value, helper_value, "{label}");
            // A disabled trainer override falls back to the game gamescope.
            let resolved_trainer_gamescope = trainer_gamescope || game_gamescope;
            let expected = (mode == Mode::GameAndTrainer
                && resolved_trainer_gamescope
                && mangohud_config
                && optimizations)
                .then(|| "read_cfg".to_string());
            assert_eq!(helper_value, expected, "{label}");
        }
    }
}

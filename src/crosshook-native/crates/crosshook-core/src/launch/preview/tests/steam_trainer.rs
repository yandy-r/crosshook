#![cfg(test)]
//! A Steam trainer runs as its `proton_run` twin ([`steam_trainer_request`])
//! with umu off, so its preview must show that twin (YAN-2853).

use std::os::unix::fs::PermissionsExt;

use super::super::*;
use crate::launch::script_runner::steam_trainer_request;
use crate::launch::test_support::*;
use crate::launch::LaunchRequest;
use crate::settings::UmuPreference;

/// A `steam_applaunch` trainer-only request on a backend that has `umu-run`
/// and a profile that asks for it, so a preview that forgot the Steam
/// trainer's umu opt-out would show `umu-run`.
fn steam_trainer_only_request() -> (tempfile::TempDir, LaunchRequest) {
    let (temp_dir, mut request) = steam_request();
    request.launch_trainer_only = true;
    request.launch_game_only = false;
    request.umu_preference = UmuPreference::Umu;
    request.runtime.working_directory = temp_dir.path().display().to_string();
    // A real Steam compatdata holds its Wine prefix in `pfx`.
    std::fs::create_dir_all(std::path::Path::new(&request.steam.compatdata_path).join("pfx"))
        .unwrap();
    (temp_dir, request)
}

fn umu_run_on_search_path() -> (tempfile::TempDir, ScopedCommandSearchPath) {
    let dir = tempfile::tempdir().unwrap();
    let umu_stub = dir.path().join("umu-run");
    std::fs::write(&umu_stub, "#!/bin/sh\nexit 0\n").unwrap();
    std::fs::set_permissions(&umu_stub, std::fs::Permissions::from_mode(0o755)).unwrap();
    let guard = ScopedCommandSearchPath::new(dir.path());
    (dir, guard)
}

/// The twin the trainer actually runs as: `proton_run` on the Steam prefix,
/// with umu off as the Steam trainer builder forces it.
fn executed_twin(request: &LaunchRequest) -> LaunchRequest {
    let mut twin = steam_trainer_request(request);
    twin.umu_preference = UmuPreference::Proton;
    twin
}

#[test]
fn steam_trainer_only_preview_matches_its_proton_run_twin() {
    let (_umu_dir, _search_path) = umu_run_on_search_path();
    let (_td, request) = steam_trainer_only_request();

    let preview = build_launch_preview(&request).expect("preview");
    let twin = build_launch_preview(&executed_twin(&request)).expect("twin preview");

    assert_eq!(preview.resolved_method, ResolvedLaunchMethod::ProtonRun);
    assert_eq!(preview.effective_command, twin.effective_command);
    assert_eq!(preview.environment, twin.environment);
    assert_eq!(preview.working_directory, twin.working_directory);
    assert_eq!(preview.wrappers, twin.wrappers);
    assert_eq!(preview.proton_setup, twin.proton_setup);
    assert!(preview.steam_launch_options.is_none());
}

#[test]
fn steam_trainer_only_preview_runs_the_trainer_with_steam_proton_on_the_steam_prefix() {
    let (_umu_dir, _search_path) = umu_run_on_search_path();
    let (_td, request) = steam_trainer_only_request();

    let preview = build_launch_preview(&request).expect("preview");

    let command = preview.effective_command.as_deref().expect("command");
    let expected = format!(
        "{} run {}",
        request.steam.proton_path, request.trainer_host_path
    );
    assert!(command.ends_with(&expected), "{command}");
    assert!(!command.contains("umu-run"), "{command}");

    let env = preview.environment.as_ref().expect("environment");
    let value = |key: &str| {
        env.iter()
            .find(|var| var.key == key)
            .map(|var| var.value.clone())
    };
    let compatdata = request.steam.compatdata_path.as_str();
    assert_eq!(value("STEAM_COMPAT_DATA_PATH").as_deref(), Some(compatdata));
    assert_eq!(
        value("WINEPREFIX"),
        Some(format!("{compatdata}/pfx")),
        "the Steam trainer runs on the Steam prefix"
    );
    assert_eq!(
        value("PROTON_VERB"),
        None,
        "direct Proton takes no verb env"
    );
    assert_eq!(value("GAMEID"), None, "umu is off for a Steam trainer");
    assert_eq!(
        preview.working_directory, request.runtime.working_directory,
        "the trainer's working directory is shown"
    );

    let umu = preview.umu_decision.as_ref().expect("umu decision");
    assert!(!umu.will_use_umu);
    assert!(umu.umu_run_path_on_backend_path.is_none());
    assert!(umu.reason.contains("Steam trainer"), "{}", umu.reason);
}

#[test]
fn steam_trainer_only_preview_wraps_the_trainer_in_trainer_gamescope() {
    let (_td, mut request) = steam_trainer_only_request();
    request.gamescope = crate::profile::GamescopeConfig {
        enabled: true,
        fullscreen: true,
        ..Default::default()
    };
    request.trainer_gamescope = Some(crate::profile::GamescopeConfig {
        enabled: true,
        internal_width: Some(800),
        internal_height: Some(600),
        allow_nested: true,
        ..Default::default()
    });

    let preview = build_launch_preview(&request).expect("preview");

    assert!(preview.gamescope_active);
    let command = preview.effective_command.as_deref().expect("command");
    assert!(command.starts_with("gamescope "), "{command}");
    assert!(command.contains("-w 800 -h 600"), "{command}");
    assert!(
        command.ends_with(&format!(
            "-- {} run {}",
            request.steam.proton_path, request.trainer_host_path
        )),
        "{command}"
    );
}

#[test]
fn steam_game_preview_keeps_the_steam_view() {
    let (_umu_dir, _search_path) = umu_run_on_search_path();
    let (_td, mut request) = steam_request();
    request.umu_preference = UmuPreference::Umu;
    request.runtime.working_directory = "/games/work".to_string();

    let preview = build_launch_preview(&request).expect("preview");

    assert_eq!(
        preview.resolved_method,
        ResolvedLaunchMethod::SteamApplaunch
    );
    assert!(preview.working_directory.is_empty());
    assert!(preview.umu_decision.is_none());
    assert!(preview.steam_launch_options.is_some());
    let env = preview.environment.as_ref().expect("environment");
    assert!(env
        .iter()
        .any(|var| var.key == "WINEPREFIX" && var.source == EnvVarSource::SteamProton));
    assert!(!env.iter().any(|var| var.key == "PROTON_VERB"));
}

/// The Proton environment the builders set, compared key by key.
const PROTON_ENV_KEYS: &[&str] = &[
    "WINEPREFIX",
    "STEAM_COMPAT_DATA_PATH",
    "STEAM_COMPAT_CLIENT_INSTALL_PATH",
    "SteamAppId",
    "SteamGameId",
    "STEAM_COMPAT_APP_ID",
    "STEAM_COMPAT_LIBRARY_PATHS",
    "PRESSURE_VESSEL_FILESYSTEMS_RW",
    "PROTON_VERB",
    "PROTONPATH",
    "GAMEID",
    "STORE",
];

/// Compares the preview with the command the Steam trainer builder returns,
/// so a drift between preview and launch code fails here.
fn assert_preview_matches_builder(request: &LaunchRequest) {
    let preview = build_launch_preview(request).expect("preview");
    let command = crate::launch::script_runner::build_steam_trainer_command(
        request,
        std::path::Path::new("/tmp/crosshook-preview-test.log"),
    )
    .expect("steam trainer command");
    let command = command.as_std();

    let built = |key: &str| {
        command
            .get_envs()
            .find(|(name, _)| *name == key)
            .and_then(|(_, value)| value)
            .map(|value| value.to_string_lossy().into_owned())
    };
    let env = preview.environment.as_ref().expect("environment");
    let previewed = |key: &str| {
        env.iter()
            .find(|var| var.key == key)
            .map(|var| var.value.clone())
    };
    for key in PROTON_ENV_KEYS {
        assert_eq!(previewed(key), built(key), "{key}");
    }

    let current_dir = command
        .get_current_dir()
        .map(|dir| dir.to_string_lossy().into_owned())
        .unwrap_or_default();
    assert_eq!(preview.working_directory, current_dir);

    let program = command.get_program().to_string_lossy().into_owned();
    let args: Vec<String> = command
        .get_args()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    let built_command = std::iter::once(program).chain(args).collect::<Vec<_>>();
    assert_eq!(
        preview.effective_command.as_deref(),
        Some(built_command.join(" ").as_str())
    );
}

#[test]
fn steam_trainer_only_preview_matches_the_builder() {
    let (_umu_dir, _search_path) = umu_run_on_search_path();
    let (_td, request) = steam_trainer_only_request();
    assert_preview_matches_builder(&request);
}

#[test]
fn steam_trainer_only_preview_falls_back_to_the_trainer_directory_like_the_builder() {
    let (_umu_dir, _search_path) = umu_run_on_search_path();
    let (_td, mut request) = steam_trainer_only_request();
    request.runtime.working_directory.clear();

    assert_preview_matches_builder(&request);
    let preview = build_launch_preview(&request).expect("preview");
    let trainer_dir = std::path::Path::new(&request.trainer_host_path)
        .parent()
        .expect("trainer directory");
    assert_eq!(
        preview.working_directory,
        trainer_dir.to_string_lossy(),
        "the trainer, not the game, sets the fallback directory"
    );
}

#[test]
fn steam_trainer_only_umu_decision_reports_no_gameid() {
    let (_umu_dir, _search_path) = umu_run_on_search_path();
    let (_td, mut request) = steam_trainer_only_request();
    request.resolved_umu_game_id = Some(crate::launch::request::UmuGameIdResolution {
        game_id: "umu-12345".to_string(),
        ..Default::default()
    });

    let preview = build_launch_preview(&request).expect("preview");

    let umu = preview.umu_decision.as_ref().expect("umu decision");
    assert!(umu.gameid_resolution.is_none(), "{umu:?}");
}

#[test]
fn steam_trainer_only_preview_matches_the_builder_when_copying_to_the_prefix() {
    let (_umu_dir, _search_path) = umu_run_on_search_path();
    let (_td, mut request) = steam_trainer_only_request();
    request.trainer_loading_mode = crate::profile::TrainerLoadingMode::CopyToPrefix;
    assert_preview_matches_builder(&request);
}

#[test]
fn steam_trainer_only_preview_matches_the_builder_under_network_isolation() {
    let (_umu_dir, _search_path) = umu_run_on_search_path();
    let (_td, mut request) = steam_trainer_only_request();
    request.network_isolation = true;
    assert_preview_matches_builder(&request);
}

#[test]
fn steam_trainer_only_preview_matches_the_builder_with_trainer_gamescope() {
    let (_umu_dir, _search_path) = umu_run_on_search_path();
    let (_td, mut request) = steam_trainer_only_request();
    request.trainer_gamescope = Some(crate::profile::GamescopeConfig {
        enabled: true,
        internal_width: Some(800),
        internal_height: Some(600),
        allow_nested: true,
        ..Default::default()
    });
    assert_preview_matches_builder(&request);
}

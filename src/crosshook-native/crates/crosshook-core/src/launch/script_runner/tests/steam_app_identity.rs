//! Steam app identity and compat-data layout of `proton_run` game and trainer
//! launches (YAN-2828, YAN-2829), on the umu-run and direct Proton paths.
//! The umu-path tests pin the explicit `Umu` preference: under `Auto` a Steam
//! game in a Steam compatdata prefix runs on direct Proton (YAN-2841, see
//! `steam_protonfixes_runner.rs`).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use tokio::process::Command;

use super::support::{command_env_value, test_trainer_log_path, write_executable_file};
use crate::launch::request::{UmuGameIdResolution, UmuGameIdResolutionSource};
use crate::launch::script_runner::{build_proton_game_command, build_proton_trainer_command};
use crate::launch::test_support::ScopedCommandSearchPath;
use crate::launch::LaunchRequest;
use crate::settings::UmuPreference;

pub(super) const APP_ID: &str = "2322010";

pub(super) struct Fixture {
    _temp: tempfile::TempDir,
    /// `…/steamapps/compatdata/2322010`, holding a real `pfx` directory.
    pub(super) compat_root: PathBuf,
    pub(super) request: LaunchRequest,
}

impl Fixture {
    pub(super) fn pfx(&self) -> PathBuf {
        self.compat_root.join("pfx")
    }
}

/// A Steam game set up as `proton_run`: the prefix is Steam's compat-data
/// root and `runtime.steam_app_id` names the game. `umu` decides whether a
/// fake `umu-run` is on the command search path.
pub(super) fn steam_game_fixture(preference: UmuPreference) -> Fixture {
    let temp = tempfile::tempdir().expect("temp dir");
    let compat_root = temp.path().join("steamapps/compatdata").join(APP_ID);
    fs::create_dir_all(compat_root.join("pfx/drive_c")).expect("pfx dir");
    let game_dir = temp.path().join("steamapps/common/Game");
    fs::create_dir_all(&game_dir).expect("game dir");
    let game_path = game_dir.join("Game.exe");
    fs::write(&game_path, b"game").expect("game exe");
    let trainer_path = temp.path().join("trainer.exe");
    fs::write(&trainer_path, b"trainer").expect("trainer exe");
    let proton_dir = temp.path().join("Proton - Experimental");
    fs::create_dir_all(&proton_dir).expect("proton dir");
    let proton_path = proton_dir.join("proton");
    write_executable_file(&proton_path);

    let mut request = LaunchRequest {
        method: crate::launch::METHOD_PROTON_RUN.to_string(),
        game_path: game_path.to_string_lossy().into_owned(),
        trainer_path: trainer_path.to_string_lossy().into_owned(),
        trainer_host_path: trainer_path.to_string_lossy().into_owned(),
        trainer_loading_mode: crate::profile::TrainerLoadingMode::SourceDirectory,
        umu_preference: preference,
        launch_game_only: true,
        ..Default::default()
    };
    request.runtime.prefix_path = compat_root.to_string_lossy().into_owned();
    request.runtime.proton_path = proton_path.to_string_lossy().into_owned();
    request.runtime.steam_app_id = APP_ID.to_string();

    Fixture {
        _temp: temp,
        compat_root,
        request,
    }
}

/// Puts a fake `umu-run` on the command search path for the guard's lifetime.
pub(super) fn umu_on_path() -> (tempfile::TempDir, ScopedCommandSearchPath) {
    let dir = tempfile::tempdir().expect("umu dir");
    write_executable_file(&dir.path().join("umu-run"));
    let guard = ScopedCommandSearchPath::new(dir.path());
    (dir, guard)
}

pub(super) fn no_umu_on_path() -> (tempfile::TempDir, ScopedCommandSearchPath) {
    let dir = tempfile::tempdir().expect("empty dir");
    let guard = ScopedCommandSearchPath::new(dir.path());
    (dir, guard)
}

pub(super) fn game_command(request: &LaunchRequest) -> Command {
    let log_dir = tempfile::tempdir().expect("log dir");
    build_proton_game_command(request, &log_dir.path().join("game.log")).expect("game command")
}

pub(super) fn trainer_command(request: &LaunchRequest) -> Command {
    let mut trainer = request.clone();
    trainer.launch_trainer_only = true;
    trainer.launch_game_only = false;
    build_proton_trainer_command(&trainer, test_trainer_log_path()).expect("trainer command")
}

pub(super) fn program(command: &Command) -> String {
    command
        .as_std()
        .get_program()
        .to_string_lossy()
        .into_owned()
}

pub(super) fn env(command: &Command, key: &str) -> Option<String> {
    command_env_value(command, key)
}

pub(super) fn path_str(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

pub(super) fn assert_steam_app_id_exported(command: &Command, app_id: &str) {
    assert_eq!(env(command, "SteamAppId").as_deref(), Some(app_id));
    assert_eq!(env(command, "SteamGameId").as_deref(), Some(app_id));
    assert_eq!(env(command, "STEAM_COMPAT_APP_ID").as_deref(), Some(app_id));
}

fn assert_no_steam_app_id(command: &Command) {
    assert_eq!(env(command, "SteamAppId"), None);
    assert_eq!(env(command, "SteamGameId"), None);
    assert_eq!(env(command, "STEAM_COMPAT_APP_ID"), None);
}

// --- YAN-2828: direct Proton ---------------------------------------------

#[test]
fn direct_proton_game_exports_the_steam_app_id() {
    let fixture = steam_game_fixture(UmuPreference::Proton);
    let _path = no_umu_on_path();

    let command = game_command(&fixture.request);

    assert!(!program(&command).ends_with("umu-run"));
    assert_steam_app_id_exported(&command, APP_ID);
    assert_eq!(env(&command, "GAMEID"), None);
}

#[test]
fn direct_proton_trainer_exports_the_steam_app_id() {
    let fixture = steam_game_fixture(UmuPreference::Proton);
    let _path = no_umu_on_path();

    let command = trainer_command(&fixture.request);

    assert!(!program(&command).ends_with("umu-run"));
    assert_steam_app_id_exported(&command, APP_ID);
}

#[test]
fn steam_app_id_prefers_steam_section_over_runtime_field() {
    let mut fixture = steam_game_fixture(UmuPreference::Proton);
    fixture.request.steam.app_id = "287700".to_string();
    let _path = no_umu_on_path();

    assert_steam_app_id_exported(&game_command(&fixture.request), "287700");
    assert_steam_app_id_exported(&trainer_command(&fixture.request), "287700");
}

#[test]
fn launch_without_a_steam_app_id_exports_none() {
    let mut fixture = steam_game_fixture(UmuPreference::Proton);
    fixture.request.runtime.steam_app_id.clear();
    let _path = no_umu_on_path();

    assert_no_steam_app_id(&game_command(&fixture.request));
    assert_no_steam_app_id(&trainer_command(&fixture.request));
}

#[test]
fn invalid_or_zero_steam_app_id_is_not_exported() {
    for bogus in ["0", "000", "12a", " 1 2 ", "1234567890123"] {
        let mut fixture = steam_game_fixture(UmuPreference::Proton);
        fixture.request.runtime.steam_app_id = bogus.to_string();
        let _path = no_umu_on_path();

        assert_no_steam_app_id(&game_command(&fixture.request));
        assert_no_steam_app_id(&trainer_command(&fixture.request));
    }
}

#[test]
fn custom_env_vars_override_the_derived_steam_app_id() {
    let mut fixture = steam_game_fixture(UmuPreference::Proton);
    fixture.request.custom_env_vars = BTreeMap::from([
        ("SteamAppId".to_string(), "111".to_string()),
        ("SteamGameId".to_string(), "222".to_string()),
    ]);
    let _path = no_umu_on_path();

    for command in [
        game_command(&fixture.request),
        trainer_command(&fixture.request),
    ] {
        assert_eq!(env(&command, "SteamAppId").as_deref(), Some("111"));
        assert_eq!(env(&command, "SteamGameId").as_deref(), Some("222"));
        assert_eq!(
            env(&command, "STEAM_COMPAT_APP_ID").as_deref(),
            Some(APP_ID)
        );
    }
}

// --- YAN-2828: umu-run ---------------------------------------------------

#[test]
fn umu_game_gets_a_umu_gameid_that_maps_to_the_steam_app_id() {
    let fixture = steam_game_fixture(UmuPreference::Umu);
    let _path = umu_on_path();

    let command = game_command(&fixture.request);

    assert!(program(&command).ends_with("/umu-run"));
    assert_eq!(env(&command, "GAMEID").as_deref(), Some("umu-2322010"));
    assert_eq!(env(&command, "STORE"), None);
    assert_steam_app_id_exported(&command, APP_ID);
}

#[test]
fn umu_trainer_gets_a_umu_gameid_that_maps_to_the_steam_app_id() {
    let fixture = steam_game_fixture(UmuPreference::Umu);
    let _path = umu_on_path();

    let command = trainer_command(&fixture.request);

    assert!(program(&command).ends_with("/umu-run"));
    assert_eq!(env(&command, "GAMEID").as_deref(), Some("umu-2322010"));
    assert_eq!(env(&command, "STORE"), None);
    assert_steam_app_id_exported(&command, APP_ID);
}

#[test]
fn umu_gameid_maps_a_steam_app_id_resolution_from_the_resolver() {
    let mut fixture = steam_game_fixture(UmuPreference::Umu);
    fixture.request.resolved_umu_game_id = Some(UmuGameIdResolution {
        game_id: APP_ID.to_string(),
        store: Some("steam".to_string()),
        source: UmuGameIdResolutionSource::SteamAppId,
        lookup_key: None,
        fetched_at: None,
        expires_at: None,
        error_category: None,
    });
    let _path = umu_on_path();

    for command in [
        game_command(&fixture.request),
        trainer_command(&fixture.request),
    ] {
        assert_eq!(env(&command, "GAMEID").as_deref(), Some("umu-2322010"));
        assert_eq!(env(&command, "STORE"), None);
    }
}

#[test]
fn umu_keeps_an_explicit_gameid_override() {
    let mut fixture = steam_game_fixture(UmuPreference::Umu);
    fixture.request.runtime.umu_game_id = "umu-custom".to_string();
    let _path = umu_on_path();

    for command in [
        game_command(&fixture.request),
        trainer_command(&fixture.request),
    ] {
        assert_eq!(env(&command, "GAMEID").as_deref(), Some("umu-custom"));
        assert_steam_app_id_exported(&command, APP_ID);
    }
}

#[test]
fn umu_without_a_steam_app_id_keeps_umu_0() {
    let mut fixture = steam_game_fixture(UmuPreference::Umu);
    fixture.request.runtime.steam_app_id.clear();
    let _path = umu_on_path();

    let command = game_command(&fixture.request);
    assert_eq!(env(&command, "GAMEID").as_deref(), Some("umu-0"));
    assert_no_steam_app_id(&command);
}

// --- YAN-2829: compat-data root on the umu path --------------------------

#[test]
fn umu_game_gets_the_compat_data_root_as_wineprefix() {
    let fixture = steam_game_fixture(UmuPreference::Umu);
    let _path = umu_on_path();

    let command = game_command(&fixture.request);

    let root = path_str(&fixture.compat_root);
    assert_eq!(env(&command, "WINEPREFIX").as_deref(), Some(root.as_str()));
    assert_eq!(
        env(&command, "STEAM_COMPAT_DATA_PATH").as_deref(),
        Some(root.as_str())
    );
}

#[test]
fn umu_trainer_gets_the_compat_data_root_as_wineprefix() {
    let fixture = steam_game_fixture(UmuPreference::Umu);
    let _path = umu_on_path();

    let command = trainer_command(&fixture.request);

    let root = path_str(&fixture.compat_root);
    assert_eq!(env(&command, "WINEPREFIX").as_deref(), Some(root.as_str()));
    assert_eq!(
        env(&command, "STEAM_COMPAT_DATA_PATH").as_deref(),
        Some(root.as_str())
    );
}

#[test]
fn umu_maps_a_configured_pfx_path_to_its_compat_data_root() {
    let mut fixture = steam_game_fixture(UmuPreference::Umu);
    fixture.request.runtime.prefix_path = path_str(&fixture.pfx());
    let _path = umu_on_path();

    let root = path_str(&fixture.compat_root);
    for command in [
        game_command(&fixture.request),
        trainer_command(&fixture.request),
    ] {
        assert_eq!(env(&command, "WINEPREFIX").as_deref(), Some(root.as_str()));
    }
}

#[test]
fn direct_proton_keeps_the_real_pfx_as_wineprefix() {
    let fixture = steam_game_fixture(UmuPreference::Proton);
    let _path = no_umu_on_path();

    let pfx = path_str(&fixture.pfx());
    let root = path_str(&fixture.compat_root);
    for command in [
        game_command(&fixture.request),
        trainer_command(&fixture.request),
    ] {
        assert_eq!(env(&command, "WINEPREFIX").as_deref(), Some(pfx.as_str()));
        assert_eq!(
            env(&command, "STEAM_COMPAT_DATA_PATH").as_deref(),
            Some(root.as_str())
        );
    }
}

#[test]
fn umu_standalone_prefix_without_pfx_is_unchanged() {
    let mut fixture = steam_game_fixture(UmuPreference::Umu);
    let standalone = fixture.compat_root.parent().unwrap().join("standalone");
    fs::create_dir_all(standalone.join("drive_c")).expect("standalone prefix");
    fixture.request.runtime.prefix_path = path_str(&standalone);
    let _path = umu_on_path();

    let expected = path_str(&standalone);
    let command = game_command(&fixture.request);
    assert_eq!(
        env(&command, "WINEPREFIX").as_deref(),
        Some(expected.as_str())
    );
}

#[test]
fn custom_wineprefix_still_wins_on_the_umu_path() {
    let mut fixture = steam_game_fixture(UmuPreference::Umu);
    fixture.request.custom_env_vars =
        BTreeMap::from([("WINEPREFIX".to_string(), "/custom/prefix".to_string())]);
    let _path = umu_on_path();

    for command in [
        game_command(&fixture.request),
        trainer_command(&fixture.request),
    ] {
        assert_eq!(
            env(&command, "WINEPREFIX").as_deref(),
            Some("/custom/prefix")
        );
    }
}

#[test]
fn custom_steam_app_id_reaches_umu_through_the_gameid() {
    let mut fixture = steam_game_fixture(UmuPreference::Umu);
    fixture.request.custom_env_vars =
        BTreeMap::from([("SteamAppId".to_string(), "287700".to_string())]);
    let _path = umu_on_path();

    for command in [
        game_command(&fixture.request),
        trainer_command(&fixture.request),
    ] {
        assert_eq!(env(&command, "GAMEID").as_deref(), Some("umu-287700"));
        assert_eq!(env(&command, "SteamAppId").as_deref(), Some("287700"));
    }
}

#[test]
fn explicit_gameid_override_beats_a_custom_steam_app_id() {
    let mut fixture = steam_game_fixture(UmuPreference::Umu);
    fixture.request.runtime.umu_game_id = "umu-custom".to_string();
    fixture.request.custom_env_vars =
        BTreeMap::from([("SteamAppId".to_string(), "287700".to_string())]);
    let _path = umu_on_path();

    let command = game_command(&fixture.request);
    assert_eq!(env(&command, "GAMEID").as_deref(), Some("umu-custom"));
}

#[test]
fn steam_trainer_request_carries_the_steam_app_id() {
    let mut fixture = steam_game_fixture(UmuPreference::Umu);
    fixture.request.method = crate::launch::METHOD_STEAM_APPLAUNCH.to_string();
    fixture.request.runtime.steam_app_id.clear();
    fixture.request.steam.app_id = "287700".to_string();
    fixture.request.steam.compatdata_path = path_str(&fixture.compat_root);
    fixture.request.steam.proton_path = fixture.request.runtime.proton_path.clone();
    fixture.request.launch_trainer_only = true;
    let _path = umu_on_path();

    let command = crate::launch::script_runner::build_steam_trainer_command(
        &fixture.request,
        test_trainer_log_path(),
    )
    .expect("flatpak steam trainer command");

    assert!(!program(&command).ends_with("umu-run"), "umu is forced off");
    assert_steam_app_id_exported(&command, "287700");
    let pfx = path_str(&fixture.pfx());
    assert_eq!(env(&command, "WINEPREFIX").as_deref(), Some(pfx.as_str()));
}

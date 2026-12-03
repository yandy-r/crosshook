//! Which runner a `proton_run` Steam game and its trainer get under each umu
//! preference (YAN-2841).
//!
//! umu-protonfixes (GE-Proton, UMU-Proton) picks the fix module from `UMU_ID`
//! (umu-run sets it to `GAMEID`), else `SteamAppId`, and applies it only under
//! the `waitforexitandrun` verb. Under umu-launcher 1.4.4 a Steam game gets
//! either its app ID (`GAMEID=umu-<id>`, `gamefixes-umu`) or its
//! `gamefixes-steam/<id>` fix (bare numeric GAMEID, app ID `0`), never both. So
//! under `Auto` a Steam game in a Steam compatdata prefix, on a Proton that
//! ships protonfixes, runs on direct Proton with `waitforexitandrun` and the
//! numeric `SteamAppId`; its trainer follows. Valve Proton keeps umu-run.

use std::collections::BTreeMap;

use tokio::process::Command;

use super::steam_app_identity::{
    assert_steam_app_id_exported, env, game_command, path_str, program, steam_game_fixture,
    trainer_command, umu_on_path, Fixture, APP_ID,
};
use crate::launch::LaunchRequest;
use crate::settings::UmuPreference;

/// [`steam_game_fixture`] on a Proton that ships protonfixes (GE-Proton,
/// UMU-Proton): a `protonfixes` directory next to the `proton` script.
fn ge_proton_fixture(preference: UmuPreference) -> Fixture {
    let fixture = steam_game_fixture(preference);
    let proton_dir = std::path::Path::new(&fixture.request.runtime.proton_path)
        .parent()
        .expect("proton dir")
        .to_path_buf();
    std::fs::create_dir_all(proton_dir.join("protonfixes")).expect("protonfixes dir");
    fixture
}

fn args(command: &Command) -> Vec<String> {
    command
        .as_std()
        .get_args()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect()
}

/// Direct Proton with `verb`, the numeric app ID, no umu variables and Steam's
/// real `pfx` as `WINEPREFIX`.
fn assert_direct_proton(command: &Command, request: &LaunchRequest, verb: &str) {
    assert_eq!(program(command), request.runtime.proton_path);
    assert_eq!(args(command).first().map(String::as_str), Some(verb));
    assert_steam_app_id_exported(command, APP_ID);
    for key in ["GAMEID", "STORE", "PROTON_VERB", "PROTONPATH", "UMU_ID"] {
        assert_eq!(env(command, key), None, "{key}");
    }
}

fn assert_umu(command: &Command) {
    assert!(
        program(command).ends_with("umu-run"),
        "{}",
        program(command)
    );
    assert_eq!(
        env(command, "GAMEID").as_deref(),
        Some(format!("umu-{APP_ID}").as_str())
    );
}

#[test]
fn auto_runs_a_steam_compatdata_game_on_direct_proton_with_waitforexitandrun() {
    let fixture = ge_proton_fixture(UmuPreference::Auto);
    let _path = umu_on_path();

    let command = game_command(&fixture.request);

    assert_direct_proton(&command, &fixture.request, "waitforexitandrun");
    assert_eq!(env(&command, "WINEPREFIX"), Some(path_str(&fixture.pfx())));
    assert_eq!(
        env(&command, "STEAM_COMPAT_DATA_PATH"),
        Some(path_str(&fixture.compat_root))
    );
}

#[test]
fn auto_runs_the_trainer_of_a_steam_compatdata_game_on_direct_proton_too() {
    let fixture = ge_proton_fixture(UmuPreference::Auto);
    let _path = umu_on_path();

    let command = trainer_command(&fixture.request);

    assert_direct_proton(&command, &fixture.request, "run");
    assert_eq!(env(&command, "WINEPREFIX"), Some(path_str(&fixture.pfx())));
}

#[test]
fn auto_treats_a_configured_pfx_path_like_its_compat_data_root() {
    let mut fixture = ge_proton_fixture(UmuPreference::Auto);
    fixture.request.runtime.prefix_path = path_str(&fixture.pfx());
    let _path = umu_on_path();

    assert_direct_proton(
        &game_command(&fixture.request),
        &fixture.request,
        "waitforexitandrun",
    );
    assert_direct_proton(&trainer_command(&fixture.request), &fixture.request, "run");
}

#[test]
fn explicit_umu_preference_still_uses_umu_run() {
    let fixture = ge_proton_fixture(UmuPreference::Umu);
    let _path = umu_on_path();

    let game = game_command(&fixture.request);
    assert_umu(&game);
    assert_eq!(
        env(&game, "PROTON_VERB").as_deref(),
        Some("waitforexitandrun")
    );
    assert!(args(&game).iter().all(|arg| arg != "waitforexitandrun"));

    let trainer = trainer_command(&fixture.request);
    assert_umu(&trainer);
    assert_eq!(env(&trainer, "PROTON_VERB").as_deref(), Some("runinprefix"));
}

#[test]
fn auto_keeps_umu_for_an_explicit_umu_game_id() {
    let mut fixture = ge_proton_fixture(UmuPreference::Auto);
    fixture.request.runtime.umu_game_id = "umu-custom".to_string();
    let _path = umu_on_path();

    for command in [
        game_command(&fixture.request),
        trainer_command(&fixture.request),
    ] {
        assert!(program(&command).ends_with("umu-run"));
        assert_eq!(env(&command, "GAMEID").as_deref(), Some("umu-custom"));
    }
}

#[test]
fn auto_keeps_umu_for_a_custom_gameid() {
    let mut fixture = ge_proton_fixture(UmuPreference::Auto);
    fixture.request.custom_env_vars =
        BTreeMap::from([("GAMEID".to_string(), "umu-custom".to_string())]);
    let _path = umu_on_path();

    for command in [
        game_command(&fixture.request),
        trainer_command(&fixture.request),
    ] {
        assert!(program(&command).ends_with("umu-run"));
        assert_eq!(env(&command, "GAMEID").as_deref(), Some("umu-custom"));
    }
}

#[test]
fn auto_keeps_umu_for_a_prefix_outside_steam_compatdata() {
    let mut fixture = ge_proton_fixture(UmuPreference::Auto);
    let standalone = fixture
        .compat_root
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("prefixes/game");
    std::fs::create_dir_all(standalone.join("drive_c")).expect("standalone prefix");
    fixture.request.runtime.prefix_path = path_str(&standalone);
    let _path = umu_on_path();

    assert_umu(&game_command(&fixture.request));
    assert_umu(&trainer_command(&fixture.request));
}

#[test]
fn auto_keeps_umu_on_a_proton_without_protonfixes() {
    let fixture = steam_game_fixture(UmuPreference::Auto);
    let _path = umu_on_path();

    assert_umu(&game_command(&fixture.request));
    assert_umu(&trainer_command(&fixture.request));
}

#[test]
fn auto_keeps_umu_without_a_steam_app_id() {
    let mut fixture = ge_proton_fixture(UmuPreference::Auto);
    fixture.request.runtime.steam_app_id.clear();
    let _path = umu_on_path();

    let command = game_command(&fixture.request);
    assert!(program(&command).ends_with("umu-run"));
    assert_eq!(env(&command, "GAMEID").as_deref(), Some("umu-0"));
}

#[test]
fn auto_uses_a_custom_steam_app_id_for_the_direct_proton_choice() {
    let mut fixture = ge_proton_fixture(UmuPreference::Auto);
    fixture.request.runtime.steam_app_id.clear();
    fixture.request.custom_env_vars =
        BTreeMap::from([("SteamAppId".to_string(), "70".to_string())]);
    let _path = umu_on_path();

    let command = game_command(&fixture.request);
    assert_eq!(program(&command), fixture.request.runtime.proton_path);
    assert_eq!(env(&command, "SteamAppId").as_deref(), Some("70"));
    assert_eq!(env(&command, "GAMEID"), None);
}

#[test]
fn custom_env_vars_still_win_on_the_auto_direct_proton_path() {
    let mut fixture = ge_proton_fixture(UmuPreference::Auto);
    fixture.request.custom_env_vars = BTreeMap::from([
        ("SteamGameId".to_string(), "4242".to_string()),
        ("WINEPREFIX".to_string(), "/custom/prefix".to_string()),
    ]);
    let _path = umu_on_path();

    let command = game_command(&fixture.request);
    assert_eq!(program(&command), fixture.request.runtime.proton_path);
    assert_eq!(env(&command, "SteamAppId").as_deref(), Some(APP_ID));
    assert_eq!(env(&command, "SteamGameId").as_deref(), Some("4242"));
    assert_eq!(
        env(&command, "WINEPREFIX").as_deref(),
        Some("/custom/prefix")
    );
}

#[test]
fn proton_preference_game_uses_waitforexitandrun_and_trainer_uses_run() {
    let fixture = ge_proton_fixture(UmuPreference::Proton);
    let _path = umu_on_path();

    assert_direct_proton(
        &game_command(&fixture.request),
        &fixture.request,
        "waitforexitandrun",
    );
    assert_direct_proton(&trainer_command(&fixture.request), &fixture.request, "run");
}

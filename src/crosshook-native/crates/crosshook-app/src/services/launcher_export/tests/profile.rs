//! Classic parity of the profile helpers (`deriveLauncherName`,
//! `buildLauncherExportRequest`, `canExport`, the metadata rows) and the
//! service calls over a saved profile.

use std::fs;

use crosshook_core::profile::GameProfile;
use crosshook_core::settings::UmuPreference;

use super::super::{
    build_profile_request, derive_launcher_name, profile_facts, request_can_export, PreviewFile,
};
use super::helpers::{Harness, Metadata};

fn profile() -> GameProfile {
    let mut profile = GameProfile::default();
    profile.launch.method = "proton_run".into();
    profile.trainer.path = " /t/Fling Trainer.exe ".into();
    profile.runtime.prefix_path = " /pfx ".into();
    profile.runtime.proton_path = "/proton/proton".into();
    profile.steam.app_id = "42".into();
    profile
}

#[test]
fn the_launcher_name_falls_back_like_classic() {
    let mut p = profile();
    p.steam.launcher.display_name = " Elden Ring - Trainer ".into();
    assert_eq!(derive_launcher_name(&p), "Elden Ring");
    p.steam.launcher.display_name = String::new();
    p.game.name = " Elden ".into();
    assert_eq!(derive_launcher_name(&p), "Elden");
    p.game.name = String::new();
    assert_eq!(derive_launcher_name(&p), "Fling Trainer");
    p.trainer.path = "C:\\games\\x - Trainer.exe".into();
    assert_eq!(derive_launcher_name(&p), "x");
    p.trainer.path = String::new();
    assert_eq!(derive_launcher_name(&p), "steam-42-trainer");
    p.steam.app_id = String::new();
    assert_eq!(derive_launcher_name(&p), "crosshook-trainer");
}

#[test]
fn requests_trim_like_classic_and_pick_paths_by_method() {
    let mut p = profile();
    p.steam.compatdata_path = "/compat".into();
    p.steam.proton_path = "/sproton".into();
    let request = build_profile_request(
        &p,
        " Game ",
        "proton_run",
        " N ",
        " /s ",
        " /h ",
        UmuPreference::Umu,
    );
    assert_eq!(request.launcher_name, "N");
    assert_eq!(request.trainer_path, "/t/Fling Trainer.exe");
    assert_eq!(request.prefix_path, "/pfx");
    assert_eq!(request.profile_name.as_deref(), Some("Game"));
    assert_eq!(request.steam_client_install_path, "/s");
    assert_eq!(request.umu_preference, UmuPreference::Umu);
    assert!(request_can_export(&request));

    let steam = build_profile_request(&p, "", "steam_applaunch", "N", "", "", UmuPreference::Auto);
    assert_eq!(
        (steam.prefix_path.as_str(), steam.proton_path.as_str()),
        ("/compat", "/sproton")
    );
    assert_eq!(steam.profile_name, None);

    let mut no_app = steam.clone();
    no_app.steam_app_id = String::new();
    assert!(!request_can_export(&no_app), "steam needs an app id");
    let mut proton_no_app = request;
    proton_no_app.steam_app_id = String::new();
    assert!(request_can_export(&proton_no_app));
}

#[test]
fn facts_follow_classic_rows() {
    let labels: Vec<&str> = profile_facts(&profile(), "proton_run")
        .iter()
        .map(|(l, _)| *l)
        .collect();
    assert_eq!(
        labels,
        [
            "Trainer Path",
            "Trainer Loading Mode",
            "Prefix Path",
            "Proton Path",
            "Network Isolation",
            "Trainer Gamescope",
            "Working Directory"
        ]
    );
    let steam = profile_facts(&profile(), "steam_applaunch");
    assert_eq!(steam[2], ("Steam App ID", "42".to_owned()));
    assert_eq!(steam[3], ("Compatdata Path", "Not set".to_owned()));
}

#[tokio::test]
async fn native_profiles_have_no_launcher_and_saved_ones_get_a_request() {
    let harness = Harness::new(Metadata::Disabled);
    let mut native = profile();
    native.launch.method = "native".into();
    harness.profiles.save("Native", &native).unwrap();
    let none = harness
        .service
        .profile_launcher("Native".into(), None, String::new(), harness.home_str())
        .await
        .unwrap();
    assert!(none.is_none());

    harness.profiles.save("Game", &profile()).unwrap();
    let launcher = harness
        .service
        .profile_launcher(
            "Game".into(),
            Some("Typed".into()),
            String::new(),
            harness.home_str(),
        )
        .await
        .unwrap()
        .expect("proton_run exports");
    assert_eq!(launcher.default_name, "Fling Trainer");
    assert_eq!(launcher.request.launcher_name, "Typed");
    assert_eq!(launcher.request.profile_name.as_deref(), Some("Game"));
    assert!(launcher.can_export);
}

#[tokio::test]
async fn previews_save_to_a_normalized_path_outside_crosshook_folders() {
    let harness = Harness::new(Metadata::Disabled);
    let out = harness.home.join("out");
    fs::create_dir_all(out.join("sub")).unwrap();
    let written = harness
        .service
        .save_preview(
            PreviewFile::Script,
            out.join("sub/../game-trainer.sh"),
            "#!/bin/bash\n".into(),
            false,
        )
        .await
        .unwrap();
    assert_eq!(
        written,
        fs::canonicalize(&out).unwrap().join("game-trainer.sh")
    );
    assert_eq!(fs::read_to_string(&written).unwrap(), "#!/bin/bash\n");

    // Wrong extension, an existing file without consent, and CrossHook's
    // own folders are refused.
    for (file, path, replace) in [
        (PreviewFile::DesktopEntry, out.join("x.sh"), false),
        (PreviewFile::Script, written.clone(), false),
        (
            PreviewFile::Script,
            harness.profiles.base_path.join("x.sh"),
            false,
        ),
    ] {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let error = harness
            .service
            .save_preview(file, path, "x".into(), replace)
            .await
            .unwrap_err();
        assert!(!error.message().contains('/'), "{}", error.message());
    }
    // Replacing with consent works.
    harness
        .service
        .save_preview(PreviewFile::Script, written.clone(), "y".into(), true)
        .await
        .unwrap();
    assert_eq!(fs::read_to_string(&written).unwrap(), "y");
}

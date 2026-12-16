//! Scan and import over a real fake Steam root and the shared writer.

use std::path::PathBuf;

use crosshook_core::profile::TrainerLoadingMode;
use crosshook_core::steam::{InstalledSteamGame, SteamAppSkipReason};

use super::helpers::Harness;
use crate::services::steam_library::{
    SteamLibraryImportSkipReason, SteamLibraryImportSkipped, SteamLibraryImportedProfile,
    MAX_IMPORT_APP_IDS,
};
use crate::{AppErrorKind, AppEvent, ProfileChangeReason};

fn imported(names: &[&str]) -> Option<AppEvent> {
    Some(AppEvent::ProfilesChanged {
        reason: ProfileChangeReason::Imported,
        names: names.iter().map(ToString::to_string).collect(),
        origin: None,
    })
}

fn ids(app_ids: &[&str]) -> Vec<String> {
    app_ids.iter().map(ToString::to_string).collect()
}

#[tokio::test]
async fn scan_lists_games_and_marks_existing_profiles_without_writing() {
    let mut harness = Harness::new();
    harness.install_game("1000", "Alpha Game", "Alpha");
    harness.install_game("2000", "Beta Game", "Beta");
    harness.save_profile_for("my-beta", "2000");
    let before = harness.profiles.list().unwrap();

    let scan = harness.service.scan(harness.steam_path()).await.unwrap();

    let summary: Vec<_> = scan
        .games
        .iter()
        .map(|game| {
            (
                game.app_id.as_str(),
                game.name.as_str(),
                game.existing_profile.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        summary,
        [
            ("1000", "Alpha Game", None),
            ("2000", "Beta Game", Some("my-beta"))
        ]
    );
    assert!(scan.games[0]
        .executable_path
        .as_deref()
        .unwrap()
        .ends_with("Alpha/Alpha.exe"));
    assert!(scan.games[0]
        .compatdata_path
        .ends_with("steamapps/compatdata/1000"));
    assert_eq!(harness.profiles.list().unwrap(), before);
    assert_eq!(harness.next_event().await, None);
}

#[tokio::test]
async fn scan_reports_skipped_apps() {
    let harness = Harness::new();
    harness.install_game("1000", "Alpha Game", "Alpha");
    let steamapps = harness.steam_root().join("steamapps");
    std::fs::write(
        steamapps.join("appmanifest_3000.acf"),
        "\"AppState\" { \"appid\" \"3000\" \"name\" \"Half\" \"installdir\" \"Half\" \"StateFlags\" \"2\" }",
    )
    .unwrap();

    let scan = harness.service.scan(harness.steam_path()).await.unwrap();

    assert_eq!(scan.games.len(), 1);
    assert_eq!(scan.skipped.len(), 1);
    assert_eq!(scan.skipped[0].app_id, "3000");
    assert_eq!(
        scan.skipped[0].reason,
        SteamAppSkipReason::NotFullyInstalled
    );
}

#[tokio::test]
async fn import_writes_profiles_and_publishes_one_event() {
    let mut harness = Harness::new();
    harness.install_game("1000", "Alpha Game", "Alpha");
    harness.install_game("2000", "Beta Game", "Beta");

    let result = harness
        .service
        .import(ids(&["1000", "2000"]), harness.steam_path())
        .await
        .unwrap();

    assert_eq!(
        result.imported,
        [
            SteamLibraryImportedProfile {
                app_id: "1000".into(),
                profile_name: "alpha-game".into()
            },
            SteamLibraryImportedProfile {
                app_id: "2000".into(),
                profile_name: "beta-game".into()
            },
        ]
    );
    assert!(result.skipped.is_empty());
    assert!(result.failed.is_empty());

    let alpha = harness.profiles.load("alpha-game").unwrap();
    assert_eq!(alpha.launch.method, "steam_applaunch");
    assert_eq!(alpha.steam.app_id, "1000");
    assert_eq!(alpha.game.name, "Alpha Game");
    assert!(alpha.game.executable_path.ends_with("Alpha/Alpha.exe"));
    assert_eq!(
        harness.profiles.load("beta-game").unwrap().steam.app_id,
        "2000"
    );

    assert_eq!(
        harness.next_event().await,
        imported(&["alpha-game", "beta-game"])
    );
    assert_eq!(harness.next_event().await, None);
}

#[tokio::test]
async fn import_of_an_already_imported_id_is_skipped_without_an_event() {
    let mut harness = Harness::new();
    harness.install_game("1000", "Alpha Game", "Alpha");
    harness.save_profile_for("existing", "1000");

    let result = harness
        .service
        .import(ids(&["1000"]), harness.steam_path())
        .await
        .unwrap();

    assert!(result.imported.is_empty());
    assert_eq!(
        result.skipped,
        [SteamLibraryImportSkipped {
            app_id: "1000".into(),
            reason: SteamLibraryImportSkipReason::AlreadyImported
        }]
    );
    assert_eq!(harness.profiles.list().unwrap(), ["existing"]);
    assert_eq!(harness.next_event().await, None);
}

#[tokio::test]
async fn import_of_an_unknown_id_is_skipped_not_found_without_an_event() {
    let mut harness = Harness::new();
    harness.install_game("1000", "Alpha Game", "Alpha");

    let result = harness
        .service
        .import(ids(&["9999"]), harness.steam_path())
        .await
        .unwrap();

    assert!(result.imported.is_empty());
    assert_eq!(
        result.skipped,
        [SteamLibraryImportSkipped {
            app_id: "9999".into(),
            reason: SteamLibraryImportSkipReason::NotFound
        }]
    );
    assert!(harness.profiles.list().unwrap().is_empty());
    assert_eq!(harness.next_event().await, None);
}

#[tokio::test]
async fn import_dedupes_requested_ids_and_trims_them() {
    let mut harness = Harness::new();
    harness.install_game("1000", "Alpha Game", "Alpha");

    let result = harness
        .service
        .import(ids(&["1000", " 1000 "]), harness.steam_path())
        .await
        .unwrap();

    assert_eq!(result.imported.len(), 1);
    assert_eq!(harness.next_event().await, imported(&["alpha-game"]));
}

#[tokio::test]
async fn import_rejects_an_invalid_id_before_writing_anything() {
    let mut harness = Harness::new();
    harness.install_game("1000", "Alpha Game", "Alpha");

    for bad in ["12a", "", "   "] {
        let error = harness
            .service
            .import(ids(&["1000", bad]), harness.steam_path())
            .await
            .unwrap_err();
        assert_eq!(error.kind(), AppErrorKind::Validation { field: "app_ids" });
    }
    assert!(harness.profiles.list().unwrap().is_empty());
    assert_eq!(harness.next_event().await, None);
}

#[tokio::test]
async fn import_rejects_too_many_ids() {
    let harness = Harness::new();
    let app_ids = (0..=MAX_IMPORT_APP_IDS).map(|i| i.to_string()).collect();

    let error = harness.service.import(app_ids, None).await.unwrap_err();

    assert_eq!(error.kind(), AppErrorKind::Validation { field: "app_ids" });
}

#[tokio::test]
async fn import_of_an_empty_list_is_a_no_op() {
    let mut harness = Harness::new();
    harness.install_game("1000", "Alpha Game", "Alpha");

    let result = harness
        .service
        .import(Vec::new(), harness.steam_path())
        .await
        .unwrap();

    assert_eq!(result, Default::default());
    assert!(harness.profiles.list().unwrap().is_empty());
    assert_eq!(harness.next_event().await, None);
}

#[tokio::test]
async fn import_picks_a_unique_name_on_collision() {
    let mut harness = Harness::new();
    harness.install_game("1000", "Alpha Game", "Alpha");
    harness.save_profile_for("alpha-game", "5555");

    let result = harness
        .service
        .import(ids(&["1000"]), harness.steam_path())
        .await
        .unwrap();

    assert_eq!(result.imported[0].profile_name, "alpha-game-2");
    assert_eq!(
        harness.profiles.load("alpha-game").unwrap().steam.app_id,
        "5555"
    );
    assert_eq!(harness.next_event().await, imported(&["alpha-game-2"]));
}

#[tokio::test]
async fn import_applies_settings_creation_defaults() {
    let harness = Harness::new();
    harness.install_game("1000", "Alpha Game", "Alpha");
    let mut settings = harness.settings.load().unwrap();
    settings.default_proton_path = "/opt/proton/default/proton".to_string();
    settings.default_trainer_loading_mode = "copy_to_prefix".to_string();
    harness.settings.save(&settings).unwrap();

    harness
        .service
        .import(ids(&["1000"]), harness.steam_path())
        .await
        .unwrap();

    let profile = harness.profiles.load("alpha-game").unwrap();
    assert_eq!(profile.runtime.proton_path, "/opt/proton/default/proton");
    assert_eq!(
        profile.trainer.loading_mode,
        TrainerLoadingMode::CopyToPrefix
    );
}

fn installed_game(app_id: &str, name: &str) -> InstalledSteamGame {
    InstalledSteamGame {
        app_id: app_id.to_string(),
        name: name.to_string(),
        install_dir: PathBuf::from(format!("/lib/steamapps/common/{name}")),
        library_path: PathBuf::from("/lib"),
        compatdata_path: PathBuf::from(format!("/lib/steamapps/compatdata/{app_id}")),
        proton_path: None,
        executable_path: None,
    }
}

#[tokio::test]
async fn writer_rechecks_ownership_under_the_lock() {
    let mut harness = Harness::new();
    harness.save_profile_for("existing", "1000");

    let commit = harness
        .writer
        .import_steam_library(vec![installed_game("1000", "Alpha Game")], vec![])
        .await
        .unwrap();

    assert!(commit.output.imported.is_empty());
    assert_eq!(
        commit.output.skipped,
        [SteamLibraryImportSkipped {
            app_id: "1000".into(),
            reason: SteamLibraryImportSkipReason::AlreadyImported
        }]
    );
    assert_eq!(harness.profiles.list().unwrap(), ["existing"]);
    assert_eq!(harness.next_event().await, None);
}

#[tokio::test]
async fn concurrent_imports_of_the_same_id_import_it_once() {
    let mut harness = Harness::new();
    harness.install_game("1000", "Alpha Game", "Alpha");
    let service = harness.service.clone();

    let (first, second) = tokio::join!(
        service.import(ids(&["1000"]), harness.steam_path()),
        service.import(ids(&["1000"]), harness.steam_path()),
    );
    let (first, second) = (first.unwrap(), second.unwrap());

    assert_eq!(first.imported.len() + second.imported.len(), 1);
    let skipped: Vec<_> = first.skipped.iter().chain(&second.skipped).collect();
    assert_eq!(skipped.len(), 1);
    assert_eq!(
        skipped[0].reason,
        SteamLibraryImportSkipReason::AlreadyImported
    );
    assert_eq!(harness.profiles.list().unwrap(), ["alpha-game"]);
    assert_eq!(harness.next_event().await, imported(&["alpha-game"]));
    assert_eq!(harness.next_event().await, None);
}

#[tokio::test]
async fn import_records_a_config_revision_for_each_imported_profile() {
    let harness = Harness::new();
    harness.install_game("1000", "Alpha Game", "Alpha");

    harness
        .service
        .import(ids(&["1000"]), harness.steam_path())
        .await
        .unwrap();

    let history = harness
        .writer
        .config_history("alpha-game".to_string(), None)
        .await
        .unwrap();
    assert_eq!(history.len(), 1);
}

/// YAN-3553: a Steam import records its own source, so health does not mark
/// the profile as a community import.
#[tokio::test]
async fn import_records_the_steam_import_source() {
    let harness = Harness::new();
    harness.install_game("1000", "Alpha Game", "Alpha");

    harness
        .service
        .import(ids(&["1000"]), harness.steam_path())
        .await
        .unwrap();

    assert_eq!(
        harness
            .metadata
            .query_profile_source("alpha-game")
            .unwrap()
            .as_deref(),
        Some("steam_import")
    );
}

//! Selected-profile and library-wide coverage against the per-App-ID `coverage` lookup.

use std::{fs, process::Command};

use crosshook_app::{services::profiles::ProfileWriter, services::umu::UmuService, EventBus};
use crosshook_core::{
    metadata::MetadataStore,
    profile::{GameProfile, ProfileStore},
    settings::SettingsStore,
    umu_database::CsvCoverage,
};

#[test]
fn profile_coverage_matches_classic_for_the_same_csv() {
    const SUBPROCESS: &str = "CROSSHOOK_UMU_COVERAGE_TEST_CHILD";
    let temp = tempfile::tempdir().unwrap();
    // The child inherits an isolated XDG path without mutating this test process's environment.
    if std::env::var_os(SUBPROCESS).is_none() {
        let csv_dir = temp.path().join("crosshook");
        fs::create_dir(&csv_dir).unwrap();
        fs::write(
            csv_dir.join("umu-database.csv"),
            "TITLE,STORE,CODENAME,UMU_ID\nFixture Game,gog,1990000001,umu-9990001\n",
        )
        .unwrap();
        let child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "profile_coverage_matches_classic_for_the_same_csv",
            ])
            .env(SUBPROCESS, "1")
            .env("XDG_DATA_HOME", temp.path())
            .env_remove("FLATPAK_ID")
            .output()
            .unwrap();
        assert!(
            child.status.success(),
            "{}{}",
            String::from_utf8_lossy(&child.stdout),
            String::from_utf8_lossy(&child.stderr)
        );
        return;
    }

    let profiles = ProfileStore::with_base_path(temp.path().join("profiles"));
    let mut covered = GameProfile::default();
    covered.runtime.umu_game_id = "9990001".to_owned();
    covered.steam.app_id = "9990002".to_owned();
    profiles.save("Covered", &covered).unwrap();
    let mut missing = GameProfile::default();
    missing.steam.app_id = "9990002".to_owned();
    profiles.save("Missing", &missing).unwrap();
    profiles.save("Unknown", &GameProfile::default()).unwrap();

    let metadata = MetadataStore::open_in_memory().unwrap();
    let settings = SettingsStore::with_base_path(temp.path().to_owned());
    let writer = ProfileWriter::new(
        profiles,
        metadata.clone(),
        settings.clone(),
        EventBus::default(),
    );
    let umu = UmuService::new(metadata, settings);
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            let found = umu.coverage(Some("9990001".to_owned())).await.unwrap();
            let missing = umu.coverage(Some("9990002".to_owned())).await.unwrap();
            assert_eq!(found, CsvCoverage::Found);
            assert_eq!(missing, CsvCoverage::Missing);
            assert_eq!(
                umu.profile_coverage(&writer, Some("Covered".to_owned()))
                    .await
                    .unwrap(),
                vec![("Covered".to_owned(), found)]
            );
            let mut all = umu.profile_coverage(&writer, None).await.unwrap();
            all.sort_unstable_by(|left, right| left.0.cmp(&right.0));
            assert_eq!(
                all,
                vec![
                    ("Covered".to_owned(), found),
                    ("Missing".to_owned(), missing),
                    ("Unknown".to_owned(), CsvCoverage::Unknown),
                ]
            );
            let database = umu.database_snapshot().await.unwrap().unwrap();
            assert!(database.downloaded);
            assert_eq!(database.entries, 1);
        });
}

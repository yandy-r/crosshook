//! YAN-1496: a launch whose Steam manifest cannot be found keeps the recorded
//! build baseline and is not reported as a game update.

use std::fs;

use crosshook_core::metadata::hash_trainer_file;

use super::super::snapshot::record_success_effects;
use super::helpers::{Harness, Metadata};
use super::snapshot::{make_ctx, seed_profile, PROFILE};

#[tokio::test]
async fn missing_manifest_keeps_the_build_baseline_and_reports_matched() {
    let harness = Harness::new(Metadata::Enabled);
    let profile_id = seed_profile(&harness.metadata, PROFILE);

    let trainer_path = harness.root.path().join("trainer.exe");
    fs::write(&trainer_path, b"trainer-v1").unwrap();
    harness
        .metadata
        .upsert_version_snapshot(
            &profile_id,
            "12345",
            Some("100"),
            None,
            hash_trainer_file(&trainer_path).as_deref(),
            None,
            "matched",
        )
        .unwrap();

    // A Steam root with no `appmanifest_12345.acf`.
    let steam_root = harness.root.path().join("steam");
    fs::create_dir_all(steam_root.join("steamapps")).unwrap();

    let ctx = make_ctx(
        &harness,
        Some(PROFILE.to_string()),
        "12345".to_string(),
        steam_root.to_string_lossy().into_owned(),
        Some(trainer_path.to_string_lossy().into_owned()),
    );
    record_success_effects(&ctx).await;

    let snapshots = harness
        .metadata
        .load_version_snapshots_for_profiles()
        .unwrap();
    let snapshot = snapshots
        .iter()
        .find(|row| row.profile_id == profile_id)
        .expect("the launch writes a snapshot");
    assert_eq!(snapshot.status, "matched");
    assert_eq!(snapshot.steam_build_id.as_deref(), Some("100"));
}

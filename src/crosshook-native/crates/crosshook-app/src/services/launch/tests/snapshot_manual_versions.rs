//! Manual version carry-over on launch snapshots (YAN-3269): a launch keeps
//! the trainer version set by hand while the trainer file is unchanged, and
//! the game version while the Steam build is unchanged.

use std::fs;

use crosshook_core::metadata::{hash_trainer_file, MetadataStore, VersionSnapshotRow};

use super::super::snapshot::record_success_effects;
use super::super::types::SessionContext;
use super::helpers::{Harness, Metadata};
use super::snapshot::{make_ctx, seed_profile, write_manifest, PROFILE};

/// A Steam client library with a ready (`StateFlags` 4) manifest for app
/// `12345` at build `12345`, and a trainer file, for the manual-version
/// carry-over tests (YAN-3269).
struct ManualVersionFixture {
    profile_id: String,
    trainer_path: std::path::PathBuf,
    ctx: SessionContext,
}

fn manual_version_fixture(harness: &Harness) -> ManualVersionFixture {
    let profile_id = seed_profile(&harness.metadata, PROFILE);
    let steam_root = harness.root.path().join("steam");
    write_manifest(&steam_root, "12345", 4);
    fs::create_dir_all(steam_root.join("config")).unwrap();
    let trainer_path = harness.root.path().join("trainer.exe");
    fs::write(&trainer_path, b"trainer-v1").unwrap();

    // An earlier launch recorded the build and trainer hash, and the user
    // then set the trainer version by hand (game version from an import).
    harness
        .metadata
        .upsert_version_snapshot(
            &profile_id,
            "12345",
            Some("12345"),
            None,
            hash_trainer_file(&trainer_path).as_deref(),
            Some("1.0.4"),
            "matched",
        )
        .unwrap();
    harness
        .metadata
        .record_trainer_version(&profile_id, "2.1")
        .unwrap();

    let ctx = make_ctx(
        harness,
        Some(PROFILE.to_string()),
        "12345".to_string(),
        steam_root.to_string_lossy().into_owned(),
        Some(trainer_path.to_string_lossy().into_owned()),
    );
    ManualVersionFixture {
        profile_id,
        trainer_path,
        ctx,
    }
}

/// The latest snapshot as both the single-profile reader (Trainer tab,
/// version check, startup scan) and the bulk reader (Library badge) see it.
fn latest_from_both_readers(metadata: &MetadataStore, profile_id: &str) -> VersionSnapshotRow {
    let single = metadata
        .lookup_latest_version_snapshot(profile_id)
        .unwrap()
        .expect("a snapshot exists");
    let bulk = metadata.load_version_snapshots_for_profiles().unwrap();
    let bulk = bulk
        .iter()
        .find(|row| row.profile_id == profile_id)
        .expect("the bulk reader returns the profile");
    assert_eq!(bulk.id, single.id, "both readers agree on the latest row");
    single
}

#[tokio::test]
async fn launch_keeps_the_manual_trainer_and_game_versions_when_nothing_changed() {
    let harness = Harness::new(Metadata::Enabled);
    let fixture = manual_version_fixture(&harness);
    let before = latest_from_both_readers(&harness.metadata, &fixture.profile_id);

    record_success_effects(&fixture.ctx).await;

    let row = latest_from_both_readers(&harness.metadata, &fixture.profile_id);
    assert_ne!(row.id, before.id, "the launch writes a new snapshot");
    assert_eq!(row.status, "matched");
    assert_eq!(row.steam_build_id.as_deref(), Some("12345"));
    assert_eq!(row.trainer_version.as_deref(), Some("2.1"));
    assert_eq!(row.human_game_ver.as_deref(), Some("1.0.4"));
}

#[tokio::test]
async fn launch_drops_the_manual_trainer_version_when_the_trainer_changed() {
    let harness = Harness::new(Metadata::Enabled);
    let fixture = manual_version_fixture(&harness);
    fs::write(&fixture.trainer_path, b"trainer-v2").unwrap();

    record_success_effects(&fixture.ctx).await;

    let row = latest_from_both_readers(&harness.metadata, &fixture.profile_id);
    assert_eq!(row.status, "trainer_changed");
    assert_eq!(row.trainer_version, None, "the old version may be stale");
    assert_eq!(
        row.human_game_ver.as_deref(),
        Some("1.0.4"),
        "the build did not change"
    );
}

#[tokio::test]
async fn launch_drops_the_game_version_when_the_build_changed() {
    let harness = Harness::new(Metadata::Enabled);
    let fixture = manual_version_fixture(&harness);
    let steam_root = harness.root.path().join("steam");
    fs::write(
        steam_root.join("steamapps/appmanifest_12345.acf"),
        "\"AppState\"\n{\n  \"appid\" \"12345\"\n  \"buildid\" \"99999\"\n  \"StateFlags\" \"4\"\n}\n",
    )
    .unwrap();

    record_success_effects(&fixture.ctx).await;

    let row = latest_from_both_readers(&harness.metadata, &fixture.profile_id);
    assert_eq!(row.status, "game_updated");
    assert_eq!(row.steam_build_id.as_deref(), Some("99999"));
    assert_eq!(
        row.human_game_ver, None,
        "the old game version may be stale"
    );
    assert_eq!(
        row.trainer_version.as_deref(),
        Some("2.1"),
        "the trainer file did not change"
    );
}

#[tokio::test]
async fn first_launch_after_a_manual_set_without_a_recorded_hash_keeps_nothing_stale() {
    // Set before any launch: the row has no build and no trainer hash, so
    // the launch cannot tell whether the trainer file is the same one.
    let harness = Harness::new(Metadata::Enabled);
    let profile_id = seed_profile(&harness.metadata, PROFILE);
    let trainer_path = harness.root.path().join("trainer.exe");
    fs::write(&trainer_path, b"trainer-v1").unwrap();
    harness
        .metadata
        .record_trainer_version(&profile_id, "2.1")
        .unwrap();

    let ctx = make_ctx(
        &harness,
        Some(PROFILE.to_string()),
        String::new(),
        String::new(),
        Some(trainer_path.to_string_lossy().into_owned()),
    );
    record_success_effects(&ctx).await;

    let row = latest_from_both_readers(&harness.metadata, &profile_id);
    assert_eq!(row.trainer_version, None);
    assert!(row.trainer_file_hash.is_some());
}

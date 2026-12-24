//! YAN-1491: which writes keep a profile's identity (its `profile_id`, and
//! with it launches, favorite and config history) and which start a new one.

use std::fs;

use crosshook_core::profile::GameProfile;

use super::helpers::{home, revision_sources, steam_profile, Harness, Metadata};
use crate::WriteOrigin;

fn id(harness: &Harness, name: &str) -> String {
    harness.metadata.lookup_profile_id(name).unwrap().unwrap()
}

fn launch(harness: &Harness, name: &str) {
    harness
        .metadata
        .record_launch_started(Some(name), "native", None)
        .unwrap();
}

fn launches(harness: &Harness, name: &str) -> usize {
    harness
        .metadata
        .query_launch_history_for_profile(name, 50)
        .unwrap()
        .len()
}

async fn save(harness: &Harness, name: &str) {
    harness
        .writer
        .save(name.to_string(), steam_profile(&home(harness)))
        .await
        .unwrap();
}

/// A profile `a` with a launch, a favorite mark and one config revision.
async fn harness_with_used_profile() -> Harness {
    let harness = Harness::new(Metadata::Enabled);
    save(&harness, "a").await;
    launch(&harness, "a");
    harness
        .writer
        .set_favorite("a".to_string(), true)
        .await
        .unwrap();
    assert_eq!(launches(&harness, "a"), 1);
    harness
}

/// Duplicates `a` and returns the copy's name.
async fn duplicate_a(harness: &Harness) -> String {
    let commit = harness.writer.duplicate("a".to_string()).await.unwrap();
    commit.into_output().name
}

fn remove_file(harness: &Harness, name: &str) {
    fs::remove_file(harness.profiles.base_path.join(format!("{name}.toml"))).unwrap();
}

/// `name` carries nothing over from the profile that had the name before.
fn assert_fresh(harness: &Harness, name: &str, old_id: &str) {
    assert_ne!(id(harness, name), old_id);
    assert_eq!(launches(harness, name), 0);
    assert_eq!(revision_sources(&harness.metadata, name).len(), 1);
    assert!(!harness
        .metadata
        .list_favorite_profiles()
        .unwrap()
        .contains(&name.to_string()));
}

#[tokio::test]
async fn a_profile_saved_under_a_deleted_name_starts_fresh() {
    let harness = harness_with_used_profile().await;
    let old_id = id(&harness, "a");
    harness.writer.delete("a".to_string()).await.unwrap();

    save(&harness, "a").await;

    assert_fresh(&harness, "a", &old_id);
}

#[tokio::test]
async fn a_profile_created_after_an_outside_delete_starts_fresh() {
    let harness = harness_with_used_profile().await;
    let old_id = id(&harness, "a");
    remove_file(&harness, "a");

    harness
        .writer
        .create("a".to_string(), steam_profile(&home(&harness)))
        .await
        .unwrap();

    assert_fresh(&harness, "a", &old_id);
}

#[tokio::test]
async fn a_duplicate_under_a_deleted_copy_name_starts_fresh() {
    let harness = Harness::new(Metadata::Enabled);
    save(&harness, "a").await;
    let first = duplicate_a(&harness).await;
    launch(&harness, &first);
    let old_id = id(&harness, &first);
    harness.writer.delete(first.clone()).await.unwrap();

    let second = duplicate_a(&harness).await;

    assert_eq!(second, first);
    assert_fresh(&harness, &second, &old_id);
}

#[tokio::test]
async fn a_rename_onto_a_name_whose_file_is_gone_keeps_the_renamed_profile() {
    let harness = harness_with_used_profile().await;
    save(&harness, "b").await;
    launch(&harness, "b");
    launch(&harness, "b");
    let b_id = id(&harness, "b");
    remove_file(&harness, "a");

    harness
        .writer
        .rename("b".to_string(), "a".to_string())
        .await
        .unwrap();

    assert_eq!(id(&harness, "a"), b_id);
    assert_eq!(launches(&harness, "a"), 2);
    assert_eq!(launches(&harness, "b"), 0);
}

/// The file was missing at one startup, so the census tombstoned the row, and
/// is back while the app runs. Saving it must not cut it off its metadata.
#[tokio::test]
async fn saving_a_returned_profile_keeps_its_identity() {
    let harness = harness_with_used_profile().await;
    let old_id = id(&harness, "a");
    let path = harness.profiles.base_path.join("a.toml");
    let toml = fs::read(&path).unwrap();
    remove_file(&harness, "a");
    harness
        .metadata
        .sync_profiles_from_store(&harness.profiles)
        .unwrap();
    assert_eq!(harness.metadata.lookup_profile_id("a").unwrap(), None);
    fs::write(&path, toml).unwrap();

    save(&harness, "a").await;

    assert_eq!(id(&harness, "a"), old_id);
    assert_eq!(launches(&harness, "a"), 1);
}

#[tokio::test]
async fn keep_mine_after_a_delete_brings_the_same_profile_back() {
    let harness = harness_with_used_profile().await;
    let old_id = id(&harness, "a");
    harness.writer.delete("a".to_string()).await.unwrap();

    let origin = WriteOrigin::new(1, 1);
    harness
        .writer
        .save_checked_with_origin("a".to_string(), origin, None, true, |_| {
            GameProfile::default()
        })
        .await
        .unwrap();

    assert_eq!(id(&harness, "a"), old_id);
    assert_eq!(launches(&harness, "a"), 1);
}

/// Classic autosaves an open profile with a plain `save`. When its file
/// vanished while the app runs, that save brings the same profile back.
#[tokio::test]
async fn saving_an_open_profile_after_an_outside_delete_keeps_its_identity() {
    let harness = harness_with_used_profile().await;
    let old_id = id(&harness, "a");
    remove_file(&harness, "a");

    save(&harness, "a").await;

    assert_eq!(id(&harness, "a"), old_id);
    assert_eq!(launches(&harness, "a"), 1);
}

/// `a.toml` was moved to `b.toml` outside the app, so `b` has no metadata row.
/// Renaming it back must not cut `a` off its metadata.
#[tokio::test]
async fn renaming_a_profile_without_a_row_leaves_the_target_row_alone() {
    let harness = harness_with_used_profile().await;
    let old_id = id(&harness, "a");
    let dir = &harness.profiles.base_path;
    fs::rename(dir.join("a.toml"), dir.join("b.toml")).unwrap();

    harness
        .writer
        .rename("b".to_string(), "a".to_string())
        .await
        .unwrap();

    assert_eq!(id(&harness, "a"), old_id);
    assert_eq!(launches(&harness, "a"), 1);
}

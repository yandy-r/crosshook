use std::path::{Path, PathBuf};

use crosshook_core::metadata::{MetadataStore, SyncSource};
use crosshook_core::offline::OfflineReadinessReport;
use crosshook_core::profile::health::HealthIssueSeverity;
use crosshook_core::profile::{GameProfile, ProfileStore};

use super::OfflineService;
use crate::AppErrorKind;

/// Saves profile `name` with a real trainer file under `root`.
fn save_profile_with_trainer(profiles: &ProfileStore, root: &Path, name: &str) -> GameProfile {
    let trainer = root.join(format!("{name}-trainer.exe"));
    std::fs::write(&trainer, b"trainer-bytes").unwrap();
    let mut profile = GameProfile::default();
    profile.trainer.path = trainer.to_string_lossy().into_owned();
    profiles.save(name, &profile).unwrap();
    profile
}

fn observe(metadata: &MetadataStore, name: &str, profile: &GameProfile) {
    metadata
        .observe_profile_write(
            name,
            profile,
            &PathBuf::from(format!("/profiles/{name}.toml")),
            SyncSource::AppWrite,
            None,
        )
        .unwrap();
}

fn hash_verified(report: &OfflineReadinessReport) -> bool {
    report
        .checks
        .iter()
        .any(|c| c.field == "trainer_hash_valid" && matches!(c.severity, HealthIssueSeverity::Info))
}

#[tokio::test]
async fn disabled_metadata_store_still_scores_readiness_marked_uncached() {
    let root = tempfile::tempdir().unwrap();
    let profiles = ProfileStore::with_base_path(root.path().join("profiles"));
    save_profile_with_trainer(&profiles, root.path(), "alpha");
    save_profile_with_trainer(&profiles, root.path(), "beta");
    let service = OfflineService::new(profiles, MetadataStore::disabled());

    let single = service.check_readiness("alpha".into()).await.unwrap();
    assert_eq!(single.profile_name, "alpha");
    assert!(single.uncached);
    assert!(hash_verified(&single));

    let batch = service.batch_readiness().await.unwrap();
    let names: Vec<_> = batch.iter().map(|r| r.profile_name.as_str()).collect();
    assert_eq!(names, ["alpha", "beta"]);
    assert!(batch.iter().all(|r| r.uncached && hash_verified(r)));
}

#[tokio::test]
async fn disabled_metadata_store_still_verifies_the_trainer_hash_uncached() {
    let root = tempfile::tempdir().unwrap();
    let profiles = ProfileStore::with_base_path(root.path().join("profiles"));
    save_profile_with_trainer(&profiles, root.path(), "alpha");
    let service = OfflineService::new(profiles, MetadataStore::disabled());

    let first = service.verify_trainer_hash("alpha".into()).await.unwrap();
    let second = service.verify_trainer_hash("alpha".into()).await.unwrap();

    for result in [&first, &second] {
        assert!(result.uncached);
        assert!(!result.from_cache);
        assert_eq!(result.file_size, 13);
    }
    assert_eq!(first.hash, second.hash);
}

#[tokio::test]
async fn disabled_metadata_store_still_reports_a_missing_profile() {
    let root = tempfile::tempdir().unwrap();
    let service = OfflineService::new(
        ProfileStore::with_base_path(root.path().join("profiles")),
        MetadataStore::disabled(),
    );

    let check = service.check_readiness("ghost".into()).await.unwrap_err();
    let verify = service
        .verify_trainer_hash("ghost".into())
        .await
        .unwrap_err();

    for error in [check, verify] {
        assert_ne!(error.kind(), AppErrorKind::Unavailable);
    }
    assert!(service.batch_readiness().await.unwrap().is_empty());
}

#[tokio::test]
async fn enabled_metadata_store_scores_readiness_and_caches_the_hash() {
    let root = tempfile::tempdir().unwrap();
    let profiles = ProfileStore::with_base_path(root.path().join("profiles"));
    let metadata = MetadataStore::open_in_memory().unwrap();
    let profile = save_profile_with_trainer(&profiles, root.path(), "alpha");
    observe(&metadata, "alpha", &profile);
    let service = OfflineService::new(profiles, metadata);

    let single = service.check_readiness("alpha".into()).await.unwrap();
    assert!(!single.uncached);
    assert!(hash_verified(&single));
    let batch = service.batch_readiness().await.unwrap();
    assert_eq!(batch.len(), 1);
    assert!(!batch[0].uncached);

    // The readiness check above already stored the baseline.
    let verify = service.verify_trainer_hash("alpha".into()).await.unwrap();
    assert!(!verify.uncached);
    assert!(verify.from_cache);
}

#[tokio::test]
async fn host_mount_trainer_hash_path_reuses_readiness_baseline() {
    let root = tempfile::tempdir().unwrap();
    let profiles = ProfileStore::with_base_path(root.path().join("profiles"));
    let metadata = MetadataStore::open_in_memory().unwrap();
    let mut profile = save_profile_with_trainer(&profiles, root.path(), "alpha");
    profile.trainer.path = format!("/run/host{}", profile.trainer.path);
    profiles.save("alpha", &profile).unwrap();
    observe(&metadata, "alpha", &profile);
    let service = OfflineService::new(profiles, metadata);

    let report = service.check_readiness("alpha".into()).await.unwrap();
    assert!(hash_verified(&report));
    let verified = service.verify_trainer_hash("alpha".into()).await.unwrap();
    assert!(verified.from_cache);
    assert!(!verified.uncached);
}

#[tokio::test]
async fn enabled_metadata_store_without_a_profile_id_scores_uncached() {
    let root = tempfile::tempdir().unwrap();
    let profiles = ProfileStore::with_base_path(root.path().join("profiles"));
    save_profile_with_trainer(&profiles, root.path(), "unindexed");
    let service = OfflineService::new(profiles, MetadataStore::open_in_memory().unwrap());

    let single = service.check_readiness("unindexed".into()).await.unwrap();
    let batch = service.batch_readiness().await.unwrap();
    let verify = service
        .verify_trainer_hash("unindexed".into())
        .await
        .unwrap();

    assert!(single.uncached && hash_verified(&single));
    assert_eq!(batch.len(), 1);
    assert!(batch[0].uncached);
    assert!(verify.uncached && !verify.from_cache);
}

#[tokio::test]
async fn disabled_metadata_store_reports_a_missing_trainer_file_as_not_found() {
    let root = tempfile::tempdir().unwrap();
    let profiles = ProfileStore::with_base_path(root.path().join("profiles"));
    let mut profile = GameProfile::default();
    profile.trainer.path = root.path().join("gone.exe").to_string_lossy().into_owned();
    profiles.save("alpha", &profile).unwrap();
    let service = OfflineService::new(profiles, MetadataStore::disabled());

    let error = service
        .verify_trainer_hash("alpha".into())
        .await
        .unwrap_err();

    assert_eq!(error.kind(), AppErrorKind::NotFound);
    assert_eq!(error.message(), "trainer file missing or unreadable");
}

#[tokio::test]
async fn verify_trainer_hash_rejects_empty_trainer_path() {
    let root = tempfile::tempdir().unwrap();
    let profiles = ProfileStore::with_base_path(root.path().join("profiles"));
    let metadata = MetadataStore::open_in_memory().unwrap();
    let profile = GameProfile::default();
    profiles.save("sample", &profile).unwrap();
    observe(&metadata, "sample", &profile);
    let service = OfflineService::new(profiles, metadata);

    let error = service
        .verify_trainer_hash("sample".into())
        .await
        .unwrap_err();

    assert_eq!(
        error.kind(),
        AppErrorKind::Validation {
            field: "trainer_path"
        }
    );
    assert_eq!(error.message(), "trainer path is empty");
}

#[test]
fn trainer_type_catalog_returns_the_global_entries() {
    let root = tempfile::tempdir().unwrap();
    let service = OfflineService::new(
        ProfileStore::with_base_path(root.path().join("profiles")),
        MetadataStore::disabled(),
    );

    let entries = service.trainer_type_catalog();

    assert!(!entries.is_empty());
    assert_eq!(
        entries.len(),
        crosshook_core::offline::global_trainer_type_catalog()
            .entries()
            .len()
    );
}

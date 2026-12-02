use crosshook_core::metadata::{MetadataStore, UmuGameIdCacheCounts, UmuGameIdCacheRow};
use crosshook_core::settings::SettingsStore;
use crosshook_core::umu_database::CsvCoverage;

use super::super::UmuService;

#[tokio::test]
async fn missing_and_blank_app_ids_have_unknown_coverage() {
    let dir = tempfile::tempdir().unwrap();
    let service = UmuService::new(
        MetadataStore::open_in_memory().expect("metadata"),
        SettingsStore::with_base_path(dir.path().to_owned()),
    );

    for app_id in [None, Some(String::new()), Some(" \t\n ".to_owned())] {
        assert!(matches!(
            service.coverage(app_id).await.expect("coverage"),
            CsvCoverage::Unknown
        ));
    }
}

#[tokio::test]
async fn clear_gameid_cache_returns_deleted_row_count() {
    let metadata = MetadataStore::open_in_memory().expect("metadata");
    for (app_id, umu_id) in [("10", "umu-10"), ("20", "umu-20")] {
        let row =
            UmuGameIdCacheRow::found("steam", app_id, umu_id, None, "2026-10-28T00:00:00Z", None)
                .expect("cache row");
        metadata
            .put_umu_gameid_cache_entry(&row)
            .expect("seed cache");
    }
    let dir = tempfile::tempdir().unwrap();
    let service = UmuService::new(
        metadata.clone(),
        SettingsStore::with_base_path(dir.path().to_owned()),
    );

    assert_eq!(service.clear_gameid_cache().await.expect("clear cache"), 2);
    for app_id in ["10", "20"] {
        assert!(metadata
            .get_stale_umu_gameid_cache_entry("steam", app_id)
            .expect("read cache")
            .is_none());
    }
    assert_eq!(service.clear_gameid_cache().await.expect("empty cache"), 0);
}

#[tokio::test]
async fn confirmed_clear_checks_all_counts_and_deletes_the_rows() {
    let dir = tempfile::tempdir().unwrap();
    let metadata = MetadataStore::with_path(&dir.path().join("metadata.db")).unwrap();
    let service = UmuService::new(
        metadata.clone(),
        SettingsStore::with_base_path(dir.path().to_owned()),
    );
    let date = "2026-10-28T00:00:00Z";
    let found = UmuGameIdCacheRow::found("steam", "10", "umu-10", None, date, None).unwrap();
    metadata.put_umu_gameid_cache_entry(&found).unwrap();
    let before = service.gameid_cache_counts().await.unwrap();
    let missing = UmuGameIdCacheRow::missing("steam", "20", None, date, None).unwrap();
    metadata.put_umu_gameid_cache_entry(&missing).unwrap();
    let error = UmuGameIdCacheRow::error("steam", "30", "timeout", date, None).unwrap();
    metadata.put_umu_gameid_cache_entry(&error).unwrap();

    assert_eq!(
        service
            .clear_confirmed_gameid_cache(before)
            .await
            .unwrap_err()
            .kind(),
        crate::AppErrorKind::Conflict
    );
    let counts = service.gameid_cache_counts().await.unwrap();
    assert_eq!(
        counts,
        UmuGameIdCacheCounts {
            hits: 1,
            misses: 1,
            errors: 1
        }
    );
    assert_eq!(
        service.clear_confirmed_gameid_cache(counts).await.unwrap(),
        3
    );
    assert_eq!(
        service.gameid_cache_counts().await.unwrap(),
        UmuGameIdCacheCounts::default()
    );
}

#[test]
fn profile_app_id_follows_classic_precedence() {
    use super::super::coverage::coverage_app_id;
    use crosshook_core::profile::GameProfile;

    let mut profile = GameProfile::default();
    assert_eq!(coverage_app_id(&profile), "");
    profile.runtime.steam_app_id = " 10 ".to_owned();
    assert_eq!(coverage_app_id(&profile), "10");
    profile.steam.app_id = " 20 ".to_owned();
    assert_eq!(coverage_app_id(&profile), "20");
    profile.runtime.umu_game_id = " 30 ".to_owned();
    assert_eq!(coverage_app_id(&profile), "30");
    profile.runtime.umu_game_id = " \t ".to_owned();
    assert_eq!(coverage_app_id(&profile), "20");
}

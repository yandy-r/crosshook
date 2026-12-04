use crosshook_core::metadata::MetadataStore;
use crosshook_core::protondb::{
    ProtonDbEndpoints, ProtonDbEnvVarSuggestion, ProtonDbLookupResult, ProtonDbLookupState,
    ProtonDbRecommendationGroup, ProtonDbTier, SuggestionStatus,
};

use super::super::ProtonDbService;
use super::helpers::Harness;
use crate::AppErrorKind;

#[tokio::test]
async fn lookup_and_suggestions_preserve_cached_data() {
    let harness = Harness::new(MetadataStore::open_in_memory().unwrap());
    harness.profile(true);
    harness.seed_cache("123", false);
    let lookup = harness.service.lookup(" 123 ".into(), false).await.unwrap();
    assert_eq!(lookup.state, ProtonDbLookupState::Ready);
    let cache = lookup.cache.unwrap();
    assert!(cache.from_cache);
    assert!(!cache.is_stale);
    let suggestions = harness
        .service
        .suggestions("123".into(), "Game".into(), false)
        .await
        .unwrap();
    assert_eq!(suggestions.tier, ProtonDbTier::Gold);
    assert_eq!(suggestions.total_reports, 12);
    assert!(!suggestions.is_stale);
}

#[tokio::test]
async fn disabled_metadata_keeps_empty_lookup_and_suggestions_usable() {
    let harness = Harness::new(MetadataStore::disabled());
    harness.profile(false);
    assert_eq!(
        harness.service.lookup("  ".into(), false).await.unwrap(),
        ProtonDbLookupResult::default()
    );
    let result = harness
        .service
        .suggestions("  ".into(), "Game".into(), false)
        .await
        .unwrap();
    assert!(result.catalog_suggestions.is_empty());
    assert!(result.env_var_suggestions.is_empty());
    assert_eq!(result.tier, ProtonDbTier::Unknown);
}

#[tokio::test]
async fn stale_cache_falls_back_when_live_lookup_fails() {
    let mut harness = Harness::new(MetadataStore::open_in_memory().unwrap());
    // Core's URL rule refuses a loopback origin, so the live lookup fails
    // before any request.
    harness.service = harness
        .service
        .with_endpoints(ProtonDbEndpoints::with_base("http://127.0.0.1:9"));
    let app_id = "123";
    harness.seed_cache(app_id, true);
    let result = harness.service.lookup(app_id.into(), false).await.unwrap();
    assert_eq!(result.state, ProtonDbLookupState::Stale);
    let cache = result.cache.unwrap();
    assert!(cache.from_cache && cache.is_stale && cache.is_offline);
    assert_eq!(result.snapshot.unwrap().tier, ProtonDbTier::Gold);
}

#[tokio::test]
async fn non_decimal_app_id_is_rejected_before_cache_or_network() {
    let harness = Harness::new(MetadataStore::open_in_memory().unwrap());
    let app_id = "invalid app id";
    harness.seed_cache(app_id, true);
    let result = harness.service.lookup(app_id.into(), false).await.unwrap();
    assert_eq!(result, ProtonDbLookupResult::default());
}

#[tokio::test]
async fn dismiss_preserves_validation_texts_and_thirty_day_retention_without_eviction() {
    let harness = Harness::new(MetadataStore::open_in_memory().unwrap());
    let empty = harness
        .service
        .dismiss_suggestion("  ".into(), "123".into(), "key".into())
        .await
        .unwrap_err();
    assert_eq!(
        empty.kind(),
        AppErrorKind::Validation {
            field: "profile_name"
        }
    );
    assert_eq!(empty.message(), "profile_name is required");
    harness.profile(false);
    let missing = harness
        .service
        .dismiss_suggestion("Game".into(), "123".into(), "key".into())
        .await
        .unwrap_err();
    assert_eq!(missing.kind(), AppErrorKind::NotFound);
    assert_eq!(
        missing.message(),
        "profile 'Game' has no metadata record — cannot dismiss suggestion"
    );
    harness.profile(true);
    let id = harness.metadata.lookup_profile_id("Game").unwrap().unwrap();
    harness
        .metadata
        .dismiss_suggestion(&id, "123", "old", 0)
        .unwrap();
    harness.metadata.with_sqlite_conn("expire fixture dismissal", |conn| {
        conn.execute("UPDATE suggestion_dismissals SET expires_at = '2000-01-01T00:00:00Z' WHERE suggestion_key = 'old'", []).unwrap();
        Ok(())
    }).unwrap();
    harness
        .service
        .dismiss_suggestion(" Game ".into(), "123".into(), "key".into())
        .await
        .unwrap();
    assert!(harness
        .metadata
        .get_dismissed_keys(&id, "123")
        .unwrap()
        .contains("key"));
    harness.metadata.with_sqlite_conn("inspect retained dismissals", |conn| {
        let old: i64 = conn.query_row("SELECT COUNT(*) FROM suggestion_dismissals WHERE suggestion_key = 'old'", [], |row| row.get(0)).unwrap();
        assert_eq!(old, 1);
        let days: f64 = conn.query_row("SELECT julianday(expires_at) - julianday(dismissed_at) FROM suggestion_dismissals WHERE suggestion_key = 'key'", [], |row| row.get(0)).unwrap();
        assert!((days - 30.0).abs() < 0.001);
        Ok(())
    }).unwrap();
}

#[tokio::test]
async fn a_dismissal_survives_closing_and_reopening_the_metadata_store() {
    let db_dir = tempfile::tempdir().unwrap();
    let db_path = db_dir.path().join("metadata.db");
    let harness = Harness::new(MetadataStore::with_path(&db_path).unwrap());
    harness.profile(true);
    // Two suggested variables, both cached for app 123.
    let env = |key: &str| ProtonDbEnvVarSuggestion {
        key: key.into(),
        value: "1".into(),
        source_label: "Reports".into(),
        supporting_report_count: Some(2),
    };
    harness.seed_cache_with_groups(
        "123",
        false,
        vec![ProtonDbRecommendationGroup {
            group_id: "g".into(),
            env_vars: vec![env("WINEDEBUG"), env("MY_CUSTOM_VAR")],
            ..Default::default()
        }],
    );
    harness
        .service
        .dismiss_suggestion("Game".into(), "123".into(), "WINEDEBUG".into())
        .await
        .unwrap();
    let id = harness.metadata.lookup_profile_id("Game").unwrap().unwrap();
    // Close the store (and the service over it) but keep the profile files.
    let Harness {
        _root,
        metadata,
        profiles,
        service,
    } = harness;
    drop((metadata, service));

    // A new process opens the same file: the dismissal is still there, for that
    // profile and app id only.
    let reopened = MetadataStore::with_path(&db_path).unwrap();
    let reopened_id = reopened.lookup_profile_id("Game").unwrap().unwrap();
    assert_eq!(reopened_id, id);
    assert!(reopened
        .get_dismissed_keys(&reopened_id, "123")
        .unwrap()
        .contains("WINEDEBUG"));
    assert!(reopened
        .get_dismissed_keys(&reopened_id, "456")
        .unwrap()
        .is_empty());

    // And the service built over the reopened store hides it from the suggestions.
    let service = ProtonDbService::new(reopened, profiles);
    let set = service
        .suggestions("123".into(), "Game".into(), false)
        .await
        .unwrap();
    let status = |key: &str| {
        set.env_var_suggestions
            .iter()
            .find(|item| item.key == key)
            .map(|item| item.status.clone())
    };
    assert_eq!(status("WINEDEBUG"), Some(SuggestionStatus::Dismissed));
    assert_eq!(status("MY_CUSTOM_VAR"), Some(SuggestionStatus::New));
}

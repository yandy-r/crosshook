use std::collections::HashSet;

use chrono::{Duration, Utc};
use tokio::runtime::Builder;

use super::aggregation::{
    normalize_report_feed, ProtonDbReportEntry, ProtonDbReportFeedResponse, ProtonDbReportNotes,
    ProtonDbReportResponses,
};
use super::models::{
    cache_key_for_app_id, ProtonDbCacheState, ProtonDbEnvVarSuggestion, ProtonDbLookupResult,
    ProtonDbLookupState, ProtonDbRecommendationGroup, ProtonDbSnapshot, ProtonDbTier,
};
use super::suggestions::{derive_suggestions, SuggestionStatus};
use crate::launch::catalog::OptimizationEntry;
use crate::metadata::MetadataStore;
use crate::profile::GameProfile;

fn runtime() -> tokio::runtime::Runtime {
    Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("test runtime")
}

fn lookup_result(app_id: &str) -> ProtonDbLookupResult {
    runtime().block_on(super::lookup_protondb_with_endpoints(
        &MetadataStore::disabled(),
        app_id,
        false,
        &super::ProtonDbEndpoints::default(),
    ))
}

fn feed(reports: Vec<ProtonDbReportEntry>) -> ProtonDbReportFeedResponse {
    ProtonDbReportFeedResponse { reports }
}

#[test]
fn empty_app_id_short_circuits_to_default_result() {
    let result = lookup_result("   ");

    assert_eq!(result, ProtonDbLookupResult::default());
}

#[test]
fn stale_cache_is_returned_when_live_lookup_fails() {
    let app_id = "1245620";
    let store = MetadataStore::open_in_memory().expect("open metadata store");
    let stale_payload = ProtonDbLookupResult {
        app_id: String::new(),
        state: ProtonDbLookupState::Ready,
        cache: None,
        snapshot: Some(ProtonDbSnapshot {
            app_id: String::new(),
            tier: ProtonDbTier::Gold,
            source_url: "https://www.protondb.com/app/old".to_string(),
            fetched_at: String::new(),
            ..ProtonDbSnapshot::default()
        }),
    };
    let expires_at = (Utc::now() - Duration::hours(1)).to_rfc3339();
    let payload = serde_json::to_string(&stale_payload).expect("serialize stale payload");

    store
        .put_cache_entry(
            "https://www.protondb.com/app/old",
            &cache_key_for_app_id(app_id),
            &payload,
            Some(&expires_at),
        )
        .expect("seed expired cache entry");

    // The URL rule refuses a loopback origin, so the live lookup fails
    // before any request.
    let result = runtime().block_on(super::lookup_protondb_with_endpoints(
        &store,
        app_id,
        false,
        &super::ProtonDbEndpoints::with_base("http://127.0.0.1:9"),
    ));

    let cache = result.cache.as_ref().expect("cache metadata");
    let snapshot = result.snapshot.as_ref().expect("cached snapshot");

    assert_eq!(result.app_id, app_id);
    assert_eq!(result.state, ProtonDbLookupState::Stale);
    assert_eq!(cache.cache_key, cache_key_for_app_id(app_id));
    assert!(cache.from_cache);
    assert!(cache.is_stale);
    assert!(cache.is_offline);
    assert!(!cache.fetched_at.is_empty());
    assert_eq!(snapshot.app_id, app_id);
    assert_eq!(snapshot.tier, ProtonDbTier::Gold);
    assert_eq!(snapshot.fetched_at, cache.fetched_at);
}

#[test]
fn safe_env_suggestion_parsing_accepts_supported_key_value_fragments() {
    let groups = normalize_report_feed(feed(vec![ProtonDbReportEntry {
        id: "safe-env".to_string(),
        timestamp: 1,
        responses: ProtonDbReportResponses {
            concluding_notes: String::new(),
            launch_options:
                "PROTON_USE_WINED3D=1 foo=bar BAD-NAME=2 WINEPREFIX=/tmp/prefix %command%"
                    .to_string(),
            proton_version: "9.0-4".to_string(),
            variant: String::new(),
            notes: ProtonDbReportNotes::default(),
        },
    }]));

    assert_eq!(groups.len(), 1);
    let group = &groups[0];
    assert_eq!(group.title, "Suggested environment variables");
    assert_eq!(group.env_vars.len(), 1);
    assert_eq!(group.env_vars[0].key, "PROTON_USE_WINED3D");
    assert_eq!(group.env_vars[0].value, "1");
    assert_eq!(group.env_vars[0].source_label, "Proton 9.0-4");
    assert!(group.launch_options.is_empty());
}

#[test]
fn ld_preload_is_rejected_as_env_suggestion() {
    let groups = normalize_report_feed(feed(vec![ProtonDbReportEntry {
        id: "ld-preload-test".to_string(),
        timestamp: 1,
        responses: ProtonDbReportResponses {
            launch_options: "LD_PRELOAD=/evil.so DXVK_ASYNC=1 %command%".to_string(),
            ..ProtonDbReportResponses::default()
        },
    }]));
    let keys: Vec<&str> = groups
        .iter()
        .flat_map(|g| g.env_vars.iter())
        .map(|e| e.key.as_str())
        .collect();
    assert!(!keys.contains(&"LD_PRELOAD"), "LD_PRELOAD must be blocked");
    assert!(keys.contains(&"DXVK_ASYNC"), "safe key must pass through");
}

#[test]
fn path_is_rejected_as_env_suggestion() {
    let groups = normalize_report_feed(feed(vec![ProtonDbReportEntry {
        id: "path-test".to_string(),
        timestamp: 1,
        responses: ProtonDbReportResponses {
            launch_options: "PATH=/usr/bin PROTON_USE_WINED3D=1 %command%".to_string(),
            ..ProtonDbReportResponses::default()
        },
    }]));
    let keys: Vec<&str> = groups
        .iter()
        .flat_map(|g| g.env_vars.iter())
        .map(|e| e.key.as_str())
        .collect();
    assert!(!keys.contains(&"PATH"), "PATH must be blocked");
    assert!(
        keys.contains(&"PROTON_USE_WINED3D"),
        "safe key must pass through"
    );
}

#[test]
fn ld_prefix_keys_are_rejected() {
    let groups = normalize_report_feed(feed(vec![ProtonDbReportEntry {
        id: "ld-prefix-test".to_string(),
        timestamp: 1,
        responses: ProtonDbReportResponses {
            launch_options: "LD_LIBRARY_PATH=/tmp LD_AUDIT=foo DXVK_ASYNC=1 %command%".to_string(),
            ..ProtonDbReportResponses::default()
        },
    }]));
    let keys: Vec<&str> = groups
        .iter()
        .flat_map(|g| g.env_vars.iter())
        .map(|e| e.key.as_str())
        .collect();
    assert!(
        !keys.contains(&"LD_LIBRARY_PATH"),
        "LD_LIBRARY_PATH must be blocked via prefix"
    );
    assert!(
        !keys.contains(&"LD_AUDIT"),
        "LD_AUDIT must be blocked via prefix"
    );
    assert!(keys.contains(&"DXVK_ASYNC"), "safe key must pass through");
}

#[test]
fn unsupported_raw_launch_strings_stay_copy_only() {
    let raw_launch = r#"env WINEPREFIX="/tmp/prefix" %command%"#;
    let groups = normalize_report_feed(feed(vec![ProtonDbReportEntry {
        id: "raw-launch".to_string(),
        timestamp: 2,
        responses: ProtonDbReportResponses {
            concluding_notes: String::new(),
            launch_options: raw_launch.to_string(),
            proton_version: String::new(),
            variant: String::new(),
            notes: ProtonDbReportNotes::default(),
        },
    }]));

    assert_eq!(groups.len(), 1);
    let group = &groups[0];
    assert_eq!(group.title, "Copy-only launch string");
    assert!(group.env_vars.is_empty());
    assert_eq!(group.launch_options.len(), 1);
    assert_eq!(group.launch_options[0].text, raw_launch);
    assert_eq!(group.launch_options[0].source_label, "Launch option");
    assert_eq!(group.launch_options[0].supporting_report_count, Some(1));
}

// --- Helpers for derive_suggestions tests ---

fn test_catalog_entry(id: &str, env: Vec<[String; 2]>) -> OptimizationEntry {
    OptimizationEntry {
        id: id.to_string(),
        applies_to_method: "proton_run".to_string(),
        env,
        wrappers: Vec::new(),
        conflicts_with: Vec::new(),
        required_binary: String::new(),
        label: format!("Test: {id}"),
        description: format!("Test optimization {id}"),
        help_text: String::new(),
        category: "graphics".to_string(),
        target_gpu_vendor: String::new(),
        advanced: false,
        community: false,
        applicable_methods: Vec::new(),
    }
}

fn test_lookup_with_env_vars(env_vars: Vec<(&str, &str, u32)>) -> ProtonDbLookupResult {
    ProtonDbLookupResult {
        app_id: "12345".to_string(),
        state: ProtonDbLookupState::Ready,
        cache: Some(ProtonDbCacheState {
            is_stale: false,
            ..ProtonDbCacheState::default()
        }),
        snapshot: Some(ProtonDbSnapshot {
            app_id: "12345".to_string(),
            tier: ProtonDbTier::Gold,
            total_reports: Some(100),
            recommendation_groups: vec![ProtonDbRecommendationGroup {
                group_id: "test-group".to_string(),
                env_vars: env_vars
                    .into_iter()
                    .map(|(k, v, count)| ProtonDbEnvVarSuggestion {
                        key: k.to_string(),
                        value: v.to_string(),
                        source_label: "test".to_string(),
                        supporting_report_count: Some(count),
                    })
                    .collect(),
                ..ProtonDbRecommendationGroup::default()
            }],
            ..ProtonDbSnapshot::default()
        }),
    }
}

// --- Catalog bridge tests ---

#[test]
fn catalog_match_maps_known_optimization() {
    let catalog = vec![test_catalog_entry(
        "enable_dxvk_async",
        vec![["DXVK_ASYNC".to_string(), "1".to_string()]],
    )];
    let lookup = test_lookup_with_env_vars(vec![("DXVK_ASYNC", "1", 50)]);
    let profile = GameProfile::default();
    let dismissed = HashSet::new();

    let result = derive_suggestions(&lookup, &profile, &catalog, &dismissed);

    assert_eq!(result.catalog_suggestions.len(), 1);
    assert_eq!(
        result.catalog_suggestions[0].catalog_entry_id,
        "enable_dxvk_async"
    );
    assert_eq!(result.env_var_suggestions.len(), 0);
}

#[test]
fn catalog_match_value_mismatch_stays_tier2() {
    let catalog = vec![test_catalog_entry(
        "enable_dxvk_async",
        vec![["DXVK_ASYNC".to_string(), "1".to_string()]],
    )];
    let lookup = test_lookup_with_env_vars(vec![("DXVK_ASYNC", "0", 30)]);
    let profile = GameProfile::default();
    let dismissed = HashSet::new();

    let result = derive_suggestions(&lookup, &profile, &catalog, &dismissed);

    assert_eq!(result.catalog_suggestions.len(), 0);
    assert_eq!(result.env_var_suggestions.len(), 1);
    assert_eq!(result.env_var_suggestions[0].key, "DXVK_ASYNC");
    assert_eq!(result.env_var_suggestions[0].value, "0");
}

#[test]
fn catalog_match_unmapped_key_stays_tier2() {
    let catalog = vec![test_catalog_entry(
        "some_entry",
        vec![["OTHER_KEY".to_string(), "1".to_string()]],
    )];
    let lookup = test_lookup_with_env_vars(vec![("PROTON_NO_ESYNC", "1", 20)]);
    let profile = GameProfile::default();
    let dismissed = HashSet::new();

    let result = derive_suggestions(&lookup, &profile, &catalog, &dismissed);

    assert_eq!(result.catalog_suggestions.len(), 0);
    assert_eq!(result.env_var_suggestions.len(), 1);
    assert_eq!(result.env_var_suggestions[0].key, "PROTON_NO_ESYNC");
}

// --- Status computation tests ---

#[test]
fn already_applied_when_key_matches_profile() {
    let mut profile = GameProfile::default();
    profile
        .launch
        .custom_env_vars
        .insert("PROTON_NO_ESYNC".to_string(), "1".to_string());

    let lookup = test_lookup_with_env_vars(vec![("PROTON_NO_ESYNC", "1", 40)]);
    let result = derive_suggestions(&lookup, &profile, &[], &HashSet::new());

    assert_eq!(
        result.env_var_suggestions[0].status,
        SuggestionStatus::AlreadyApplied
    );
}

#[test]
fn conflict_when_key_present_with_different_value() {
    let mut profile = GameProfile::default();
    profile
        .launch
        .custom_env_vars
        .insert("PROTON_NO_ESYNC".to_string(), "0".to_string());

    let lookup = test_lookup_with_env_vars(vec![("PROTON_NO_ESYNC", "1", 40)]);
    let result = derive_suggestions(&lookup, &profile, &[], &HashSet::new());

    assert_eq!(
        result.env_var_suggestions[0].status,
        SuggestionStatus::Conflict
    );
}

#[test]
fn new_when_key_absent() {
    let profile = GameProfile::default();
    let lookup = test_lookup_with_env_vars(vec![("PROTON_NO_ESYNC", "1", 40)]);
    let result = derive_suggestions(&lookup, &profile, &[], &HashSet::new());

    assert_eq!(result.env_var_suggestions[0].status, SuggestionStatus::New);
}

#[test]
fn dismissed_status_overrides() {
    let profile = GameProfile::default();
    let lookup = test_lookup_with_env_vars(vec![("PROTON_NO_ESYNC", "1", 40)]);
    let mut dismissed = HashSet::new();
    dismissed.insert("PROTON_NO_ESYNC".to_string());

    let result = derive_suggestions(&lookup, &profile, &[], &dismissed);

    assert_eq!(
        result.env_var_suggestions[0].status,
        SuggestionStatus::Dismissed
    );
}

// --- Sorting test ---

#[test]
fn suggestions_sorted_by_report_count_descending() {
    let lookup = test_lookup_with_env_vars(vec![
        ("VAR_A", "1", 10),
        ("VAR_B", "1", 50),
        ("VAR_C", "1", 30),
    ]);
    let profile = GameProfile::default();
    let result = derive_suggestions(&lookup, &profile, &[], &HashSet::new());

    let counts: Vec<u32> = result
        .env_var_suggestions
        .iter()
        .map(|s| s.supporting_report_count)
        .collect();
    assert_eq!(
        counts,
        vec![50, 30, 10],
        "suggestions must be sorted by report count descending"
    );
}

// --- Cross-group de-duplication tests (YAN-1515) ---

fn test_lookup_with_env_groups(groups: Vec<Vec<(&str, &str, u32)>>) -> ProtonDbLookupResult {
    let mut lookup = test_lookup_with_env_vars(Vec::new());
    let snapshot = lookup.snapshot.as_mut().expect("snapshot");
    snapshot.recommendation_groups = groups
        .into_iter()
        .enumerate()
        .map(|(index, env_vars)| ProtonDbRecommendationGroup {
            group_id: format!("supported-env-{}", index + 1),
            env_vars: env_vars
                .into_iter()
                .map(|(k, v, count)| ProtonDbEnvVarSuggestion {
                    key: k.to_string(),
                    value: v.to_string(),
                    source_label: "test".to_string(),
                    supporting_report_count: Some(count),
                })
                .collect(),
            ..ProtonDbRecommendationGroup::default()
        })
        .collect();
    lookup
}

fn env_rows(lookup: &ProtonDbLookupResult) -> Vec<(String, String, u32)> {
    derive_suggestions(lookup, &GameProfile::default(), &[], &HashSet::new())
        .env_var_suggestions
        .into_iter()
        .map(|s| (s.key, s.value, s.supporting_report_count))
        .collect()
}

#[test]
fn same_env_pair_across_groups_is_one_row_with_summed_reports() {
    let lookup = test_lookup_with_env_groups(vec![
        vec![("VAR_A", "1", 5), ("VAR_B", "1", 5)],
        vec![("VAR_A", "1", 3)],
    ]);

    assert_eq!(
        env_rows(&lookup),
        vec![
            ("VAR_A".to_string(), "1".to_string(), 8),
            ("VAR_B".to_string(), "1".to_string(), 5),
        ]
    );
}

#[test]
fn same_env_key_with_different_values_keeps_most_reported_value() {
    let lookup = test_lookup_with_env_groups(vec![
        vec![("VAR_A", "1", 4), ("VAR_B", "1", 4)],
        vec![("VAR_A", "2", 3)],
        vec![("VAR_A", "2", 2)],
    ]);

    assert_eq!(
        env_rows(&lookup),
        vec![
            ("VAR_A".to_string(), "2".to_string(), 5),
            ("VAR_B".to_string(), "1".to_string(), 4),
        ]
    );
}

#[test]
fn same_env_key_tie_keeps_first_seen_value() {
    let lookup =
        test_lookup_with_env_groups(vec![vec![("VAR_A", "1", 3)], vec![("VAR_A", "2", 3)]]);

    assert_eq!(
        env_rows(&lookup),
        vec![("VAR_A".to_string(), "1".to_string(), 3)]
    );
}

#[test]
fn feed_with_overlapping_env_sets_yields_unique_env_keys() {
    let report = |launch: &str| ProtonDbReportEntry {
        id: String::new(),
        timestamp: 0,
        responses: ProtonDbReportResponses {
            launch_options: launch.to_string(),
            ..ProtonDbReportResponses::default()
        },
    };
    let feed = ProtonDbReportFeedResponse {
        reports: vec![
            report("VAR_A=1 VAR_B=1 %command%"),
            report("VAR_A=1 VAR_B=1 %command%"),
            report("VAR_A=1 %command%"),
        ],
    };
    let mut lookup = test_lookup_with_env_vars(Vec::new());
    lookup
        .snapshot
        .as_mut()
        .expect("snapshot")
        .recommendation_groups = normalize_report_feed(feed);

    assert_eq!(
        env_rows(&lookup),
        vec![
            ("VAR_A".to_string(), "1".to_string(), 3),
            ("VAR_B".to_string(), "1".to_string(), 2),
        ]
    );
}

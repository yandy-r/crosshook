//! How a live lookup whose report-feed recommendations failed is cached.
//! Uses loopback servers only.

use std::time::Duration;

use chrono::{DateTime, Duration as ChronoDuration, Utc};
use wiremock::matchers::{method, path_regex};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::client::lookup_protondb_with;
use super::models::{
    cache_key_for_app_id, ProtonDbLookupResult, ProtonDbLookupState, ProtonDbRecommendationGroup,
    ProtonDbSnapshot, ProtonDbTier,
};
use super::ProtonDbEndpoints;
use crate::metadata::MetadataStore;
use crate::net::build_client;
use crate::net::test_support::origin_rule;

const APP_ID: &str = "1245620";
const SUMMARY: &str = r#"{"tier":"gold","total":12}"#;
const COUNTS: &str = r#"{"reports":100,"timestamp":1700000000}"#;
const DEGRADED_GROUP_ID: &str = "report-feed-unavailable";

async fn lookup(store: &MetadataStore, server: &MockServer) -> ProtonDbLookupResult {
    let rule = origin_rule(&server.uri());
    let client = build_client(Duration::from_secs(5), rule.clone()).unwrap();
    lookup_protondb_with(
        store,
        APP_ID,
        true,
        &ProtonDbEndpoints::with_base(&server.uri()),
        Some(&client),
        rule.as_ref(),
    )
    .await
}

async fn respond(server: &MockServer, route: &str, status: u16, body: &str) {
    Mock::given(method("GET"))
        .and(path_regex(route))
        .respond_with(ResponseTemplate::new(status).set_body_string(body))
        .mount(server)
        .await;
}

/// The summary succeeds and the counts request fails with a 5xx.
async fn server_with_failing_report_feed() -> MockServer {
    let server = MockServer::start().await;
    respond(&server, r"^/api/v1/reports/summaries/", 200, SUMMARY).await;
    respond(&server, r"^/data/counts\.json$", 503, "").await;
    server
}

fn ttl_of(result: &ProtonDbLookupResult) -> ChronoDuration {
    let cache = result.cache.as_ref().expect("cache state");
    let parse = |value: &str| DateTime::parse_from_rfc3339(value).unwrap();
    parse(cache.expires_at.as_deref().expect("expires_at")) - parse(&cache.fetched_at)
}

fn group_ids(result: &ProtonDbLookupResult) -> Vec<String> {
    result
        .snapshot
        .as_ref()
        .expect("snapshot")
        .recommendation_groups
        .iter()
        .map(|group| group.group_id.clone())
        .collect()
}

fn cached_payload(store: &MetadataStore) -> Option<ProtonDbLookupResult> {
    store
        .get_cache_entry(&cache_key_for_app_id(APP_ID))
        .unwrap()
        .map(|payload| serde_json::from_str(&payload).unwrap())
}

#[tokio::test]
async fn transient_report_feed_failure_is_cached_briefly_when_nothing_is_cached() {
    let store = MetadataStore::open_in_memory().unwrap();
    let server = server_with_failing_report_feed().await;

    let result = lookup(&store, &server).await;

    assert_eq!(result.state, ProtonDbLookupState::Ready);
    assert_eq!(group_ids(&result), [DEGRADED_GROUP_ID]);
    assert_eq!(ttl_of(&result), ChronoDuration::minutes(10));
    let cached = cached_payload(&store).expect("a brief cache row keeps tier data");
    assert_eq!(group_ids(&cached), [DEGRADED_GROUP_ID]);
}

#[tokio::test]
async fn transient_report_feed_failure_keeps_the_previous_cache_row() {
    let store = MetadataStore::open_in_memory().unwrap();
    let good = ProtonDbLookupResult {
        app_id: APP_ID.to_string(),
        state: ProtonDbLookupState::Ready,
        cache: None,
        snapshot: Some(ProtonDbSnapshot {
            tier: ProtonDbTier::Platinum,
            recommendation_groups: vec![ProtonDbRecommendationGroup {
                group_id: "env-good".to_string(),
                ..ProtonDbRecommendationGroup::default()
            }],
            fetched_at: Utc::now().to_rfc3339(),
            ..ProtonDbSnapshot::default()
        }),
    };
    let expires_at = (Utc::now() + ChronoDuration::hours(1)).to_rfc3339();
    store
        .put_cache_entry(
            "https://www.protondb.com/app/1245620",
            &cache_key_for_app_id(APP_ID),
            &serde_json::to_string(&good).unwrap(),
            Some(&expires_at),
        )
        .unwrap();
    let server = server_with_failing_report_feed().await;

    let result = lookup(&store, &server).await;

    assert_eq!(group_ids(&result), [DEGRADED_GROUP_ID]);
    let cached = cached_payload(&store).expect("previous row is kept");
    assert_eq!(group_ids(&cached), ["env-good"]);
}

#[tokio::test]
async fn missing_report_feed_is_cached_for_the_full_ttl() {
    let store = MetadataStore::open_in_memory().unwrap();
    let server = MockServer::start().await;
    respond(&server, r"^/api/v1/reports/summaries/", 200, SUMMARY).await;
    respond(&server, r"^/data/counts\.json$", 200, COUNTS).await;
    respond(&server, r"^/data/reports/", 404, "").await;

    let result = lookup(&store, &server).await;

    assert_eq!(group_ids(&result), [DEGRADED_GROUP_ID]);
    assert_eq!(ttl_of(&result), ChronoDuration::hours(6));
    assert!(cached_payload(&store).is_some());
}

//! Fetch-boundary policy for ProtonDB: app id validation, URL and redirect
//! rules, and streamed body limits. Uses loopback servers only.

use std::time::Duration;

use reqwest::Url;
use wiremock::matchers::{method, path, path_regex};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::client::lookup_protondb_with;
use super::fetch::{
    is_protondb_url, report_feed_id, COUNTS_MAX_BYTES, REPORT_FEED_MAX_BYTES, SUMMARY_MAX_BYTES,
};
use super::models::{cache_key_for_app_id, normalize_app_id, ProtonDbLookupState, ProtonDbTier};
use super::{lookup_protondb_with_endpoints, ProtonDbEndpoints};
use crate::metadata::MetadataStore;
use crate::net::build_client;
use crate::net::test_support::origin_rule;

const SUMMARY: &str = r#"{"tier":"gold","total":12}"#;
const COUNTS: &str = r#"{"reports":100,"timestamp":1700000000}"#;
const FEED: &str = r#"{"reports":[]}"#;

async fn lookup_against(server: &MockServer, app_id: &str) -> super::ProtonDbLookupResult {
    let rule = origin_rule(&server.uri());
    let client = build_client(Duration::from_secs(5), rule.clone()).unwrap();
    lookup_protondb_with(
        &MetadataStore::open_in_memory().unwrap(),
        app_id,
        true,
        &ProtonDbEndpoints::with_base(&server.uri()),
        Some(&client),
        rule.as_ref(),
    )
    .await
}

async fn mount(server: &MockServer, route: &str, body: impl Into<Vec<u8>>) {
    Mock::given(method("GET"))
        .and(path_regex(route))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(body.into()))
        .mount(server)
        .await;
}

#[test]
fn app_ids_must_be_bounded_positive_ascii_decimals() {
    assert_eq!(normalize_app_id(" 1245620 "), Some("1245620".to_string()));
    assert_eq!(normalize_app_id("10"), Some("10".to_string()));
    for bad in [
        "",
        "   ",
        "0",
        "000",
        "-1",
        "+1",
        "12a",
        "1.5",
        "1 2",
        "../1",
        "1/../../x",
        "١٢٣",
        "1234567890123",
        "invalid app id",
        "0012",
        "01245620",
    ] {
        assert_eq!(normalize_app_id(bad), None, "{bad:?}");
    }
}

#[test]
fn protondb_url_rule_accepts_only_https_www_protondb_on_the_default_port() {
    for good in [
        "https://www.protondb.com/api/v1/reports/summaries/1245620.json",
        "https://www.protondb.com:443/data/counts.json",
        "https://WWW.PROTONDB.COM/app/1",
    ] {
        assert!(is_protondb_url(&Url::parse(good).unwrap()), "{good}");
    }
    for bad in [
        "http://www.protondb.com/data/counts.json",
        "https://www.protondb.com:8443/data/counts.json",
        "https://user@www.protondb.com/data/counts.json",
        "https://protondb.com/data/counts.json",
        "https://cdn.protondb.com/data/counts.json",
        "https://www.protondb.com.evil.test/data/counts.json",
        "https://www.protondb.com./data/counts.json",
        "https://127.0.0.1/data/counts.json",
    ] {
        assert!(!is_protondb_url(&Url::parse(bad).unwrap()), "{bad}");
    }
}

#[test]
fn report_feed_id_wraps_instead_of_overflowing_on_hostile_counts() {
    // app_id * (reports % timestamp) overflows i64 without wrapping.
    let id = report_feed_id(999_999_999_999, i64::MAX - 1, i64::MAX, 1);
    assert!(id >= 0);
}

#[tokio::test]
async fn invalid_app_id_never_reads_cache_or_network() {
    let store = MetadataStore::open_in_memory().unwrap();
    let app_id = "1/../../x";
    store
        .put_cache_entry(
            "https://www.protondb.com/app/x",
            &cache_key_for_app_id(app_id),
            "{}",
            None,
        )
        .unwrap();

    let result =
        lookup_protondb_with_endpoints(&store, app_id, false, &ProtonDbEndpoints::default()).await;

    assert_eq!(result, super::ProtonDbLookupResult::default());
}

#[tokio::test]
async fn non_protondb_endpoints_are_rejected_before_any_request() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_string(SUMMARY))
        .expect(0)
        .mount(&server)
        .await;

    let result = lookup_protondb_with_endpoints(
        &MetadataStore::open_in_memory().unwrap(),
        "1245620",
        true,
        &ProtonDbEndpoints::with_base(&server.uri()),
    )
    .await;

    assert_eq!(result.state, ProtonDbLookupState::Unavailable);
}

#[tokio::test]
async fn allowed_endpoints_produce_a_ready_snapshot() {
    let server = MockServer::start().await;
    mount(
        &server,
        r"^/api/v1/reports/summaries/1245620\.json$",
        SUMMARY,
    )
    .await;
    mount(&server, r"^/data/counts\.json$", COUNTS).await;
    mount(&server, r"^/data/reports/all-devices/app/\d+\.json$", FEED).await;

    let result = lookup_against(&server, "1245620").await;

    assert_eq!(result.state, ProtonDbLookupState::Ready);
    let snapshot = result.snapshot.unwrap();
    assert_eq!(snapshot.tier, ProtonDbTier::Gold);
    assert!(snapshot.source_url.ends_with("/app/1245620"));
}

#[tokio::test]
async fn oversized_summary_fails_the_live_lookup() {
    let server = MockServer::start().await;
    mount(
        &server,
        r"^/api/v1/reports/summaries/",
        vec![b' '; SUMMARY_MAX_BYTES + 1],
    )
    .await;

    let result = lookup_against(&server, "1245620").await;

    assert_eq!(result.state, ProtonDbLookupState::Unavailable);
}

#[tokio::test]
async fn oversized_counts_or_feed_degrade_recommendations_only() {
    for (counts, feed) in [
        (vec![b' '; COUNTS_MAX_BYTES + 1], FEED.as_bytes().to_vec()),
        (
            COUNTS.as_bytes().to_vec(),
            vec![b' '; REPORT_FEED_MAX_BYTES + 1],
        ),
    ] {
        let server = MockServer::start().await;
        mount(&server, r"^/api/v1/reports/summaries/", SUMMARY).await;
        mount(&server, r"^/data/counts\.json$", counts).await;
        mount(&server, r"^/data/reports/", feed).await;

        let result = lookup_against(&server, "1245620").await;

        assert_eq!(result.state, ProtonDbLookupState::Ready);
        let groups = result.snapshot.unwrap().recommendation_groups;
        assert_eq!(groups.len(), 1, "a degraded notice replaces report data");
    }
}

#[tokio::test]
async fn summary_redirect_off_the_rule_is_not_followed() {
    let target = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_string(SUMMARY))
        .expect(0)
        .mount(&target)
        .await;
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/reports/summaries/1245620.json"))
        .respond_with(
            ResponseTemplate::new(302)
                .insert_header("location", format!("{}/summary.json", target.uri())),
        )
        .mount(&server)
        .await;

    let result = lookup_against(&server, "1245620").await;

    assert_eq!(result.state, ProtonDbLookupState::Unavailable);
}

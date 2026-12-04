//! Fetch-boundary policy for external search: the source URL rule,
//! redirects and the streamed body cap. Uses loopback servers only.

use std::time::Duration;

use wiremock::matchers::method;
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::cache::load_cached_rss_row;
use super::fetch::{build_fetch_url, fetch_and_cache_search, fetch_and_cache_search_with};
use super::{DiscoveryError, MAX_RESPONSE_BYTES};
use crate::discovery::models::fling_default_source;
use crate::metadata::MetadataStore;
use crate::net::test_support::{chunked_server, origin_rule};
use crate::net::{build_client, UrlRule};

const RSS: &str = r#"<?xml version="1.0"?><rss version="2.0"><channel>
    <item><title>Elden Ring Trainer</title><link>https://flingtrainer.com/trainer/elden-ring-trainer/</link></item>
    </channel></rss>"#;

fn client(rule: UrlRule) -> reqwest::Client {
    build_client(Duration::from_secs(5), rule).unwrap()
}

fn test_store() -> MetadataStore {
    MetadataStore::open_in_memory().expect("in-memory store")
}

fn cached_rows(store: &MetadataStore, key: &str) -> bool {
    load_cached_rss_row(store, key, true).is_some()
}

#[tokio::test]
async fn plain_http_source_is_rejected_before_any_request() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200))
        .expect(0)
        .mount(&server)
        .await;
    let store = test_store();
    let url = format!("{}/?s=elden&feed=rss2", server.uri());

    let error = fetch_and_cache_search(&store, &url, "k").await.unwrap_err();

    assert!(matches!(error, DiscoveryError::DisallowedUrl), "{error}");
    assert!(!cached_rows(&store, "k"));
}

#[tokio::test]
async fn private_https_sources_are_rejected_before_any_request() {
    let store = test_store();
    for url in [
        "https://127.0.0.1:9/?s=x",
        "https://localhost/?s=x",
        "https://192.168.0.10/?s=x",
        "https://169.254.169.254/?s=x",
        "https://user:pw@flingtrainer.com/?s=x",
    ] {
        let error = fetch_and_cache_search(&store, url, "k").await.unwrap_err();
        assert!(
            matches!(error, DiscoveryError::DisallowedUrl),
            "{url}: {error}"
        );
    }
}

#[tokio::test]
async fn allowed_source_is_fetched_parsed_and_cached() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(RSS, "application/rss+xml"))
        .expect(1)
        .mount(&server)
        .await;
    let store = test_store();
    let rule = origin_rule(&server.uri());

    let items = fetch_and_cache_search_with(
        &store,
        &client(rule.clone()),
        rule.as_ref(),
        &server.uri(),
        "k",
    )
    .await
    .unwrap();

    assert_eq!(items.len(), 1);
    assert!(cached_rows(&store, "k"));
}

#[tokio::test]
async fn redirect_off_the_rule_is_not_followed_or_cached() {
    let target = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(RSS, "application/rss+xml"))
        .expect(0)
        .mount(&target)
        .await;
    let origin = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(302).insert_header("location", target.uri()))
        .mount(&origin)
        .await;
    let store = test_store();
    let rule = origin_rule(&origin.uri());

    let error = fetch_and_cache_search_with(
        &store,
        &client(rule.clone()),
        rule.as_ref(),
        &origin.uri(),
        "k",
    )
    .await
    .unwrap_err();

    assert!(matches!(error, DiscoveryError::DisallowedUrl), "{error}");
    assert!(!cached_rows(&store, "k"));
}

#[tokio::test]
async fn undeclared_oversized_body_is_capped_while_streaming() {
    // Twice the cap, never declared up front.
    let chunk_len = 64 * 1024;
    let base = chunked_server(2 * MAX_RESPONSE_BYTES / chunk_len, chunk_len).await;
    let store = test_store();
    let rule = origin_rule(&base);

    let error =
        fetch_and_cache_search_with(&store, &client(rule.clone()), rule.as_ref(), &base, "k")
            .await
            .unwrap_err();

    assert!(matches!(error, DiscoveryError::TooLarge), "{error}");
    assert!(!cached_rows(&store, "k"));
}

#[tokio::test]
async fn declared_oversized_body_is_rejected() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_raw(vec![b' '; MAX_RESPONSE_BYTES + 1], "application/rss+xml"),
        )
        .mount(&server)
        .await;
    let store = test_store();
    let rule = origin_rule(&server.uri());

    let error = fetch_and_cache_search_with(
        &store,
        &client(rule.clone()),
        rule.as_ref(),
        &server.uri(),
        "k",
    )
    .await
    .unwrap_err();

    assert!(matches!(error, DiscoveryError::TooLarge), "{error}");
}

#[test]
fn invalid_base_url_error_carries_no_url() {
    let mut source = fling_default_source();
    source.base_url = "not a url with secret-token".into();

    let error = build_fetch_url(&source, "Elden Ring").unwrap_err();

    assert!(!error.to_string().contains("secret-token"), "{error}");
}

#[test]
fn errors_never_render_a_url() {
    for error in [DiscoveryError::DisallowedUrl, DiscoveryError::TooLarge] {
        assert!(!error.to_string().contains("://"), "{error}");
    }
}

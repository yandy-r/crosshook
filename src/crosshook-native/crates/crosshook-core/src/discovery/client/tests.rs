use chrono::{Duration as ChronoDuration, Utc};

use crate::discovery::models::fling_default_source;
use crate::discovery::models::{ExternalTrainerSearchQuery, ExternalTrainerSourceSubscription};
use crate::metadata::MetadataStore;

use super::cache::{cache_key_for_source_query, load_cached_rss_row};
use super::fetch::wordpress_rss_search_url;
use super::parse::parse_rss_items;
use super::response::{build_response_from_cache, build_response_from_items};
use super::search_external_trainers;
use super::MAX_CACHED_ITEMS;

fn test_store() -> MetadataStore {
    MetadataStore::open_in_memory().expect("in-memory store")
}

fn fling() -> ExternalTrainerSourceSubscription {
    fling_default_source()
}

#[test]
fn cache_key_includes_source_id() {
    assert_eq!(
        cache_key_for_source_query("fling", "Ghost of Tsushima"),
        "trainer:source:v1:fling:ghost_of_tsushima"
    );
    assert_eq!(
        cache_key_for_source_query("other_site", "Elden Ring"),
        "trainer:source:v1:other_site:elden_ring"
    );
}

#[test]
fn different_sources_get_different_keys() {
    let key_a = cache_key_for_source_query("fling", "Elden Ring");
    let key_b = cache_key_for_source_query("other", "Elden Ring");
    assert_ne!(key_a, key_b);
}

#[test]
fn wordpress_rss_search_url_encodes_query() {
    let url = wordpress_rss_search_url("https://flingtrainer.com/", "Ghost of Tsushima").unwrap();
    assert_eq!(
        url,
        "https://flingtrainer.com/?s=Ghost+of+Tsushima&feed=rss2"
    );
}

#[test]
fn wordpress_rss_search_url_percent_encodes_reserved() {
    let url = wordpress_rss_search_url("https://flingtrainer.com/", "Doom & Quake=1#tag").unwrap();
    assert_eq!(
        url,
        "https://flingtrainer.com/?s=Doom+%26+Quake%3D1%23tag&feed=rss2"
    );
}

#[test]
fn parse_rss_items_extracts_items() {
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0">
  <channel>
    <title>Search results</title>
    <item>
      <title>Ghost of Tsushima Trainer</title>
      <link>https://flingtrainer.com/trainer/ghost-of-tsushima-trainer/</link>
      <pubDate>Mon, 20 May 2024 00:55:38 +0000</pubDate>
    </item>
  </channel>
</rss>"#;

    let items = parse_rss_items(xml).expect("should parse");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].title, "Ghost of Tsushima Trainer");
    assert!(items[0].pub_date.is_some());
}

#[test]
fn parse_rss_items_handles_empty_feed() {
    let xml = r#"<?xml version="1.0"?><rss><channel></channel></rss>"#;
    let items = parse_rss_items(xml).expect("should parse");
    assert!(items.is_empty());
}

#[test]
fn build_response_uses_source_fields() {
    let source = ExternalTrainerSourceSubscription {
        extra: toml::Table::new(),
        source_id: "my_source".to_string(),
        display_name: "My Source".to_string(),
        base_url: "https://example.com/".to_string(),
        source_type: "wordpress_rss".to_string(),
        enabled: true,
    };
    let items = vec![super::RssItem {
        title: "Elden Ring Trainer".into(),
        link: "https://example.com/elden".into(),
        pub_date: None,
    }];

    let response = build_response_from_items(&items, &source, "Elden Ring", false, false);
    assert_eq!(response.results.len(), 1);
    assert_eq!(response.results[0].source_name, "My Source");
    assert_eq!(response.results[0].source, "my_source");
    assert_eq!(response.source, "my_source");
}

#[tokio::test]
async fn cache_hit_returns_without_http_fetch() {
    let store = test_store();
    let source = fling();
    let key = cache_key_for_source_query(&source.source_id, "Ghost of Tsushima");
    let url = wordpress_rss_search_url(&source.base_url, "Ghost of Tsushima").unwrap();

    let items = vec![super::RssItem {
        title: "Ghost of Tsushima Trainer".into(),
        link: "https://flingtrainer.com/trainer/ghost-of-tsushima-trainer/".into(),
        pub_date: Some("Mon, 20 May 2024 00:55:38 +0000".into()),
    }];
    let payload = serde_json::to_string(&items).unwrap();
    let expires = (Utc::now() + ChronoDuration::hours(1)).to_rfc3339();

    store
        .put_cache_entry(&url, &key, &payload, Some(&expires))
        .expect("put cache");

    let query = ExternalTrainerSearchQuery {
        game_name: "Ghost of Tsushima".into(),
        steam_app_id: None,
        force_refresh: None,
    };

    let result = search_external_trainers(&store, &[source], &query).await;
    assert!(result.cached);
    assert!(!result.is_stale);
    assert!(!result.offline);
    assert_eq!(result.results.len(), 1);
    assert_eq!(result.results[0].game_name, "Ghost of Tsushima");
    assert_eq!(result.results[0].source_name, "FLiNG");
    assert_eq!(result.results[0].source, "fling");
}

#[test]
fn disabled_store_returns_no_cached_row() {
    let store = MetadataStore::disabled();
    let key = cache_key_for_source_query("fling", "test");
    assert!(load_cached_rss_row(&store, &key, false).is_none());
    assert!(load_cached_rss_row(&store, &key, true).is_none());
}

#[test]
fn stale_cache_row_returns_stale_response() {
    let store = test_store();
    let source = fling();
    let key = cache_key_for_source_query(&source.source_id, "Elden Ring");
    let url = wordpress_rss_search_url(&source.base_url, "Elden Ring").unwrap();

    let items = vec![super::RssItem {
        title: "Elden Ring Trainer".into(),
        link: "https://flingtrainer.com/trainer/elden-ring/".into(),
        pub_date: None,
    }];
    let payload = serde_json::to_string(&items).unwrap();
    let expired = (Utc::now() - ChronoDuration::hours(2)).to_rfc3339();

    store
        .put_cache_entry(&url, &key, &payload, Some(&expired))
        .expect("put cache");

    assert!(load_cached_rss_row(&store, &key, false).is_none());

    let stale_row = load_cached_rss_row(&store, &key, true);
    assert!(stale_row.is_some());

    let response = build_response_from_cache(&stale_row.unwrap(), &source, "Elden Ring", true);
    assert!(response.is_some());
    let response = response.unwrap();
    assert!(response.is_stale);
    assert!(response.cached);
    assert_eq!(response.results.len(), 1);
}

#[tokio::test]
async fn empty_sources_returns_empty() {
    let store = test_store();
    let query = ExternalTrainerSearchQuery {
        game_name: "Elden Ring".into(),
        steam_app_id: None,
        force_refresh: None,
    };
    let result = search_external_trainers(&store, &[], &query).await;
    assert!(result.results.is_empty());
    assert!(!result.offline);
}

#[tokio::test]
async fn disabled_source_is_skipped() {
    let store = test_store();
    let mut source = fling();
    source.enabled = false;

    let query = ExternalTrainerSearchQuery {
        game_name: "Elden Ring".into(),
        steam_app_id: None,
        force_refresh: None,
    };
    let result = search_external_trainers(&store, &[source], &query).await;
    assert!(result.results.is_empty());
    assert!(!result.offline);
}

#[test]
fn truncation_keeps_items_under_limit() {
    let mut items: Vec<super::RssItem> = (0..100)
        .map(|i| super::RssItem {
            title: format!("Game {i} Trainer"),
            link: format!("https://example.com/{i}"),
            pub_date: None,
        })
        .collect();

    items.truncate(MAX_CACHED_ITEMS);
    assert_eq!(items.len(), MAX_CACHED_ITEMS);

    let payload = serde_json::to_string(&items).unwrap();
    assert!(
        payload.len() < crate::metadata::MAX_CACHE_PAYLOAD_BYTES,
        "serialized {} items should be under 512 KiB, got {} bytes",
        MAX_CACHED_ITEMS,
        payload.len()
    );
}

#[tokio::test]
async fn cache_only_preserves_fresh_stale_and_empty_cache_without_http() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let mut source = fling();
    source.base_url = format!("http://{}/", listener.local_addr().unwrap());
    let query = ExternalTrainerSearchQuery {
        game_name: "Elden Ring".into(),
        steam_app_id: None,
        force_refresh: Some(true),
    };
    for stale in [false, true] {
        for empty in [false, true] {
            let store = test_store();
            let items = if empty {
                vec![]
            } else {
                vec![super::RssItem {
                    title: "Elden Ring Trainer".into(),
                    link: "https://example.com/elden".into(),
                    pub_date: None,
                }]
            };
            let expires =
                (Utc::now() + ChronoDuration::hours(if stale { -2 } else { 1 })).to_rfc3339();
            store
                .put_cache_entry(
                    &source.base_url,
                    &cache_key_for_source_query(&source.source_id, &query.game_name),
                    &serde_json::to_string(&items).unwrap(),
                    Some(&expires),
                )
                .unwrap();

            let result = super::search_external_trainers_with_mode(
                &store,
                std::slice::from_ref(&source),
                &query,
                super::ExternalSearchMode::CacheOnly,
            )
            .await;

            assert!(
                result.cached,
                "force refresh must not bypass cache-only policy"
            );
            assert_eq!(result.is_stale, stale);
            assert_eq!(result.results.is_empty(), empty);
            assert!(!result.offline);
        }
    }
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

#[tokio::test]
async fn cache_only_missing_disabled_or_invalid_cache_never_fetches() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let mut source = fling();
    source.base_url = format!("http://{}/", listener.local_addr().unwrap());
    let query = ExternalTrainerSearchQuery {
        game_name: "Elden Ring".into(),
        steam_app_id: None,
        force_refresh: Some(true),
    };
    let invalid = test_store();
    invalid
        .put_cache_entry(
            &source.base_url,
            &cache_key_for_source_query(&source.source_id, &query.game_name),
            "not JSON",
            None,
        )
        .unwrap();
    for store in [test_store(), MetadataStore::disabled(), invalid] {
        let result = super::search_external_trainers_with_mode(
            &store,
            std::slice::from_ref(&source),
            &query,
            super::ExternalSearchMode::CacheOnly,
        )
        .await;
        assert!(result.offline);
        assert!(!result.cached);
        assert!(result.results.is_empty());
    }
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

#[tokio::test]
async fn cache_only_empty_query_and_disabled_sources_remain_empty_success() {
    let store = MetadataStore::disabled();
    let mut source = fling();
    let mut query = ExternalTrainerSearchQuery {
        game_name: "  ".into(),
        steam_app_id: None,
        force_refresh: Some(true),
    };
    let empty = super::search_external_trainers_with_mode(
        &store,
        std::slice::from_ref(&source),
        &query,
        super::ExternalSearchMode::CacheOnly,
    )
    .await;
    assert!(!empty.offline);
    assert!(empty.results.is_empty());
    query.game_name = "Elden Ring".into();
    source.enabled = false;
    let disabled = super::search_external_trainers_with_mode(
        &store,
        &[source],
        &query,
        super::ExternalSearchMode::CacheOnly,
    )
    .await;
    assert!(!disabled.offline);
    assert!(disabled.results.is_empty());
}

mod fetch_policy {
    use std::sync::Arc;
    use std::time::Duration;

    use reqwest::Url;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use wiremock::matchers::method;
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::super::fetch::{
        build_fetch_url, fetch_and_cache_search, fetch_and_cache_search_with,
    };
    use super::super::{DiscoveryError, MAX_RESPONSE_BYTES};
    use super::{fling, test_store};
    use crate::net::{build_client, UrlRule};

    const RSS: &str = r#"<?xml version="1.0"?><rss version="2.0"><channel>
        <item><title>Elden Ring Trainer</title><link>https://flingtrainer.com/trainer/elden-ring-trainer/</link></item>
        </channel></rss>"#;

    fn origin_rule(origin: &str) -> UrlRule {
        let origin = Url::parse(origin).unwrap().origin();
        Arc::new(move |candidate: &Url| candidate.origin() == origin)
    }

    fn client(rule: UrlRule) -> reqwest::Client {
        build_client(Duration::from_secs(5), rule).unwrap()
    }

    fn cached_rows(store: &crate::metadata::MetadataStore, key: &str) -> bool {
        super::load_cached_rss_row(store, key, true).is_some()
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
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}/", listener.local_addr().unwrap());
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = [0_u8; 1024];
            let _ = socket.read(&mut request).await;
            let head = "HTTP/1.1 200 OK\r\ncontent-type: application/rss+xml\r\n\
                        transfer-encoding: chunked\r\nconnection: close\r\n\r\n";
            if socket.write_all(head.as_bytes()).await.is_err() {
                return;
            }
            let chunk = vec![b' '; 64 * 1024];
            // Twice the cap, never declared up front.
            for _ in 0..(2 * MAX_RESPONSE_BYTES / chunk.len()) {
                let frame = format!("{:x}\r\n", chunk.len());
                if socket.write_all(frame.as_bytes()).await.is_err()
                    || socket.write_all(&chunk).await.is_err()
                    || socket.write_all(b"\r\n").await.is_err()
                {
                    return;
                }
            }
            let _ = socket.write_all(b"0\r\n\r\n").await;
        });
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
        let mut source = fling();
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
}

use std::sync::Arc;
use std::time::Duration;

use reqwest::Url;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::test_support::{chunked_server, origin_rule};
use super::{build_client, is_public_https_url, read_body_limited, send_checked, FetchError};

fn url(value: &str) -> Url {
    Url::parse(value).expect("test URL parses")
}

fn test_client(rule: super::UrlRule) -> reqwest::Client {
    build_client(Duration::from_secs(5), rule).expect("test client builds")
}

#[test]
fn public_https_urls_are_accepted() {
    for value in [
        "https://flingtrainer.com/",
        "https://www.protondb.com/api/v1/reports/summaries/1245620.json",
        "https://example.com:8443/feed",
        "https://93.184.216.34/",
        "https://[2606:4700::1111]/",
        "https://[2002:5db8:d822::1]/",
        "https://local.example.com/",
        "https://internal-tools.example.com/",
    ] {
        assert!(is_public_https_url(&url(value)), "{value}");
    }
}

#[test]
fn non_https_or_credentialed_urls_are_rejected() {
    for value in [
        "http://flingtrainer.com/",
        "ftp://flingtrainer.com/",
        "file:///etc/passwd",
        "https://user@flingtrainer.com/",
        "https://user:secret@flingtrainer.com/",
        "data:text/plain,hello",
    ] {
        assert!(!is_public_https_url(&url(value)), "{value}");
    }
}

#[test]
fn private_loopback_and_link_local_hosts_are_rejected() {
    for value in [
        "https://localhost/",
        "https://LOCALHOST./",
        "https://api.localhost/",
        "https://127.0.0.1/",
        "https://127.1.2.3/",
        "https://2130706433/",
        "https://0.0.0.0/",
        "https://10.0.0.1/",
        "https://172.16.5.4/",
        "https://192.168.1.1/",
        "https://169.254.169.254/latest/meta-data/",
        "https://100.64.0.1/",
        "https://255.255.255.255/",
        "https://[::1]/",
        "https://[::]/",
        "https://[fe80::1]/",
        "https://[fd00::1]/",
        "https://[::ffff:127.0.0.1]/",
        "https://[::ffff:10.0.0.1]/",
        "https://[::127.0.0.1]/",
        "https://[64:ff9b::a00:1]/",
        "https://[2002:c0a8:101::1]/",
        "https://[fec0::1]/",
        "https://[::ffff:0:127.0.0.1]/",
        "https://[64:ff9b:1::a00:1]/",
        "https://[2001::1]/",
        "https://[2001:db8::1]/",
        "https://[100::1]/",
        "https://[ff02::1]/",
        "https://224.0.0.1/",
        "https://240.0.0.1/",
        "https://198.18.0.1/",
        "https://192.0.0.8/",
        "https://router/",
        "https://nas.local/",
        "https://api.internal/",
        "https://printer.lan/",
        "https://box.home.arpa/",
    ] {
        assert!(!is_public_https_url(&url(value)), "{value}");
    }
}

#[tokio::test]
async fn send_checked_rejects_a_disallowed_url_without_a_request() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200))
        .expect(0)
        .mount(&server)
        .await;
    let client = test_client(Arc::new(is_public_https_url));

    let error = send_checked(&client, &server.uri(), &is_public_https_url)
        .await
        .expect_err("plain-http loopback URL must be rejected");

    assert!(matches!(error, FetchError::DisallowedUrl), "{error:?}");
}

#[tokio::test]
async fn send_checked_rejects_an_unparseable_url() {
    let client = test_client(Arc::new(is_public_https_url));
    let error = send_checked(&client, "not a url", &is_public_https_url)
        .await
        .expect_err("unparseable URL must be rejected");
    assert!(matches!(error, FetchError::DisallowedUrl), "{error:?}");
}

#[tokio::test]
async fn redirect_to_a_disallowed_url_is_not_followed() {
    let target = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_string("secret"))
        .expect(0)
        .mount(&target)
        .await;
    let origin = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(
            ResponseTemplate::new(302).insert_header("location", format!("{}/x", target.uri())),
        )
        .mount(&origin)
        .await;
    let rule = origin_rule(&origin.uri());
    let client = test_client(rule.clone());

    let error = send_checked(&client, &origin.uri(), rule.as_ref())
        .await
        .expect_err("redirect off the allowed origin must fail");

    assert!(matches!(error, FetchError::DisallowedUrl), "{error:?}");
}

#[tokio::test]
async fn redirect_within_the_rule_is_followed() {
    let server = MockServer::start().await;
    Mock::given(path("/start"))
        .respond_with(
            ResponseTemplate::new(302).insert_header("location", format!("{}/end", server.uri())),
        )
        .mount(&server)
        .await;
    Mock::given(path("/end"))
        .respond_with(ResponseTemplate::new(200).set_body_string("ok"))
        .mount(&server)
        .await;
    let rule = origin_rule(&server.uri());
    let client = test_client(rule.clone());

    let response = send_checked(&client, &format!("{}/start", server.uri()), rule.as_ref())
        .await
        .expect("allowed redirect is followed");
    let body = read_body_limited(response, 16).await.expect("small body");

    assert_eq!(body, b"ok");
}

/// Mounts `/hop0` → … → `/hop{hops}` (200), so a request makes `hops`
/// redirects.
async fn redirect_chain(server: &MockServer, hops: usize) {
    for hop in 0..hops {
        Mock::given(path(format!("/hop{hop}")))
            .respond_with(
                ResponseTemplate::new(302)
                    .insert_header("location", format!("{}/hop{}", server.uri(), hop + 1)),
            )
            .mount(server)
            .await;
    }
    Mock::given(path(format!("/hop{hops}")))
        .respond_with(ResponseTemplate::new(200))
        .mount(server)
        .await;
}

#[tokio::test]
async fn five_redirects_are_followed_and_a_sixth_is_not() {
    for (hops, allowed) in [(5, true), (6, false)] {
        let server = MockServer::start().await;
        redirect_chain(&server, hops).await;
        let rule = origin_rule(&server.uri());
        let client = test_client(rule.clone());

        let result = send_checked(&client, &format!("{}/hop0", server.uri()), rule.as_ref()).await;

        assert_eq!(result.is_ok(), allowed, "{hops} hops: {result:?}");
    }
}

#[tokio::test]
async fn redirect_hops_are_capped() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(
            ResponseTemplate::new(302).insert_header("location", format!("{}/loop", server.uri())),
        )
        .mount(&server)
        .await;
    let rule = origin_rule(&server.uri());
    let client = test_client(rule.clone());

    let error = send_checked(&client, &server.uri(), rule.as_ref())
        .await
        .expect_err("a redirect loop must stop");

    assert!(matches!(error, FetchError::DisallowedUrl), "{error:?}");
}

#[tokio::test]
async fn declared_oversized_body_is_rejected() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(vec![b'a'; 65]))
        .mount(&server)
        .await;
    let rule = origin_rule(&server.uri());
    let client = test_client(rule.clone());
    let response = send_checked(&client, &server.uri(), rule.as_ref())
        .await
        .unwrap();

    let error = read_body_limited(response, 64).await.unwrap_err();

    assert!(matches!(error, FetchError::TooLarge), "{error:?}");
}

#[tokio::test]
async fn body_at_the_limit_is_accepted() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(vec![b'a'; 64]))
        .mount(&server)
        .await;
    let rule = origin_rule(&server.uri());
    let client = test_client(rule.clone());
    let response = send_checked(&client, &server.uri(), rule.as_ref())
        .await
        .unwrap();

    assert_eq!(read_body_limited(response, 64).await.unwrap().len(), 64);
}

#[tokio::test]
async fn undeclared_oversized_body_is_stopped_while_streaming() {
    let base = chunked_server(64, 1024).await;
    let rule = origin_rule(&base);
    let client = test_client(rule.clone());
    let response = send_checked(&client, &base, rule.as_ref()).await.unwrap();
    assert_eq!(response.content_length(), None);

    let error = read_body_limited(response, 4096).await.unwrap_err();

    assert!(matches!(error, FetchError::TooLarge), "{error:?}");
}

#[tokio::test]
async fn network_errors_carry_no_url() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!(
        "http://{}/secret-path?token=abc",
        listener.local_addr().unwrap()
    );
    drop(listener);
    let rule = origin_rule(&base);
    let client = test_client(rule.clone());

    let error = send_checked(&client, &base, rule.as_ref())
        .await
        .expect_err("closed port must fail");

    // The request URL (path and query) is stripped everywhere; the Debug form
    // may still name the socket address the connector dialled.
    let display = error.to_string();
    let debug = format!("{error:?}");
    assert!(!display.contains("127.0.0.1"), "{display}");
    for text in [&display, &debug] {
        assert!(!text.contains("secret-path"), "{text}");
        assert!(!text.contains("token"), "{text}");
    }
}

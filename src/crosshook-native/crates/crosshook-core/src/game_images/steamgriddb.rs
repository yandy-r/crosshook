use serde::Deserialize;

use super::client::{download_image_bytes, http_client, is_allowed_image_url};
use super::models::{GameImageError, GameImageType};

// ---------------------------------------------------------------------------
// SteamGridDB API response types
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct SteamGridDbResponse {
    success: bool,
    data: Option<Vec<SteamGridDbItem>>,
}

#[derive(Debug, Deserialize)]
struct SteamGridDbItem {
    url: String,
}

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

/// Fetch a game image from SteamGridDB for the given Steam `app_id`.
///
/// Uses Bearer token authentication with the provided `api_key`.  The API key
/// is deliberately excluded from tracing spans via `skip(api_key)` to prevent
/// accidental logging.
///
/// Returns the raw image bytes on success.
#[tracing::instrument(skip(api_key), fields(app_id, image_type = %image_type))]
pub async fn fetch_steamgriddb_image(
    api_key: &str,
    app_id: &str,
    image_type: &GameImageType,
) -> Result<Vec<u8>, GameImageError> {
    let endpoint = build_endpoint(app_id, image_type);

    tracing::debug!(app_id, endpoint, "fetching image from SteamGridDB");

    let client = http_client()?;
    let raw_response = client
        .get(&endpoint)
        .bearer_auth(api_key)
        .send()
        .await
        .map_err(GameImageError::network)?;

    let status_code = raw_response.status();
    if status_code == reqwest::StatusCode::UNAUTHORIZED
        || status_code == reqwest::StatusCode::FORBIDDEN
    {
        return Err(GameImageError::AuthFailure {
            status: status_code.as_u16(),
            message: "SteamGridDB API key is missing, invalid, or expired".to_string(),
        });
    }

    let response = raw_response
        .error_for_status()
        .map_err(GameImageError::network)?;

    let body: SteamGridDbResponse = response.json().await.map_err(GameImageError::network)?;

    if !body.success {
        return Err(GameImageError::Store(
            "SteamGridDB API returned success=false".to_string(),
        ));
    }

    let items = body.data.unwrap_or_default();
    let first_url = items
        .into_iter()
        .next()
        .map(|item| item.url)
        .ok_or_else(|| {
            GameImageError::Store("SteamGridDB returned no items for this app".to_string())
        })?;

    let image_url = validate_response_image_url(&first_url).inspect_err(|_| {
        let (scheme, host) = url_origin_for_log(&first_url);
        tracing::debug!(
            app_id,
            scheme,
            host,
            "SteamGridDB image URL rejected by policy"
        );
    })?;

    tracing::debug!(
        app_id,
        image_host = image_url.host_str().unwrap_or_default(),
        "downloading SteamGridDB image"
    );

    download_image_bytes(image_url).await
}

// ---------------------------------------------------------------------------
// Private helpers
// ---------------------------------------------------------------------------

/// Parses an image URL taken from a SteamGridDB response and applies the same
/// HTTPS + allowed-host policy the client uses for redirects.
fn validate_response_image_url(raw: &str) -> Result<reqwest::Url, GameImageError> {
    reqwest::Url::parse(raw)
        .ok()
        .filter(is_allowed_image_url)
        .ok_or(GameImageError::DisallowedUrl)
}

/// Scheme and host of `raw` for diagnostics; never the path, query or userinfo.
fn url_origin_for_log(raw: &str) -> (String, String) {
    reqwest::Url::parse(raw).map_or_else(
        |_| ("unparseable".to_string(), String::new()),
        |url| {
            (
                url.scheme().to_string(),
                url.host_str().unwrap_or_default().to_string(),
            )
        },
    )
}

fn build_endpoint(app_id: &str, image_type: &GameImageType) -> String {
    let (path_segment, dimensions) = match image_type {
        GameImageType::Cover => ("grids", Some("460x215,920x430")),
        GameImageType::Hero => ("heroes", None),
        GameImageType::Capsule => ("grids", Some("342x482,600x900")),
        GameImageType::Portrait => ("grids", Some("342x482,600x900")),
        GameImageType::Background => ("heroes", None),
    };

    match dimensions {
        Some(dimensions) => {
            format!(
                "https://www.steamgriddb.com/api/v2/{path_segment}/steam/{app_id}?dimensions={dimensions}"
            )
        }
        None => format!("https://www.steamgriddb.com/api/v2/{path_segment}/steam/{app_id}"),
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_endpoint_cover_uses_grids() {
        let url = build_endpoint("440", &GameImageType::Cover);
        assert_eq!(
            url,
            "https://www.steamgriddb.com/api/v2/grids/steam/440?dimensions=460x215,920x430"
        );
    }

    #[test]
    fn build_endpoint_hero_uses_heroes() {
        let url = build_endpoint("440", &GameImageType::Hero);
        assert_eq!(url, "https://www.steamgriddb.com/api/v2/heroes/steam/440");
    }

    #[test]
    fn build_endpoint_capsule_uses_grids() {
        let url = build_endpoint("440", &GameImageType::Capsule);
        assert_eq!(
            url,
            "https://www.steamgriddb.com/api/v2/grids/steam/440?dimensions=342x482,600x900"
        );
    }

    #[test]
    fn build_endpoint_portrait_uses_grids() {
        let url = build_endpoint("440", &GameImageType::Portrait);
        assert_eq!(
            url,
            "https://www.steamgriddb.com/api/v2/grids/steam/440?dimensions=342x482,600x900"
        );
    }

    #[test]
    fn build_endpoint_background_uses_heroes() {
        let url = build_endpoint("440", &GameImageType::Background);
        assert_eq!(url, "https://www.steamgriddb.com/api/v2/heroes/steam/440");
    }

    // -----------------------------------------------------------------------
    // validate_response_image_url
    // -----------------------------------------------------------------------

    #[test]
    fn response_image_url_with_http_scheme_is_rejected() {
        let result = validate_response_image_url("http://cdn2.steamgriddb.com/grid/abc.png");
        assert!(matches!(result, Err(GameImageError::DisallowedUrl)));
    }

    #[test]
    fn response_image_url_with_unlisted_host_is_rejected() {
        let result = validate_response_image_url("https://evil.example/grid/abc.png");
        assert!(matches!(result, Err(GameImageError::DisallowedUrl)));
    }

    #[test]
    fn response_image_url_with_userinfo_spoofing_is_rejected() {
        let result = validate_response_image_url("https://cdn2.steamgriddb.com@evil.example/a.png");
        assert!(matches!(result, Err(GameImageError::DisallowedUrl)));
    }

    #[test]
    fn unparseable_response_image_url_is_rejected() {
        let result = validate_response_image_url("not a url");
        assert!(matches!(result, Err(GameImageError::DisallowedUrl)));
    }

    #[test]
    fn response_image_url_on_allowed_https_host_is_accepted() {
        let url = validate_response_image_url("https://cdn2.steamgriddb.com/grid/abc.png")
            .expect("allowed https host must pass");
        assert_eq!(url.host_str(), Some("cdn2.steamgriddb.com"));
    }

    #[test]
    fn disallowed_url_error_does_not_leak_the_url() {
        let error = validate_response_image_url("http://leak-token.example/leak-path.png")
            .expect_err("http URL on an unlisted host must be rejected");
        let message = error.to_string();
        assert!(
            !message.contains("leak-token") && !message.contains("leak-path"),
            "error text must not carry the URL: {message}"
        );
    }

    #[test]
    fn url_origin_for_log_omits_path_query_and_userinfo() {
        let (scheme, host) = url_origin_for_log("http://user:secret@evil.example/leak-path?t=leak");
        assert_eq!((scheme.as_str(), host.as_str()), ("http", "evil.example"));
        assert_eq!(url_origin_for_log("not a url").0, "unparseable");
    }
}

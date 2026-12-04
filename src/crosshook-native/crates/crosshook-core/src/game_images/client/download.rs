use crate::game_images::models::{GameImageError, GameImageType};

use super::http::http_client;
use super::validation::MAX_IMAGE_BYTES;

// ---------------------------------------------------------------------------
// Download helpers
// ---------------------------------------------------------------------------

pub(super) fn build_download_url(app_id: &str, image_type: GameImageType) -> String {
    match image_type {
        GameImageType::Cover => {
            format!("https://cdn.cloudflare.steamstatic.com/steam/apps/{app_id}/header.jpg")
        }
        GameImageType::Hero => {
            format!("https://cdn.cloudflare.steamstatic.com/steam/apps/{app_id}/library_hero.jpg")
        }
        GameImageType::Capsule => {
            format!(
                "https://cdn.cloudflare.steamstatic.com/steam/apps/{app_id}/capsule_616x353.jpg"
            )
        }
        GameImageType::Portrait => {
            format!(
                "https://cdn.cloudflare.steamstatic.com/steam/apps/{app_id}/library_600x900_2x.jpg"
            )
        }
        // Background uses same CDN file as Hero (library_hero.jpg, 3840x1240)
        GameImageType::Background => {
            format!("https://cdn.cloudflare.steamstatic.com/steam/apps/{app_id}/library_hero.jpg")
        }
    }
}

pub(super) fn portrait_candidate_urls(app_id: &str) -> Vec<String> {
    vec![
        format!(
            "https://cdn.cloudflare.steamstatic.com/steam/apps/{app_id}/library_600x900_2x.jpg"
        ),
        format!("https://cdn.cloudflare.steamstatic.com/steam/apps/{app_id}/library_600x900.jpg"),
        format!("https://cdn.cloudflare.steamstatic.com/steam/apps/{app_id}/header.jpg"),
    ]
}

/// Try each portrait candidate URL in order, returning the bytes from the
/// first successful download or the last error if all candidates fail.
pub(super) async fn try_portrait_candidates(app_id: &str) -> Result<Vec<u8>, GameImageError> {
    let candidates = portrait_candidate_urls(app_id);
    let mut last_err = None;
    for url in &candidates {
        match download_image_bytes(url).await {
            Ok(bytes) => return Ok(bytes),
            Err(e) => last_err = Some(e),
        }
    }
    // portrait_candidate_urls always returns at least one URL.
    Err(last_err.expect("portrait_candidate_urls returned no candidates"))
}

/// Downloads image bytes from `url`, capped at [`MAX_IMAGE_BYTES`].
///
/// A redirect stopped by the client's URL policy surfaces as a 3xx final
/// response; it is reported as [`GameImageError::DisallowedUrl`] so callers
/// fall back instead of reading the redirect body as an image.
pub(in crate::game_images) async fn download_image_bytes(
    url: impl reqwest::IntoUrl,
) -> Result<Vec<u8>, GameImageError> {
    let client = http_client()?;
    let response = client
        .get(url)
        .send()
        .await
        .map_err(GameImageError::network)?;

    if response.status().is_redirection() {
        return Err(GameImageError::DisallowedUrl);
    }

    let response = response
        .error_for_status()
        .map_err(GameImageError::network)?;

    read_limited_response(response).await
}

async fn read_limited_response(mut response: reqwest::Response) -> Result<Vec<u8>, GameImageError> {
    if let Some(content_length) = response.content_length() {
        if content_length > MAX_IMAGE_BYTES as u64 {
            return Err(GameImageError::TooLarge);
        }
    }

    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(GameImageError::network)? {
        if bytes.len() + chunk.len() > MAX_IMAGE_BYTES {
            return Err(GameImageError::TooLarge);
        }
        bytes.extend_from_slice(&chunk);
    }

    Ok(bytes)
}

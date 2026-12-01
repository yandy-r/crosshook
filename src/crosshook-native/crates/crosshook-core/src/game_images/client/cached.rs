//! The cache-only game-image lookup, for offline or keyless operation.

use crate::game_images::models::GameImageType;
use crate::metadata::MetadataStore;

use super::cache::{fresh_cached_path, stale_fallback_path, validate_app_id};

/// Returns a usable cached game image for `app_id` without any network access.
///
/// `app_id` is validated exactly like [`super::download_and_cache_image`] (a
/// non-empty decimal integer, else `Err`). A valid (non-expired) cache entry
/// whose file still exists on disk is returned first, then an existing stale
/// entry, else `None`. A cached entry whose file is missing has its row
/// deleted, as in the download path. This function is synchronous and never
/// builds an HTTP client, so it cannot touch the network.
///
/// A metadata store that is unavailable or fails to read simply has nothing
/// cached (`Ok(None)`); only the `app_id` guard produces `Err`.
pub fn cached_game_image(
    store: &MetadataStore,
    app_id: &str,
    image_type: GameImageType,
) -> Result<Option<String>, String> {
    validate_app_id(app_id)?;

    let image_type_str = image_type.to_string();
    if let Some(path) = fresh_cached_path(store, app_id, &image_type_str) {
        return Ok(Some(path));
    }
    Ok(stale_fallback_path(store, app_id, &image_type_str))
}

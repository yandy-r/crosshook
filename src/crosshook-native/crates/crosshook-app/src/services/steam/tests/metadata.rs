//! Game metadata, art and custom-art import tests for `SteamService`. This
//! root holds only the harness the slices share; each slice owns its own file.
//!
//! - [`art_policy`]: settings → `ArtAccess`/`KeyPolicy`, and the injected
//!   download's contract per policy, including key redaction.
//! - [`art_cache`]: the public `fetch_cover_art`/`fetch_profile_art` over real
//!   cache rows.
//! - [`art_cancel`]: cancelling a lookup before or during its download.
//! - [`imports`]: custom-art import validation and the public error contracts.
//! - [`lookup`]: the Steam game-metadata lookup and the `image_type` parser.

mod art_cache;
mod art_cancel;
mod art_policy;
mod imports;
mod lookup;

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use crosshook_core::game_images::GameImageType;
use crosshook_core::metadata::MetadataStore;

use super::helpers::PNG;

/// Expiry stamps as `upsert_game_image` stores them: far future / far past.
const FRESH: &str = "9999-12-31T00:00:00+00:00";
const STALE: &str = "2000-01-01T00:00:00+00:00";

/// A `cover` row for app 220 expiring at `expires_at` and pointing at a real
/// `PNG` file in `dir` (its path is returned) or at nothing on disk.
fn cover_row(
    store: &MetadataStore,
    dir: &Path,
    name: &str,
    expires_at: &str,
    exists: bool,
) -> Option<String> {
    let path = dir.join(name);
    let text = path.to_str().unwrap().to_owned();
    if exists {
        std::fs::write(&path, PNG).unwrap();
    }
    store
        .upsert_game_image(
            "220",
            "cover",
            "steam_cdn",
            &text,
            None,
            None,
            Some("image/png"),
            None,
            Some(expires_at),
        )
        .unwrap();
    exists.then_some(text)
}

/// A download closure that counts its calls and, if it ever runs, claims success.
fn counting_download(
    calls: &Arc<AtomicUsize>,
) -> impl FnOnce(
    MetadataStore,
    String,
    GameImageType,
    Option<String>,
) -> std::future::Ready<Result<Option<String>, String>>
       + Send
       + 'static {
    let calls = Arc::clone(calls);
    move |_, _, _, _| {
        calls.fetch_add(1, Ordering::SeqCst);
        std::future::ready(Ok(Some("downloaded.png".into())))
    }
}

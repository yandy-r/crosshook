//! The public `fetch_cover_art`/`fetch_profile_art` over real cache rows.

use crosshook_core::metadata::MetadataStore;

use super::super::helpers::{service, PNG};
use super::{cover_row, FRESH, STALE};
use crate::AppErrorKind;

#[tokio::test]
async fn cover_art_returns_real_cached_file_before_network() {
    let temp = tempfile::tempdir().unwrap();
    let metadata = MetadataStore::open_in_memory().unwrap();
    let path = temp.path().join("cached.png");
    std::fs::write(&path, PNG).unwrap();
    metadata
        .upsert_game_image(
            "220",
            "cover",
            "steam_cdn",
            path.to_str().unwrap(),
            None,
            None,
            Some("image/png"),
            None,
            None,
        )
        .unwrap();
    let result = service(temp.path(), metadata)
        .fetch_cover_art("220".into(), None)
        .await
        .unwrap();
    assert_eq!(result.as_deref(), path.to_str());
}

/// The editor's Fetch through the public method with default (keyless)
/// settings: fresh, then stale, else Unavailable, and nothing can download.
#[tokio::test]
async fn profile_art_is_cache_only_when_keyless_through_the_public_method() {
    let temp = tempfile::tempdir().unwrap();
    for (state, expires_at, exists, row, expected) in [
        ("fresh", FRESH, true, true, true),
        ("stale", STALE, true, true, true),
        ("missing file", FRESH, false, true, false),
        ("no row", FRESH, false, false, false),
    ] {
        let metadata = MetadataStore::open_in_memory().unwrap();
        let path = row
            .then(|| {
                cover_row(
                    &metadata,
                    temp.path(),
                    &format!("public-{state}.png"),
                    expires_at,
                    exists,
                )
            })
            .flatten();
        let result = service(temp.path(), metadata)
            .fetch_profile_art("220".into(), None)
            .await;
        match (expected, result) {
            (true, Ok(got)) => assert_eq!(got, path, "{state}"),
            (false, Err(error)) => {
                assert_eq!(error.kind(), AppErrorKind::Unavailable, "{state}");
            }
            (_, result) => panic!("{state}: unexpected {result:?}"),
        }
    }

    // The shared lookup keeps the same contract for an invalid app id.
    let error = service(temp.path(), MetadataStore::disabled())
        .fetch_profile_art("../bad".into(), None)
        .await
        .unwrap_err();
    assert!(
        error.message().contains("invalid app_id"),
        "{}",
        error.message()
    );
}

//! The Steam game-metadata lookup and the `image_type`/`art_type` parser.

use crosshook_core::game_images::GameImageType;
use crosshook_core::metadata::MetadataStore;
use crosshook_core::steam_metadata::{SteamMetadataLookupResult, SteamMetadataLookupState};

use super::super::super::metadata::parse_image_type;
use super::super::helpers::service;
use crate::AppErrorKind;

#[test]
fn image_and_custom_art_parse_matrix_preserves_frozen_errors() {
    assert_eq!(parse_image_type(None, false).unwrap(), GameImageType::Cover);
    assert_eq!(parse_image_type(None, true).unwrap(), GameImageType::Cover);
    for (name, kind) in [
        ("cover", GameImageType::Cover),
        ("hero", GameImageType::Hero),
        ("capsule", GameImageType::Capsule),
        ("portrait", GameImageType::Portrait),
        ("background", GameImageType::Background),
    ] {
        assert_eq!(parse_image_type(Some(name), false).unwrap(), kind);
        if matches!(kind, GameImageType::Hero | GameImageType::Capsule) {
            assert_eq!(
                parse_image_type(Some(name), true).unwrap_err().message(),
                format!("Unknown art type: {name}")
            );
        } else {
            assert_eq!(parse_image_type(Some(name), true).unwrap(), kind);
        }
    }
    for custom in [false, true] {
        for name in ["", "Cover", " cover", "svg"] {
            let error = parse_image_type(Some(name), custom).unwrap_err();
            assert!(matches!(error.kind(), AppErrorKind::Validation { .. }));
            assert_eq!(
                error.message(),
                format!(
                    "Unknown {} type: {name}",
                    if custom { "art" } else { "image" }
                )
            );
        }
    }
}

#[tokio::test]
async fn metadata_invalid_id_is_idle_and_cached_details_return_without_network() {
    let temp = tempfile::tempdir().unwrap();
    let metadata = MetadataStore::open_in_memory().unwrap();
    let service = service(temp.path(), metadata.clone());
    assert_eq!(
        service
            .fetch_game_metadata("not numeric".into(), None)
            .await
            .unwrap(),
        SteamMetadataLookupResult::default()
    );
    let payload = serde_json::to_string(&SteamMetadataLookupResult {
        app_id: "220".into(),
        state: SteamMetadataLookupState::Ready,
        ..Default::default()
    })
    .unwrap();
    metadata
        .put_cache_entry(
            "https://store.steampowered.com/api/appdetails",
            "steam:appdetails:v1:220",
            &payload,
            Some("9999-12-31T00:00:00+00:00"),
        )
        .unwrap();
    let result = service
        .fetch_game_metadata(" 220 ".into(), Some(false))
        .await
        .unwrap();
    assert_eq!(result.app_id, "220");
    assert_eq!(result.state, SteamMetadataLookupState::Ready);
    assert!(result.from_cache);
    assert!(!result.is_stale);
}

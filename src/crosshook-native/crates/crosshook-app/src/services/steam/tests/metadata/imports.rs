//! Custom-art import validation (content addressing, format and size policy)
//! and the public import/validation error contracts.

use crosshook_core::game_images::import::import_custom_art_into;
use crosshook_core::game_images::GameImageType;
use crosshook_core::metadata::{sha256_hex, MetadataStore};

use super::super::helpers::{service, PNG};

#[test]
fn imports_are_content_addressed_idempotent_and_infer_extension() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("misleading.svg");
    std::fs::write(&source, PNG).unwrap();
    let media = temp.path().join("media");
    for (kind, directory) in [
        (GameImageType::Cover, "covers"),
        (GameImageType::Portrait, "portraits"),
        (GameImageType::Background, "backgrounds"),
    ] {
        let first = import_custom_art_into(source.to_str().unwrap(), kind, &media).unwrap();
        let expected = media
            .join(directory)
            .join(format!("{}.png", &sha256_hex(PNG)[..16]));
        assert_eq!(first, expected.to_str().unwrap());
        let before = std::fs::metadata(&first).unwrap().modified().unwrap();
        assert_eq!(
            import_custom_art_into(source.to_str().unwrap(), kind, &media).unwrap(),
            first
        );
        assert_eq!(
            std::fs::metadata(&first).unwrap().modified().unwrap(),
            before
        );
        assert_eq!(std::fs::read(first).unwrap(), PNG);
    }
}

#[test]
fn imports_reject_forbidden_and_oversized_content_without_output() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("bad.png");
    let media = temp.path().join("media");
    for bytes in [
        b"<svg></svg>".as_slice(),
        b"<html>not art</html>",
        b"random",
    ] {
        std::fs::write(&source, bytes).unwrap();
        assert!(
            import_custom_art_into(source.to_str().unwrap(), GameImageType::Cover, &media)
                .unwrap_err()
                .contains("image validation failed")
        );
        assert!(!media.exists());
    }
    let mut bytes = vec![0; 5 * 1024 * 1024 + 1];
    bytes[..PNG.len()].copy_from_slice(PNG);
    std::fs::write(&source, bytes).unwrap();
    assert!(
        import_custom_art_into(source.to_str().unwrap(), GameImageType::Cover, &media)
            .unwrap_err()
            .contains("size limit")
    );
    assert!(!media.exists());
}

#[tokio::test]
async fn public_imports_preserve_validation_and_missing_source_errors() {
    let temp = tempfile::tempdir().unwrap();
    let service = service(temp.path(), MetadataStore::disabled());
    assert_eq!(
        service
            .import_custom_art("missing.png".into(), Some("hero".into()))
            .await
            .unwrap_err()
            .message(),
        "Unknown art type: hero"
    );
    assert!(service
        .fetch_cover_art("../bad".into(), None)
        .await
        .unwrap_err()
        .message()
        .contains("invalid app_id"));
}

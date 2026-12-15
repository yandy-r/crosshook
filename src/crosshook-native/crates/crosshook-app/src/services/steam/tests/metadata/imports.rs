//! The public custom-art import and validation error contracts.

use crosshook_core::metadata::MetadataStore;

use super::super::helpers::service;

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

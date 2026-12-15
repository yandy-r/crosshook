//! Custom-art import into an explicit media root: content addressing and the
//! format and size policy.

use std::path::Path;

use super::{import_custom_art_impl, GameImageType};
use crate::metadata::sha256_hex;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR\x00\x00\x00\x01\x00\x00\x00\x01";

fn import_into(source: &Path, kind: GameImageType, media: &Path) -> Result<String, String> {
    import_custom_art_impl(source.to_str().unwrap(), kind, Some(media)).map_err(|e| e.to_string())
}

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
        let first = import_into(&source, kind, &media).unwrap();
        let expected = media
            .join(directory)
            .join(format!("{}.png", &sha256_hex(PNG)[..16]));
        assert_eq!(first, expected.to_str().unwrap());
        let before = std::fs::metadata(&first).unwrap().modified().unwrap();
        assert_eq!(import_into(&source, kind, &media).unwrap(), first);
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
        assert!(import_into(&source, GameImageType::Cover, &media)
            .unwrap_err()
            .contains("image validation failed"));
        assert!(!media.exists());
    }
    let mut bytes = vec![0; 5 * 1024 * 1024 + 1];
    bytes[..PNG.len()].copy_from_slice(PNG);
    std::fs::write(&source, bytes).unwrap();
    assert!(import_into(&source, GameImageType::Cover, &media)
        .unwrap_err()
        .contains("size limit"));
    assert!(!media.exists());
}

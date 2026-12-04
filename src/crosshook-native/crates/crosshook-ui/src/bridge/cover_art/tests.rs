//! Bounded reads, cancellation and decode failures of the cover loader.
#![allow(clippy::disallowed_methods)] // test fixtures, not UI code
use std::io::Cursor;

use image::{ImageFormat, Rgba, RgbaImage};
use tokio_util::sync::CancellationToken;

use super::{load_file, read_bounded, CancelOnDrop};
use crate::media::{ColourCache, CoverFailure, DecodeError, TextureSize};

pub(super) const BLUE: [u8; 4] = [40, 90, 160, 255];

fn png(width: u32, height: u32) -> Vec<u8> {
    solid_png(width, height, BLUE)
}

pub(super) fn solid_png(width: u32, height: u32, rgba: [u8; 4]) -> Vec<u8> {
    let mut bytes = Cursor::new(Vec::new());
    RgbaImage::from_pixel(width, height, Rgba(rgba))
        .write_to(&mut bytes, ImageFormat::Png)
        .expect("encode");
    bytes.into_inner()
}

#[test]
fn a_cached_file_loads_at_the_requested_size() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("cover.png");
    std::fs::write(&path, png(30, 45)).expect("write");
    let cover = load_file(
        &path,
        TextureSize::new(20, 30),
        &CancellationToken::new(),
        &ColourCache::default(),
    )
    .expect("loads");
    assert_eq!(cover.bytes, 20 * 30 * 4);
    assert!(cover.colour.is_some());
}

#[test]
fn a_cancelled_load_reads_nothing() {
    let cancel = CancelOnDrop::default();
    let flag = cancel.token();
    drop(cancel);
    assert!(flag.is_cancelled(), "dropping the guard cancels");
    // The path does not exist: a read would fail with Read, not Cancelled.
    let result = load_file(
        std::path::Path::new("/nonexistent/cover.png"),
        TextureSize::new(1, 1),
        &flag,
        &ColourCache::default(),
    );
    assert_eq!(result.err(), Some(CoverFailure::Cancelled));
}

#[test]
fn reads_are_bounded_and_regular_files_only() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("big.bin");
    std::fs::write(&path, vec![0u8; 11]).expect("write");
    assert_eq!(read_bounded(&path, 11).map(|b| b.len()), Ok(11));
    assert!(matches!(
        read_bounded(&path, 10),
        Err(CoverFailure::Read(_))
    ));
    assert!(matches!(
        read_bounded(dir.path(), 10),
        Err(CoverFailure::Read(_))
    ));
    let link = dir.path().join("link.bin");
    std::os::unix::fs::symlink(&path, &link).expect("symlink");
    assert!(matches!(
        read_bounded(&link, 100),
        Err(CoverFailure::Read(_))
    ));
    let missing = read_bounded(&dir.path().join("nope"), 10);
    assert!(
        matches!(&missing, Err(CoverFailure::Read(message)) if !message.contains("nope")),
        "no path in errors: {missing:?}"
    );
}

#[test]
fn a_corrupt_file_fails_as_a_decode_error() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("cover.png");
    let mut bytes = png(8, 8);
    bytes.truncate(bytes.len() / 2);
    std::fs::write(&path, &bytes).expect("write");
    let result = load_file(
        &path,
        TextureSize::new(4, 4),
        &CancellationToken::new(),
        &ColourCache::default(),
    );
    assert!(
        matches!(
            result,
            Err(CoverFailure::Decode {
                error: DecodeError::Corrupt(_),
                ..
            })
        ),
        "{result:?}"
    );
}

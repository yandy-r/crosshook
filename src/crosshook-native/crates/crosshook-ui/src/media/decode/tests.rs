//! Decoder bounds and fixture images. Fixtures are encoded in memory so the
//! tests need no binary files.

use std::io::Cursor;

use image::{ImageFormat, Rgba, RgbaImage};

use super::{decode_cover, ColourCache, DecodeError, MAX_ENCODED_BYTES};
use crate::media::colour::Rgb;
use crate::media::cover::{ContentHash, TextureSize};

const RED: [u8; 4] = [220, 30, 30, 255];
const BLUE: [u8; 4] = [30, 30, 220, 255];

/// A `width` x `height` image, `RED` in its top three quarters and `BLUE`
/// below, encoded as `format`.
fn fixture(width: u32, height: u32, format: ImageFormat) -> Vec<u8> {
    let image = RgbaImage::from_fn(width, height, |_, y| {
        Rgba(if y < height * 3 / 4 { RED } else { BLUE })
    });
    let mut bytes = Cursor::new(Vec::new());
    let image = image::DynamicImage::ImageRgba8(image);
    // JPEG has no alpha channel.
    let image = if format == ImageFormat::Jpeg {
        image::DynamicImage::ImageRgb8(image.to_rgb8())
    } else {
        image
    };
    image.write_to(&mut bytes, format).expect("encode fixture");
    bytes.into_inner()
}

/// A PNG whose header claims `width` x `height` with no pixel data behind
/// it (an empty IDAT): a decompression-bomb shape the header check must stop.
fn png_header_only(width: u32, height: u32) -> Vec<u8> {
    let mut ihdr = b"IHDR".to_vec();
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]); // 8-bit RGBA, no interlace
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    png.extend_from_slice(&13u32.to_be_bytes());
    png.extend_from_slice(&ihdr);
    png.extend_from_slice(&crc32(&ihdr).to_be_bytes());
    // An empty IDAT: the png crate reads up to the first one for the header.
    png.extend_from_slice(&0u32.to_be_bytes());
    png.extend_from_slice(b"IDAT");
    png.extend_from_slice(&crc32(b"IDAT").to_be_bytes());
    png
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn decode(bytes: &[u8]) -> Result<crate::media::cover::Cover, DecodeError> {
    decode_cover(bytes, TextureSize::new(40, 60), &ColourCache::default()).map_err(|(_, e)| e)
}

/// The decode error for `bytes`.
fn rejection(bytes: &[u8]) -> DecodeError {
    decode(bytes).expect_err("rejected")
}

#[test]
fn png_and_webp_decode_to_the_requested_size_in_bgra() {
    for format in [ImageFormat::Png, ImageFormat::WebP] {
        let cover = decode(&fixture(80, 120, format)).expect("decodes");
        let size = cover.image.size(0);
        assert_eq!((size.width.0, size.height.0), (40, 60), "{format:?}");
        assert_eq!(cover.bytes, 40 * 60 * 4);
        let first = &cover.image.as_bytes(0).expect("frame")[..4];
        assert_eq!(first, [RED[2], RED[1], RED[0], 255], "BGRA order");
    }
}

#[test]
fn a_jpeg_fixture_decodes() {
    let cover = decode(&fixture(64, 64, ImageFormat::Jpeg)).expect("decodes");
    assert_eq!(cover.bytes, 40 * 60 * 4);
}

#[test]
fn aspect_mismatch_is_cropped_not_stretched() {
    // A wide image filling a tall tile keeps its top-to-bottom content.
    let cover = decode(&fixture(400, 100, ImageFormat::Png)).expect("decodes");
    let pixels = cover.image.as_bytes(0).expect("frame");
    let last_row = &pixels[pixels.len() - 4..];
    assert_eq!(last_row, [BLUE[2], BLUE[1], BLUE[0], 255]);
}

#[test]
fn colour_comes_from_the_fixture_and_is_cached_by_content() {
    let colours = ColourCache::default();
    let bytes = fixture(64, 96, ImageFormat::Png);
    let cover = decode_cover(&bytes, TextureSize::new(10, 10), &colours).expect("decodes");
    let red = Rgb {
        r: RED[0],
        g: RED[1],
        b: RED[2],
    };
    assert_eq!(cover.colour, Some(red), "the larger red area wins");
    assert_eq!(colours.get(ContentHash::of(&bytes)), Some(Some(red)));
    let again = decode_cover(&bytes, TextureSize::new(20, 30), &colours).expect("decodes");
    assert_eq!((again.colour, again.hash), (Some(red), cover.hash));
}

#[test]
fn corrupt_bytes_fail_with_their_hash() {
    let mut bytes = fixture(16, 16, ImageFormat::Png);
    bytes.truncate(bytes.len() / 2);
    let (hash, error) = decode_cover(&bytes, TextureSize::new(8, 8), &ColourCache::default())
        .expect_err("truncated");
    assert_eq!(hash, ContentHash::of(&bytes));
    assert!(matches!(error, DecodeError::Corrupt(_)), "{error:?}");
    assert_eq!(rejection(b""), DecodeError::UnsupportedFormat);
}

#[test]
fn only_jpeg_png_and_webp_are_accepted() {
    let gif = fixture(4, 4, ImageFormat::Gif);
    assert_eq!(rejection(&gif), DecodeError::UnsupportedFormat);
    let bmp = fixture(4, 4, ImageFormat::Bmp);
    assert_eq!(rejection(&bmp), DecodeError::UnsupportedFormat);
    assert_eq!(
        rejection(b"<svg xmlns='http://www.w3.org/2000/svg'/>"),
        DecodeError::UnsupportedFormat
    );
}

#[test]
fn extreme_aspect_ratios_stay_within_the_source_and_target() {
    // resize_to_fill would scale an 8192x1 strip to millions of pixels wide
    // before cropping; cropping first keeps it small and fast.
    for (width, height) in [(8192, 1), (1, 8192)] {
        let cover = decode_cover(
            &fixture(width, height, ImageFormat::Png),
            TextureSize::new(300, 450),
            &ColourCache::default(),
        )
        .expect("decodes");
        assert_eq!(cover.bytes, 300 * 450 * 4, "{width}x{height}");
    }
}

#[test]
fn sixteen_bit_png_decodes() {
    let image = image::DynamicImage::ImageRgba16(image::ImageBuffer::from_pixel(
        32,
        32,
        Rgba([65_535u16, 0, 0, 65_535]),
    ));
    let mut bytes = Cursor::new(Vec::new());
    image
        .write_to(&mut bytes, ImageFormat::Png)
        .expect("encode");
    let cover = decode(bytes.get_ref()).expect("decodes");
    assert_eq!(cover.colour, Some(Rgb { r: 255, g: 0, b: 0 }));
}

#[test]
fn oversized_input_is_rejected_before_decoding() {
    let huge = vec![0u8; MAX_ENCODED_BYTES + 1];
    assert_eq!(
        rejection(&huge),
        DecodeError::TooManyBytes(MAX_ENCODED_BYTES + 1)
    );
    // Header-only PNGs: no pixel data exists, so only the header check can
    // have produced these errors.
    assert_eq!(
        rejection(&png_header_only(9000, 10)),
        DecodeError::TooLarge {
            width: 9000,
            height: 10
        }
    );
    assert_eq!(
        rejection(&png_header_only(4097, 4096)),
        DecodeError::TooLarge {
            width: 4097,
            height: 4096
        }
    );
}

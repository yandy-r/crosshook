//! Decoding untrusted cover-art bytes into a texture at the displayed size.
//!
//! Pure CPU work with no I/O: the bridge reads the file and calls
//! [`decode_cover`] on the app runtime's blocking pool, never on gpui's
//! foreground thread. Every bound is checked before pixels are allocated:
//! the encoded size, the format (JPEG, PNG and WebP, the formats the art
//! service accepts), the header dimensions, and the decoder's own
//! allocation limit.

use std::fmt;
use std::io::Cursor;
use std::sync::{Arc, Mutex};

use gpui::RenderImage;
use image::imageops::FilterType;
use image::{DynamicImage, Frame, ImageFormat, ImageReader, Limits};

use super::colour::{dominant_colour, Rgb, SAMPLE_SIDE};
use super::cover::{ContentHash, Cover, TextureSize};
use super::lru::WeightedLru;

/// Largest encoded file decoded. The art service stores downloads of at most
/// 5 MB; custom art gets headroom.
pub const MAX_ENCODED_BYTES: usize = 16 * 1024 * 1024;
/// Largest source width or height accepted from the header.
pub const MAX_SOURCE_SIDE: u32 = 8192;
/// Largest source pixel count accepted from the header (about 6000x4000).
pub const MAX_SOURCE_PIXELS: u64 = 24_000_000;
/// The decoder's own allocation ceiling, a second line behind the header
/// checks (a 24 MP RGBA16 buffer is 192 MB).
const MAX_DECODE_ALLOC: u64 = 200 * 1024 * 1024;
/// How many content hashes keep their dominant colour.
pub const COLOUR_CACHE_ENTRIES: usize = 4096;

/// Why bytes could not become a cover.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecodeError {
    /// The encoded file is larger than [`MAX_ENCODED_BYTES`].
    TooManyBytes(usize),
    /// Not JPEG, PNG or WebP (or not recognisable at all).
    UnsupportedFormat,
    /// The header announces more than [`MAX_SOURCE_SIDE`] or
    /// [`MAX_SOURCE_PIXELS`].
    TooLarge { width: u32, height: u32 },
    /// The decoder rejected the data or hit its allocation limit.
    Corrupt(String),
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooManyBytes(bytes) => write!(f, "{bytes} bytes exceeds the size limit"),
            Self::UnsupportedFormat => f.write_str("not a JPEG, PNG or WebP image"),
            Self::TooLarge { width, height } => {
                write!(f, "{width}x{height} exceeds the dimension limit")
            }
            Self::Corrupt(message) => write!(f, "decode failed: {message}"),
        }
    }
}

/// Dominant colours by content hash, shared by decode workers. Bounded by
/// entry count (each is a few bytes).
pub struct ColourCache(Mutex<WeightedLru<ContentHash, Option<Rgb>>>);

impl Default for ColourCache {
    fn default() -> Self {
        Self(Mutex::new(WeightedLru::new(COLOUR_CACHE_ENTRIES)))
    }
}

impl ColourCache {
    /// The cached colour for `hash`, if any (the inner `Option` is a cached
    /// "no opaque pixel").
    pub fn get(&self, hash: ContentHash) -> Option<Option<Rgb>> {
        self.lock().get(&hash).copied()
    }

    fn insert(&self, hash: ContentHash, colour: Option<Rgb>) {
        self.lock().insert(hash, colour, 1);
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, WeightedLru<ContentHash, Option<Rgb>>> {
        // A poisoned cache only loses colours; keep using it.
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// Decodes `bytes` into a BGRA texture of exactly `size` (scaled to cover it
/// and centre-cropped, like CSS `object-fit: cover`), with the art's dominant
/// colour from `colours` or computed and stored there.
pub fn decode_cover(
    bytes: &[u8],
    size: TextureSize,
    colours: &ColourCache,
) -> Result<Cover, (ContentHash, DecodeError)> {
    let hash = ContentHash::of(bytes);
    let source = decode_bounded(bytes).map_err(|error| (hash, error))?;
    let colour = colours.get(hash).unwrap_or_else(|| {
        let sample = source
            .resize_exact(SAMPLE_SIDE, SAMPLE_SIDE, FilterType::Triangle)
            .into_rgba8();
        let colour = dominant_colour(&sample);
        colours.insert(hash, colour);
        colour
    });
    let mut texture = source
        .resize_to_fill(size.width(), size.height(), FilterType::Triangle)
        .into_rgba8();
    drop(source);
    // gpui textures are BGRA.
    for pixel in texture.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    let bytes = texture.as_raw().len();
    Ok(Cover {
        image: Arc::new(RenderImage::new([Frame::new(texture)])),
        colour,
        hash,
        bytes,
    })
}

/// Decodes `bytes` after the size, format and dimension checks.
fn decode_bounded(bytes: &[u8]) -> Result<DynamicImage, DecodeError> {
    if bytes.len() > MAX_ENCODED_BYTES {
        return Err(DecodeError::TooManyBytes(bytes.len()));
    }
    let format = image::guess_format(bytes).map_err(|_| DecodeError::UnsupportedFormat)?;
    if !matches!(
        format,
        ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::WebP
    ) {
        return Err(DecodeError::UnsupportedFormat);
    }
    // Reading the dimensions parses the header only; no pixel buffer exists
    // yet, so it needs no limits and the error below can name the size.
    let (width, height) = ImageReader::with_format(Cursor::new(bytes), format)
        .into_dimensions()
        .map_err(|error| DecodeError::Corrupt(error.to_string()))?;
    if width == 0
        || height == 0
        || width > MAX_SOURCE_SIDE
        || height > MAX_SOURCE_SIDE
        || u64::from(width) * u64::from(height) > MAX_SOURCE_PIXELS
    {
        return Err(DecodeError::TooLarge { width, height });
    }
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits());
    reader
        .decode()
        .map_err(|error| DecodeError::Corrupt(error.to_string()))
}

fn limits() -> Limits {
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SOURCE_SIDE);
    limits.max_image_height = Some(MAX_SOURCE_SIDE);
    limits.max_alloc = Some(MAX_DECODE_ALLOC);
    limits
}

#[cfg(test)]
mod tests;

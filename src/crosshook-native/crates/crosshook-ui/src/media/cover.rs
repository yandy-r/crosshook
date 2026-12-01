//! The cover-art types shared by the cache, the decoder and the bridge.

use std::fmt;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use gpui::RenderImage;

use super::colour::Rgb;
use super::decode::DecodeError;

/// Largest texture side the cache creates, in device pixels. A card is far
/// smaller; this only stops a bogus layout size from allocating a huge
/// texture.
pub const MAX_TEXTURE_SIDE: u32 = 2048;

/// The size a cover is decoded to: the displayed size in device pixels,
/// each side clamped to `1..=`[`MAX_TEXTURE_SIDE`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TextureSize {
    width: u32,
    height: u32,
}

impl TextureSize {
    /// `width` x `height` device pixels, clamped.
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width: width.clamp(1, MAX_TEXTURE_SIDE),
            height: height.clamp(1, MAX_TEXTURE_SIDE),
        }
    }

    /// A layout size in logical pixels at `scale` (the window's scale
    /// factor), rounded up so the texture is never upscaled on screen.
    pub fn from_layout(width: f32, height: f32, scale: f32) -> Self {
        let device = |logical: f32| {
            let value = (logical * scale).ceil();
            if value.is_finite() && value > 0.0 {
                value.min(MAX_TEXTURE_SIDE as f32) as u32
            } else {
                1
            }
        };
        Self::new(device(width), device(height))
    }

    pub fn width(self) -> u32 {
        self.width
    }

    pub fn height(self) -> u32 {
        self.height
    }

    /// Decoded BGRA bytes a texture of this size takes.
    pub fn bytes(self) -> usize {
        self.width as usize * self.height as usize * 4
    }
}

/// What a tile asks for: one game's cover at one displayed size.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CoverKey {
    /// Trimmed Steam App ID the art service resolves.
    pub app_id: String,
    pub size: TextureSize,
}

impl CoverKey {
    /// The key for `app_id` (trimmed) at `size`, or `None` when the profile
    /// has no usable app id (empty or `"0"`, as Classic treats it).
    pub fn new(app_id: &str, size: TextureSize) -> Option<Self> {
        let app_id = app_id.trim();
        (!app_id.is_empty() && app_id != "0").then(|| Self {
            app_id: app_id.to_owned(),
            size,
        })
    }
}

/// Identifies encoded art by its bytes, so two profiles of the same game share
/// one colour entry. 64-bit and in-memory only: a collision would only show
/// another cover's colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ContentHash(u64);

impl ContentHash {
    pub fn of(bytes: &[u8]) -> Self {
        let mut hasher = std::hash::DefaultHasher::new();
        bytes.hash(&mut hasher);
        Self(hasher.finish())
    }
}

impl fmt::Display for ContentHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:016x}", self.0)
    }
}

/// A decoded cover, ready to draw with `img(ImageSource::Render(..))`.
#[derive(Clone)]
pub struct Cover {
    /// BGRA texture at the requested size.
    pub image: Arc<RenderImage>,
    /// Dominant colour of the whole art, `None` when it is fully transparent.
    pub colour: Option<Rgb>,
    pub hash: ContentHash,
    /// Decoded bytes the texture holds (its LRU weight).
    pub bytes: usize,
}

impl fmt::Debug for Cover {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Cover")
            .field("colour", &self.colour)
            .field("hash", &self.hash)
            .field("bytes", &self.bytes)
            .finish_non_exhaustive()
    }
}

/// Why a cover is not available. The tile shows the placeholder for every one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoverFailure {
    /// The art service has no art (none cached and none downloadable, e.g.
    /// offline). Expected; never logged.
    Unavailable,
    /// The request was dropped before it finished; nothing to show or log.
    Cancelled,
    /// The art service failed. The message carries no path.
    Fetch(String),
    /// The cached file could not be read.
    Read(String),
    /// The bytes were read but are not a usable image.
    Decode {
        hash: ContentHash,
        error: DecodeError,
    },
}

/// What a failure is logged under: once per content hash when the bytes are
/// known, else once per app id.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum FailureLogKey {
    Hash(ContentHash),
    App(String),
}

impl CoverFailure {
    /// The log key for this failure of `key`, or `None` when it is not
    /// logged at all.
    pub fn log_key(&self, key: &CoverKey) -> Option<FailureLogKey> {
        match self {
            Self::Unavailable | Self::Cancelled => None,
            Self::Fetch(_) | Self::Read(_) => Some(FailureLogKey::App(key.app_id.clone())),
            Self::Decode { hash, .. } => Some(FailureLogKey::Hash(*hash)),
        }
    }
}

impl fmt::Display for CoverFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable => f.write_str("no cover art available"),
            Self::Cancelled => f.write_str("cover request cancelled"),
            Self::Fetch(message) => write!(f, "cover art lookup failed: {message}"),
            Self::Read(message) => write!(f, "cover art could not be read: {message}"),
            Self::Decode { hash, error } => write!(f, "cover art {hash} is unusable: {error}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ContentHash, CoverKey, TextureSize, MAX_TEXTURE_SIDE};

    #[test]
    fn texture_sizes_are_clamped_and_weighed() {
        assert_eq!(
            TextureSize::new(0, 99_999),
            TextureSize::new(1, MAX_TEXTURE_SIDE)
        );
        assert_eq!(TextureSize::new(200, 300).bytes(), 200 * 300 * 4);
        let size = TextureSize::from_layout(150.2, 225.0, 2.0);
        assert_eq!((size.width(), size.height()), (301, 450));
        let bogus = TextureSize::from_layout(f32::NAN, f32::INFINITY, 1.0);
        assert_eq!((bogus.width(), bogus.height()), (1, 1));
        let wide = TextureSize::from_layout(1e9, 10.0, 1.0);
        assert_eq!(wide.width(), MAX_TEXTURE_SIDE);
    }

    #[test]
    fn only_usable_app_ids_make_keys() {
        let size = TextureSize::new(10, 10);
        assert_eq!(
            CoverKey::new(" 440 ", size).map(|key| key.app_id),
            Some("440".into())
        );
        assert!(CoverKey::new("  ", size).is_none());
        assert!(CoverKey::new("0", size).is_none());
    }

    #[test]
    fn content_hash_follows_the_bytes() {
        assert_eq!(ContentHash::of(b"abc"), ContentHash::of(b"abc"));
        assert_ne!(ContentHash::of(b"abc"), ContentHash::of(b"abd"));
    }
}

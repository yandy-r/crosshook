//! Cover art for the native UI (M1-21): decoded textures in an LRU bounded
//! by their gpui atlas footprint, a dominant colour per art, and the loading placeholder.
//!
//! Layering: nothing here calls `crosshook-app` or does I/O. The bridge's
//! art loader (`bridge::AppCoverArt`, a [`CoverSource`]) resolves art through
//! the Steam/art service, reads the cached file and runs [`decode_cover`] on
//! the app runtime's blocking pool; [`CoverArt`] awaits it on gpui's
//! foreground thread and keeps the textures.
//!
//! Storage boundary: runtime-only. Textures, the LRU and the colour cache
//! live in memory; the on-disk art cache belongs to the art service.

mod atlas;
mod colour;
mod cover;
mod cover_art;
mod decode;
mod image_cache;
pub(crate) mod lru;
mod paint;
mod placeholder;

pub use atlas::packed_size;
pub use colour::Rgb;
pub use cover::{ContentHash, Cover, CoverFailure, CoverKey, TextureSize, MAX_TEXTURE_SIDE};
pub use cover_art::{CoverArt, CoverSource};
pub use decode::{decode_cover, ColourCache, DecodeError, MAX_ENCODED_BYTES};
pub use image_cache::{with_prefetch, CoverState, DEFAULT_TEXTURE_BUDGET};
pub use paint::paint_cover;
pub use placeholder::{blank_cover, cover_placeholder};

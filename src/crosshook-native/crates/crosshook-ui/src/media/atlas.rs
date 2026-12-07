//! How much of gpui's sprite atlas a cover texture really occupies, and the
//! texture sizes that pack it well (YAN-2850).
//!
//! gpui-pre 0.3.14's `gpui_wgpu::WgpuAtlas` keeps polychrome images in pages
//! of at least 1024x1024 BGRA pixels (larger only for a larger first tile),
//! each packed by etagere 0.2's `BucketedAtlasAllocator` with its default
//! options: one column, shelves whose height is the tile height rounded up
//! (to 8, 16, 32 or 64 pixels), split into buckets that hand out space left
//! to right. A bucket's space is reused only when every tile in it is freed,
//! and a page is freed only when every tile on it is. So a cover holds more
//! atlas memory than its decoded pixels: its share of the shelf rows and of
//! the page height its shelves cannot fill. A 285x380 grid cover, for
//! example, fits 6 to a 4 MiB page and holds 683 KiB of atlas for 423 KiB of
//! pixels; a 240x320 one fits 12 and holds 341 KiB for 300 KiB.
//!
//! This module mirrors those rules so the cover cache can weigh textures by
//! their atlas footprint and the Library can pick packing sizes. It only
//! models them: no gpui type is touched, and the model is checked against
//! the real allocator in the tests.

use super::cover::TextureSize;

/// The smallest side of a gpui atlas page, in device pixels.
pub const ATLAS_PAGE_SIDE: u32 = 1024;

/// Bytes per atlas pixel (BGRA).
const BYTES_PER_PIXEL: usize = 4;

/// The page a tile of `size` is placed on: 1024x1024, or larger on an axis
/// where the tile is.
fn page_of(size: TextureSize) -> (u32, u32) {
    (
        size.width().max(ATLAS_PAGE_SIDE),
        size.height().max(ATLAS_PAGE_SIDE),
    )
}

/// etagere's shelf height for a tile `height` pixels tall.
fn shelf_height(height: u32) -> u32 {
    let alignment = match height {
        0..=31 => 8,
        32..=127 => 16,
        128..=511 => 32,
        _ => 64,
    };
    height.div_ceil(alignment) * alignment
}

/// etagere's bucket count for a shelf `shelf` pixels tall, holding tiles
/// `width` pixels wide, in a column `column` pixels wide.
fn buckets_per_shelf(column: u32, width: u32, shelf: u32) -> u32 {
    match column / width.max(shelf) {
        0..=4 => 1,
        5..=16 => 2,
        17..=32 => 4,
        n => (n / 16 - 1).next_power_of_two(),
    }
}

/// How many tiles of `size` one atlas page holds when it holds nothing else.
pub fn tiles_per_page(size: TextureSize) -> u32 {
    let (page_width, page_height) = page_of(size);
    let (width, height) = (size.width(), size.height());
    // Shelves are added while the remaining height fits the tile; the last
    // one may be shorter than a full shelf, and so get another bucket count.
    let mut available = page_height;
    let mut tiles = 0;
    while available >= height {
        let shelf = shelf_height(height).min(available);
        let buckets = buckets_per_shelf(page_width, width, shelf);
        tiles += buckets * ((page_width / buckets) / width);
        available -= shelf;
    }
    tiles.max(1)
}

/// Atlas bytes one tile of `size` holds: its page's bytes shared by the
/// tiles the page fits. Never less than the tile's own pixels.
pub fn footprint(size: TextureSize) -> usize {
    let (page_width, page_height) = page_of(size);
    let page = page_width as usize * page_height as usize * BYTES_PER_PIXEL;
    (page / tiles_per_page(size) as usize).max(size.bytes())
}

/// The texture size, `aspect` (height / width) times as tall as wide, whose
/// width lies in `min_width..=max_width` device pixels and that holds the
/// least atlas memory per tile; among equals, the widest (the sharpest at
/// the same memory). `min_width` is the smallest width that still looks
/// sharp on screen, `max_width` the size that would be decoded otherwise.
pub fn packed_size(min_width: u32, max_width: u32, aspect: f32) -> TextureSize {
    let max_width = max_width.max(1);
    let min_width = min_width.clamp(1, max_width);
    let size_at = |width: u32| {
        let height = (width as f32 * aspect).round();
        let height = if height.is_finite() && height >= 1.0 {
            height as u32
        } else {
            1
        };
        TextureSize::new(width, height)
    };
    (min_width..=max_width)
        .map(size_at)
        .min_by_key(|size| (footprint(*size), std::cmp::Reverse(size.width())))
        .unwrap_or_else(|| size_at(max_width))
}

#[cfg(test)]
pub(crate) mod sim;
#[cfg(test)]
mod tests;

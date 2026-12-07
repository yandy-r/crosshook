use super::sim::AtlasSim;
use super::{footprint, packed_size, tiles_per_page, ATLAS_PAGE_SIDE};
use crate::media::cover::TextureSize;

/// Tiles of `size` the real allocator fits on one empty page.
fn real_tiles_per_page(size: TextureSize) -> u32 {
    let mut atlas = AtlasSim::default();
    let mut count = 0u32;
    loop {
        atlas.upload(count, size);
        if atlas.bytes()
            > size.width().max(ATLAS_PAGE_SIDE) as usize
                * size.height().max(ATLAS_PAGE_SIDE) as usize
                * 4
        {
            return count;
        }
        count += 1;
    }
}

#[test]
fn the_model_matches_the_real_allocator() {
    // Grid covers at 1x, 1.5x and 2x (before and after packing), list
    // thumbnails, hero backdrops and a wide strip.
    for (width, height) in [
        (285, 380),
        (240, 320),
        (256, 341),
        (428, 570),
        (384, 512),
        (570, 760),
        (512, 683),
        (40, 53),
        (31, 31),
        (30, 60),
        (60, 203),
        (80, 107),
        (100, 100),
        (1600, 400),
        (2048, 600),
        (1024, 1024),
    ] {
        let size = TextureSize::new(width, height);
        assert_eq!(
            tiles_per_page(size),
            real_tiles_per_page(size),
            "{width}x{height}"
        );
    }
}

#[test]
fn the_model_matches_the_real_allocator_across_sizes() {
    // Shelf heights round up and bucket counts change at thresholds of
    // 1024 / max(width, shelf); sweep across them.
    for aspect in [0.5_f32, 1.0, 4.0 / 3.0, 1.5] {
        for width in (24..=640).step_by(7) {
            let height = (width as f32 * aspect).round() as u32;
            let size = TextureSize::new(width, height);
            assert_eq!(
                tiles_per_page(size),
                real_tiles_per_page(size),
                "{width}x{height}"
            );
        }
    }
}

#[test]
fn the_footprint_is_the_tiles_share_of_its_page() {
    let page = 1024 * 1024 * 4;
    assert_eq!(footprint(TextureSize::new(285, 380)), page / 6);
    assert_eq!(footprint(TextureSize::new(240, 320)), page / 12);
    assert_eq!(footprint(TextureSize::new(570, 760)), page, "one per page");
    // A page larger than 1024 on one axis.
    assert_eq!(footprint(TextureSize::new(1600, 400)), 1600 * 1024 * 4 / 2);
    for (width, height) in [(1, 1), (7, 9), (1024, 1024), (2048, 2048)] {
        let size = TextureSize::new(width, height);
        assert!(footprint(size) >= size.bytes(), "{width}x{height}");
    }
}

#[test]
fn packing_picks_the_widest_size_of_the_densest_class() {
    let aspect = 4.0 / 3.0;
    // Library grid covers: 1.25x to 1.5x of the 190 px minimum card.
    assert_eq!(packed_size(238, 285, aspect), TextureSize::new(240, 320));
    assert_eq!(packed_size(475, 570, aspect), TextureSize::new(512, 683));
    assert_eq!(packed_size(357, 428, aspect), TextureSize::new(384, 512));
    // Never outside the range, even when a smaller size would pack better.
    let size = packed_size(300, 310, aspect);
    assert!((300..=310).contains(&size.width()));
    // Degenerate input still yields a texture.
    assert_eq!(packed_size(0, 0, f32::NAN), TextureSize::new(1, 1));
    assert_eq!(packed_size(50, 10, 1.0), TextureSize::new(10, 10));
}

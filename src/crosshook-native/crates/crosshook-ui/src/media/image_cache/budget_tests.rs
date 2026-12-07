//! The texture budget against gpui's atlas (YAN-2850, YAN-3131): repeated
//! Library scrolls over 500 covers, with the store's evictions applied to a
//! model of gpui-pre's atlas pages on the real etagere allocator.

use std::ops::Range;
use std::sync::Arc;

use gpui::RenderImage;
use image::{Frame, RgbaImage};

use super::{with_prefetch, CoverState, CoverStore, DEFAULT_TEXTURE_BUDGET};
use crate::media::atlas::sim::AtlasSim;
use crate::media::atlas::{footprint, packed_size};
use crate::media::cover::{ContentHash, Cover, CoverKey, TextureSize};

const PAGE: usize = 1024 * 1024 * 4;
const COVERS: usize = 500;
/// E1's 2688x1620 window at scale 1: 11 columns, 6 rows on screen.
const COLUMNS: usize = 11;
const ROWS_ON_SCREEN: usize = 6;

fn key(index: usize, size: TextureSize) -> CoverKey {
    CoverKey::new(&(index + 1).to_string(), size).expect("valid id")
}

fn cover(size: TextureSize) -> Cover {
    Cover {
        image: Arc::new(RenderImage::new([Frame::new(RgbaImage::new(1, 1))])),
        colour: None,
        hash: ContentHash::of(b"cover"),
        bytes: size.bytes(),
    }
}

/// A Library grid scrolled row by row, loads answered at once, the visible
/// covers painted into the atlas and every eviction dropped from it.
struct Scroll {
    size: TextureSize,
    store: CoverStore<()>,
    atlas: AtlasSim<CoverKey>,
    /// The largest atlas seen, in bytes.
    peak: usize,
}

impl Scroll {
    fn new(size: TextureSize, budget: usize) -> Self {
        Self {
            size,
            store: CoverStore::new(budget),
            atlas: AtlasSim::default(),
            peak: 0,
        }
    }

    /// One frame with rows `first_row..` on screen.
    fn show(&mut self, first_row: usize) {
        let visible =
            (first_row * COLUMNS).min(COVERS)..((first_row + ROWS_ON_SCREEN) * COLUMNS).min(COVERS);
        let wanted = with_prefetch(visible.clone(), COLUMNS, COVERS);
        let size = self.size;
        let mut started = Vec::new();
        let evicted = self
            .store
            .want(wanted.map(|index| key(index, size)), |key| {
                started.push(key.clone());
            });
        self.forget(evicted);
        for key in started {
            let finished = self.store.finish(key, Ok(cover(size)));
            self.forget(finished.evicted);
        }
        self.paint(visible);
        self.peak = self.peak.max(self.atlas.bytes());
    }

    fn paint(&mut self, visible: Range<usize>) {
        for index in visible {
            let key = key(index, self.size);
            if let CoverState::Ready(_) = self.store.state(&key) {
                self.atlas.upload(key, self.size);
            }
        }
    }

    fn forget(&mut self, evicted: Vec<Cover>) {
        // The store hands back covers, not keys: drop every atlas tile whose
        // key the store no longer caches.
        if !evicted.is_empty() {
            let store = &self.store;
            self.atlas.retain(|key| store.contains(key));
        }
    }

    /// Scrolls to the last row and back, one row per frame.
    fn cycle(&mut self) {
        let last = COVERS.div_ceil(COLUMNS) - ROWS_ON_SCREEN;
        for row in (0..=last).chain((0..last).rev()) {
            self.show(row);
        }
    }
}

/// The atlas a scroll may hold: the budget, the covers wanted on top of it,
/// and one page of shelves left partly used by evictions.
fn allowance(size: TextureSize, budget: usize) -> usize {
    let wanted = (ROWS_ON_SCREEN + 2) * COLUMNS;
    budget + wanted * footprint(size) + PAGE
}

#[test]
fn repeated_scrolls_keep_the_atlas_within_the_budget() {
    // The Library's 1x grid size: 1.25x to 1.5x of the 190 px card.
    let size = packed_size(238, 285, 4.0 / 3.0);
    let budget = DEFAULT_TEXTURE_BUDGET;
    let mut scroll = Scroll::new(size, budget);
    scroll.show(0);
    let idle = scroll.atlas.bytes();
    let mut after_cycles = Vec::new();
    for _ in 0..3 {
        scroll.cycle();
        after_cycles.push(scroll.atlas.bytes());
    }
    let limit = allowance(size, budget);
    assert!(
        scroll.peak <= limit,
        "atlas peaked at {} MiB, over {} MiB",
        scroll.peak >> 20,
        limit >> 20
    );
    assert!(
        scroll.store.texture_bytes() <= budget + (ROWS_ON_SCREEN + 2) * COLUMNS * footprint(size)
    );
    // No growth from one scroll to the next.
    assert!(
        after_cycles.iter().all(|bytes| *bytes <= after_cycles[0]),
        "{after_cycles:?}"
    );
    // Idle, the first screen of 66 covers fits 6 pages (12 covers a page).
    assert!(idle <= 6 * PAGE, "idle atlas {} MiB", idle >> 20);
}

#[test]
fn a_window_larger_than_the_budget_keeps_every_wanted_cover() {
    let size = TextureSize::new(240, 320);
    // Less than one screen of covers.
    let budget = 10 * footprint(size);
    let mut scroll = Scroll::new(size, budget);
    scroll.show(3);
    for index in 3 * COLUMNS..(3 + ROWS_ON_SCREEN) * COLUMNS {
        assert!(
            matches!(scroll.store.state(&key(index, size)), CoverState::Ready(_)),
            "cover {index} on screen stays cached"
        );
    }
    // Showing the same rows again loads nothing: no eviction loop.
    let mut started = 0;
    let wanted = with_prefetch(3 * COLUMNS..9 * COLUMNS, COLUMNS, COVERS);
    let evicted = scroll
        .store
        .want(wanted.map(|index| key(index, size)), |_| started += 1);
    assert_eq!((started, evicted.len()), (0, 0));
    // Scrolled far away: the old covers go down to the budget at once.
    scroll.show(30);
    assert!(
        scroll.store.texture_bytes() <= budget + (ROWS_ON_SCREEN + 2) * COLUMNS * footprint(size)
    );
    assert!(matches!(
        scroll.store.state(&key(3 * COLUMNS, size)),
        CoverState::Loading
    ));
}

#[test]
fn jumps_across_the_library_keep_the_atlas_bounded() {
    // Seeded jumps (a scrollbar drag, search, a mode switch back) evict
    // covers out of load order, which leaves partly used shelves behind.
    let size = packed_size(238, 285, 4.0 / 3.0);
    let budget = DEFAULT_TEXTURE_BUDGET;
    let mut scroll = Scroll::new(size, budget);
    let last = COVERS.div_ceil(COLUMNS) - ROWS_ON_SCREEN;
    let mut seed: u64 = 0x2850_3131;
    for _ in 0..300 {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        scroll.show((seed >> 33) as usize % (last + 1));
    }
    let limit = allowance(size, budget) + 2 * PAGE;
    assert!(
        scroll.peak <= limit,
        "atlas peaked at {} MiB, over {} MiB",
        scroll.peak >> 20,
        limit >> 20
    );
}

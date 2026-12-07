//! A test double of gpui-pre 0.3.14's `WgpuAtlasTextures` page bookkeeping
//! (`allocate`, `push_texture`, `remove`), on the real etagere allocator: a
//! tile goes to the newest page with room, else to a new page of at least
//! 1024x1024 (reusing a freed page slot), and a page is freed when its last
//! tile is.

use std::collections::HashMap;
use std::hash::Hash;

use etagere::{size2, AllocId, BucketedAtlasAllocator};

use super::ATLAS_PAGE_SIDE;
use crate::media::cover::TextureSize;

struct Page {
    allocator: BucketedAtlasAllocator,
    bytes: usize,
    live: u32,
}

/// Atlas pages and the tile each key holds.
pub(crate) struct AtlasSim<K> {
    pages: Vec<Option<Page>>,
    free_slots: Vec<usize>,
    tiles: HashMap<K, (usize, AllocId)>,
}

impl<K: Eq + Hash> Default for AtlasSim<K> {
    fn default() -> Self {
        Self {
            pages: Vec::new(),
            free_slots: Vec::new(),
            tiles: HashMap::new(),
        }
    }
}

impl<K: Eq + Hash> AtlasSim<K> {
    /// Uploads `key`'s texture of `size` unless it is already in the atlas
    /// (gpui keys tiles by image id, so a repaint uploads nothing).
    pub(crate) fn upload(&mut self, key: K, size: TextureSize) {
        if self.tiles.contains_key(&key) {
            return;
        }
        let request = size2(size.width() as i32, size.height() as i32);
        let found = self
            .pages
            .iter_mut()
            .enumerate()
            .rev()
            .find_map(|(index, page)| {
                let page = page.as_mut()?;
                let allocation = page.allocator.allocate(request)?;
                page.live += 1;
                Some((index, allocation.id))
            });
        let tile = found.unwrap_or_else(|| {
            let (width, height) = (
                size.width().max(ATLAS_PAGE_SIDE),
                size.height().max(ATLAS_PAGE_SIDE),
            );
            let mut allocator = BucketedAtlasAllocator::new(size2(width as i32, height as i32));
            let id = allocator
                .allocate(request)
                .expect("a fresh page fits its tile")
                .id;
            let page = Page {
                allocator,
                bytes: width as usize * height as usize * 4,
                live: 1,
            };
            let index = match self.free_slots.pop() {
                Some(index) => {
                    self.pages[index] = Some(page);
                    index
                }
                None => {
                    self.pages.push(Some(page));
                    self.pages.len() - 1
                }
            };
            (index, id)
        });
        self.tiles.insert(key, tile);
    }

    /// Drops `key`'s tile (`cx.drop_image`); frees its page when empty.
    pub(crate) fn drop_tile(&mut self, key: &K) {
        let Some((index, id)) = self.tiles.remove(key) else {
            return;
        };
        let slot = &mut self.pages[index];
        let page = slot.as_mut().expect("a live tile's page exists");
        page.allocator.deallocate(id);
        page.live -= 1;
        if page.live == 0 {
            *slot = None;
            self.free_slots.push(index);
        }
    }

    /// Drops every tile whose key `keep` rejects.
    pub(crate) fn retain(&mut self, keep: impl Fn(&K) -> bool)
    where
        K: Clone,
    {
        let gone: Vec<K> = self
            .tiles
            .keys()
            .filter(|key| !keep(key))
            .cloned()
            .collect();
        for key in gone {
            self.drop_tile(&key);
        }
    }

    /// Bytes of the pages alive.
    pub(crate) fn bytes(&self) -> usize {
        self.pages.iter().flatten().map(|page| page.bytes).sum()
    }
}

//! The cover-art texture cache, independent of gpui so its rules are unit
//! tested: textures in a byte-weighted LRU, at most one request per key in
//! flight, requests for keys no longer wanted cancelled, and each failure
//! logged once.
//!
//! [`super::CoverArt`] runs it with gpui tasks as the in-flight handles; any
//! handle works, and dropping one must cancel its request.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use gpui::ImageId;

use super::atlas;
use super::cover::{Cover, CoverFailure, CoverKey, FailureLogKey};
use super::lru::WeightedLru;

/// Default texture budget, in atlas bytes (48 MiB, 144 Library grid covers
/// at 240x320 device pixels). Each cover weighs what it holds in gpui's
/// atlas ([`atlas::footprint`]: GPU memory, or system memory on a CPU
/// renderer), which is more than its decoded pixels; eviction releases it.
/// Covers still wanted (on screen or prefetched) are never evicted, so a
/// window showing more than the budget keeps them all and drops the rest
/// as soon as they scroll away (YAN-2850, YAN-3131). Views that paint with
/// [`super::paint_cover`] free the CPU-side pixels after the first paint;
/// until then a cover holds both.
pub const DEFAULT_TEXTURE_BUDGET: usize = 48 * 1024 * 1024;

/// What a tile shows for its key.
#[derive(Debug, Clone)]
pub enum CoverState {
    /// Requested or about to be: the placeholder.
    Loading,
    /// Decoded and cached.
    Ready(Cover),
    /// No usable art: the placeholder, without motion.
    Missing,
}

/// What [`CoverStore::finish`] hands back to the caller.
#[derive(Debug, Default)]
pub struct Finished {
    /// Covers that left the cache; their textures must leave the GPU atlas.
    pub evicted: Vec<Cover>,
    /// A failure to log, the first time its log key is seen.
    pub log: Option<CoverFailure>,
}

/// Textures, in-flight requests (`T` is the handle that cancels on drop) and
/// keys known to have no art.
pub struct CoverStore<T> {
    textures: WeightedLru<CoverKey, Cover>,
    /// The keys of the last [`Self::want`]: never evicted.
    wanted: HashSet<CoverKey>,
    in_flight: HashMap<CoverKey, T>,
    missing: HashSet<CoverKey>,
    logged: HashSet<FailureLogKey>,
}

impl<T> CoverStore<T> {
    /// An empty store holding at most `budget` atlas bytes, plus the covers
    /// still wanted.
    pub fn new(budget: usize) -> Self {
        Self {
            textures: WeightedLru::new(budget),
            wanted: HashSet::new(),
            in_flight: HashMap::new(),
            missing: HashSet::new(),
            logged: HashSet::new(),
        }
    }

    /// Makes `wanted` the keys being loaded: in-flight requests for other keys
    /// are dropped (cancelled), and `start` runs once for each wanted key that
    /// is neither cached, in flight nor known missing. Call it whenever the
    /// visible range changes; repeating it with the same keys starts nothing.
    /// Covers no longer wanted are evicted until the cache fits its budget
    /// again; they are returned, and their textures must leave the atlas.
    pub fn want(
        &mut self,
        wanted: impl IntoIterator<Item = CoverKey>,
        mut start: impl FnMut(&CoverKey) -> T,
    ) -> Vec<Cover> {
        // Started in the caller's order (visible tiles first, then prefetch):
        // the bridge queues loads first come, first served.
        let wanted: Vec<CoverKey> = wanted.into_iter().collect();
        self.wanted = wanted.iter().cloned().collect();
        let wanted_set = &self.wanted;
        self.in_flight.retain(|key, _| wanted_set.contains(key));
        let evicted = self.textures.trim(|key| wanted_set.contains(key));
        for key in wanted {
            if self.textures.contains(&key)
                || self.missing.contains(&key)
                || self.in_flight.contains_key(&key)
            {
                continue;
            }
            let handle = start(&key);
            self.in_flight.insert(key, handle);
        }
        evicted
    }

    /// What `key` shows now. A cached cover becomes most recently used.
    pub fn state(&mut self, key: &CoverKey) -> CoverState {
        if let Some(cover) = self.textures.get(key) {
            CoverState::Ready(cover.clone())
        } else if self.missing.contains(key) {
            CoverState::Missing
        } else {
            CoverState::Loading
        }
    }

    /// Records the outcome of `key`'s request. A result for a request that
    /// was cancelled in the meantime is discarded (its cover is returned as
    /// evicted so nothing leaks). Any failure, transient ones included,
    /// leaves the key missing until [`Self::forget_missing`]: retrying on
    /// every render would spin on a persistent failure, so the view retries
    /// on a resync or a new visit instead.
    pub fn finish(&mut self, key: CoverKey, result: Result<Cover, CoverFailure>) -> Finished {
        if self.in_flight.remove(&key).is_none() {
            return Finished {
                evicted: result.into_iter().collect(),
                log: None,
            };
        }
        match result {
            Ok(cover) => {
                let weight = atlas::footprint(key.size).max(cover.bytes);
                let wanted = &self.wanted;
                let evicted = self
                    .textures
                    .insert_keeping(key.clone(), cover, weight, |key| wanted.contains(key));
                // Heavier than the whole budget: it was not stored. Missing
                // stops the view from reloading it on every pass.
                if !self.textures.contains(&key) {
                    self.missing.insert(key);
                }
                Finished { evicted, log: None }
            }
            // Cancelled while still wanted: the app is shutting down. Showing
            // it as missing stops the view from asking again in a loop.
            Err(CoverFailure::Cancelled) => {
                self.missing.insert(key);
                Finished::default()
            }
            Err(failure) => {
                let log = failure
                    .log_key(&key)
                    .filter(|log_key| self.logged.insert(log_key.clone()))
                    .map(|_| failure);
                self.missing.insert(key);
                Finished {
                    evicted: Vec::new(),
                    log,
                }
            }
        }
    }

    /// Frees the CPU-side pixels of `key`'s cached cover once it has been
    /// painted (see [`Cover::release_pixels`]). Its weight, the atlas
    /// footprint, is unchanged. Returns whether pixels were freed.
    /// Only the cover whose texture is `image` is released: a cover cached
    /// under `key` since that paint keeps its pixels until it is painted.
    pub fn release_pixels(&mut self, key: &CoverKey, image: ImageId) -> bool {
        self.textures
            .peek_mut(key)
            .filter(|cover| cover.image.id == image)
            .is_some_and(Cover::release_pixels)
    }

    /// Forgets which keys had no art, so the next [`Self::want`] asks again
    /// (after a resync, or when the network is back).
    pub fn forget_missing(&mut self) {
        self.missing.clear();
    }

    /// Cancels every request and empties the cache; returns the covers.
    pub fn clear(&mut self) -> Vec<Cover> {
        self.in_flight.clear();
        self.wanted.clear();
        self.missing.clear();
        self.textures.drain()
    }

    /// Atlas bytes the cached covers hold (their summed weight).
    pub fn texture_bytes(&self) -> usize {
        self.textures.weight()
    }

    /// Whether `key` is cached, without changing its recency.
    #[cfg(test)]
    pub fn contains(&self, key: &CoverKey) -> bool {
        self.textures.contains(key)
    }

    /// Requests in flight.
    pub fn in_flight(&self) -> usize {
        self.in_flight.len()
    }
}

/// The item range to load for a grid showing `visible` items in rows of
/// `columns`: the visible items plus one row on each side, so a scroll by a
/// row finds its art ready. A list is a grid of one column.
pub fn with_prefetch(visible: Range<usize>, columns: usize, len: usize) -> Range<usize> {
    let row = columns.max(1);
    let end = visible.end.saturating_add(row).min(len);
    visible.start.saturating_sub(row).min(end)..end
}

#[cfg(test)]
mod budget_tests;
#[cfg(test)]
mod tests;

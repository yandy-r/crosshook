//! [`CoverArt`]: the gpui entity a library view holds to show cover art.
//!
//! The view calls [`CoverArt::want`] with the keys of its visible range plus
//! prefetch ([`super::with_prefetch`]) whenever that range changes, observes
//! the entity, and reads [`CoverArt::state`] per tile while rendering. Loads
//! run through a [`CoverSource`] (in production the bridge's art loader,
//! which fetches, reads and decodes on the app runtime); the entity only
//! awaits them on the foreground thread, so nothing polls while idle.

use std::rc::Rc;

use gpui::{Context, ImageId, Task};

use super::cover::{Cover, CoverFailure, CoverKey};
use super::image_cache::{CoverState, CoverStore, DEFAULT_TEXTURE_BUDGET};
use crate::bridge::LocalFuture;
#[cfg(not(test))]
use crate::platform::logging::atlas_resets;

/// Unit tests read a fixed count: the process-wide one is bumped by the log
/// bridge's tests, which run in parallel. [`CoverArt::simulate_atlas_reset`]
/// drives this path instead.
#[cfg(test)]
fn atlas_resets() -> u64 {
    0
}

/// Loads one cover. Dropping the returned future cancels the load: work not
/// started yet is skipped.
pub trait CoverSource: 'static {
    fn load(&self, key: CoverKey) -> LocalFuture<Result<Cover, CoverFailure>>;
}

/// Cover textures for the views that observe it.
pub struct CoverArt {
    store: CoverStore<Task<()>>,
    source: Rc<dyn CoverSource>,
    /// [`atlas_resets`] when the cache was last known to match gpui's atlas.
    atlas_epoch: u64,
}

impl CoverArt {
    /// A cache over `source` with the default texture budget
    /// ([`DEFAULT_TEXTURE_BUDGET`]).
    pub fn new(source: Rc<dyn CoverSource>, cx: &mut Context<Self>) -> Self {
        Self::with_budget(source, DEFAULT_TEXTURE_BUDGET, cx)
    }

    /// A cache over `source` holding at most `budget` decoded bytes.
    pub fn with_budget(source: Rc<dyn CoverSource>, budget: usize, cx: &mut Context<Self>) -> Self {
        // Textures outlive the entity in gpui's atlas unless dropped.
        cx.on_release(|this: &mut Self, cx| {
            for cover in this.store.clear() {
                cx.drop_image(cover.image, None);
            }
        })
        .detach();
        Self {
            store: CoverStore::new(budget),
            source,
            atlas_epoch: atlas_resets(),
        }
    }

    /// Makes `keys` the covers being loaded: starts the missing ones once,
    /// cancels loads for keys no longer listed (tiles scrolled away) and
    /// evicts covers no longer listed while the cache is over its budget.
    pub fn want(&mut self, keys: impl IntoIterator<Item = CoverKey>, cx: &mut Context<Self>) {
        self.forget_lost_atlas(cx);
        let source = self.source.clone();
        let evicted = self.store.want(keys, |key| {
            let load = source.load(key.clone());
            let key = key.clone();
            cx.spawn(async move |this, cx| {
                let result = load.await;
                // An error only means the entity was released.
                let _ = this.update(cx, |this, cx| this.finish(key, result, cx));
            })
        });
        // Views call this while drawing, when gpui has taken the window out of
        // the app, so `drop_image` would miss its atlas. Deferred, it runs once
        // the window is back. Nothing on screen changes: the covers are off it.
        if !evicted.is_empty() {
            cx.defer(move |cx| {
                for cover in evicted {
                    cx.drop_image(cover.image, None);
                }
            });
        }
    }

    /// What the tile for `key` shows; a cached cover becomes most recently
    /// used.
    pub fn state(&mut self, key: &CoverKey) -> CoverState {
        self.store.state(key)
    }

    /// Frees the CPU-side pixels of `key`'s cover after `image` (its texture)
    /// was painted; the atlas keeps drawing it. Does not notify: nothing on
    /// screen changes.
    pub fn release_pixels(&mut self, key: &CoverKey, image: ImageId) -> bool {
        self.store.release_pixels(key, image)
    }

    /// After gpui emptied its atlas (GPU device recovery, repeated frame
    /// errors), released covers have no pixels left to upload again: drop
    /// every cover so this `want` reloads them.
    fn forget_lost_atlas(&mut self, cx: &mut Context<Self>) {
        let epoch = atlas_resets();
        if epoch == self.atlas_epoch {
            return;
        }
        self.atlas_epoch = epoch;
        for cover in self.store.clear() {
            cx.drop_image(cover.image, None);
        }
    }

    /// Asks again for covers that had no art, at the next [`Self::want`]
    /// (after a resync, or when the network is back).
    pub fn retry_missing(&mut self) {
        self.store.forget_missing();
    }

    /// Drops every cached texture and in-flight request after an explicit art
    /// change. The next [`Self::want`] loads the current file once; unrelated
    /// profile edits use the key/source identity instead of clearing the LRU.
    pub fn invalidate_all(&mut self, cx: &mut Context<Self>) {
        for cover in self.store.clear() {
            cx.drop_image(cover.image, None);
        }
        cx.notify();
    }

    /// Makes the next [`Self::want`] behave as after an atlas reset.
    #[cfg(test)]
    pub(crate) fn simulate_atlas_reset(&mut self) {
        self.atlas_epoch = self.atlas_epoch.wrapping_add(1);
    }

    /// Atlas bytes the cached covers hold.
    pub fn texture_bytes(&self) -> usize {
        self.store.texture_bytes()
    }

    /// Loads in flight.
    pub fn in_flight(&self) -> usize {
        self.store.in_flight()
    }

    fn finish(
        &mut self,
        key: CoverKey,
        result: Result<Cover, CoverFailure>,
        cx: &mut Context<Self>,
    ) {
        let finished = self.store.finish(key, result);
        if let Some(failure) = finished.log {
            tracing::warn!(%failure, "cover art unavailable; showing the placeholder");
        }
        let evicted = finished.evicted.len();
        for cover in finished.evicted {
            cx.drop_image(cover.image, None);
        }
        // Lets a real-hardware run check the budget and that evicted covers
        // leave gpui's atlas (`RUST_LOG=crosshook_ui::media=trace`).
        tracing::trace!(
            texture_bytes = self.store.texture_bytes(),
            evicted,
            in_flight = self.store.in_flight(),
            "cover texture cache updated"
        );
        cx.notify();
    }
}

#[cfg(test)]
mod tests;

//! Runtime-only pre-blur cache built on M1-21's byte-weighted LRU. Requests
//! only lock small state transitions; resize and blur run on tokio's blocking
//! pool and publish through `watch`, never by polling from a frame.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard};

use image::{imageops, RgbaImage};
use tokio::sync::watch;

use crate::media::lru::WeightedLru;

/// A backdrop-specific budget, separate from M1-21's 96 MiB cover-texture cache.
pub const DEFAULT_BACKDROP_CAPACITY: usize = 16 * 1024 * 1024;
const PREBLUR_SIGMA: f32 = 6.0;

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BackdropKey {
    pub image_hash: String,
    pub width: u32,
    pub height: u32,
}

impl BackdropKey {
    pub fn new(image_hash: impl Into<String>, width: u32, height: u32) -> Self {
        Self {
            image_hash: image_hash.into(),
            width,
            height,
        }
    }
}

#[derive(Debug)]
pub struct BackdropTexture {
    image: Arc<RgbaImage>,
    bytes: usize,
}

impl BackdropTexture {
    fn new(image: RgbaImage) -> Arc<Self> {
        let bytes = image.as_raw().len();
        Arc::new(Self {
            image: Arc::new(image),
            bytes,
        })
    }

    pub fn image(&self) -> &Arc<RgbaImage> {
        &self.image
    }

    pub fn decoded_bytes(&self) -> usize {
        self.bytes
    }
}

#[derive(Debug, Clone)]
pub enum BackdropState {
    Pending,
    Ready(Arc<BackdropTexture>),
    Failed,
}

#[derive(Debug)]
pub struct BackdropLookup {
    pub state: BackdropState,
    pub updates: watch::Receiver<BackdropState>,
}

struct CacheInner {
    textures: WeightedLru<BackdropKey, Arc<BackdropTexture>>,
    in_flight: HashMap<BackdropKey, watch::Sender<BackdropState>>,
    /// Oversized or failed keys retain no pixels and do not restart work every frame.
    missing: HashSet<BackdropKey>,
}

impl CacheInner {
    fn new(capacity: usize) -> Self {
        Self {
            textures: WeightedLru::new(capacity),
            in_flight: HashMap::new(),
            missing: HashSet::new(),
        }
    }

    fn lock(this: &Arc<Mutex<Self>>) -> MutexGuard<'_, Self> {
        this.lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

type Processor = Arc<
    dyn Fn(Arc<RgbaImage>, u32, u32) -> Result<Arc<BackdropTexture>, BackdropError>
        + Send
        + Sync
        + 'static,
>;

#[derive(Clone)]
pub struct BackdropCache {
    inner: Arc<Mutex<CacheInner>>,
    runtime: tokio::runtime::Handle,
    processor: Processor,
}

impl BackdropCache {
    pub fn new(runtime: tokio::runtime::Handle) -> Self {
        Self::with_capacity(runtime, DEFAULT_BACKDROP_CAPACITY)
    }

    pub fn with_capacity(runtime: tokio::runtime::Handle, capacity: usize) -> Self {
        Self {
            inner: Arc::new(Mutex::new(CacheInner::new(capacity))),
            runtime,
            processor: Arc::new(preblur),
        }
    }

    #[cfg(test)]
    fn with_processor(
        runtime: tokio::runtime::Handle,
        capacity: usize,
        processor: Processor,
    ) -> Self {
        Self {
            inner: Arc::new(Mutex::new(CacheInner::new(capacity))),
            runtime,
            processor,
        }
    }

    /// Returns a cached/pending state immediately. Duplicate misses share one worker and receiver.
    pub fn request(&self, key: BackdropKey, source: Arc<RgbaImage>) -> BackdropLookup {
        if key.image_hash.trim().is_empty() || key.width == 0 || key.height == 0 {
            return failed_lookup();
        }

        let receiver = {
            let mut inner = CacheInner::lock(&self.inner);
            if let Some(texture) = inner.textures.get(&key) {
                let (sender, receiver) = watch::channel(BackdropState::Ready(texture.clone()));
                drop(sender);
                return BackdropLookup {
                    state: BackdropState::Ready(texture.clone()),
                    updates: receiver,
                };
            }
            if inner.missing.contains(&key) {
                return failed_lookup();
            }
            if let Some(updates) = inner.in_flight.get(&key) {
                return BackdropLookup {
                    state: BackdropState::Pending,
                    updates: updates.subscribe(),
                };
            }
            let (sender, receiver) = watch::channel(BackdropState::Pending);
            inner.in_flight.insert(key.clone(), sender);
            receiver
        };
        let processor = self.processor.clone();
        let worker_key = key.clone();
        let inner = self.inner.clone();
        self.runtime.spawn_blocking(move || {
            let result = processor(source, worker_key.width, worker_key.height);
            let mut inner = CacheInner::lock(&inner);
            let Some(updates) = inner.in_flight.remove(&worker_key) else {
                return;
            };
            match result {
                Ok(texture) => {
                    let bytes = texture.bytes;
                    inner
                        .textures
                        .insert(worker_key.clone(), texture.clone(), bytes);
                    // M1-21's LRU returns oversized values instead of storing them. Deliver
                    // this one, then mark it missing so the next frame does not recompute it.
                    if !inner.textures.contains(&worker_key) {
                        inner.missing.insert(worker_key);
                    }
                    let _ = updates.send(BackdropState::Ready(texture));
                }
                Err(_) => {
                    inner.missing.insert(worker_key);
                    let _ = updates.send(BackdropState::Failed);
                }
            }
        });
        BackdropLookup {
            state: BackdropState::Pending,
            updates: receiver,
        }
    }

    #[cfg(test)]
    fn ready_bytes(&self) -> usize {
        CacheInner::lock(&self.inner).textures.weight()
    }

    #[cfg(test)]
    fn cached_texture_count(&self) -> usize {
        CacheInner::lock(&self.inner).textures.len()
    }
}

fn failed_lookup() -> BackdropLookup {
    let (sender, receiver) = watch::channel(BackdropState::Failed);
    drop(sender);
    BackdropLookup {
        state: BackdropState::Failed,
        updates: receiver,
    }
}

#[derive(Debug, Clone, Copy)]
struct BackdropError;

fn preblur(
    source: Arc<RgbaImage>,
    width: u32,
    height: u32,
) -> Result<Arc<BackdropTexture>, BackdropError> {
    if width == 0 || height == 0 || source.width() == 0 || source.height() == 0 {
        return Err(BackdropError);
    }
    let downscaled = imageops::resize(
        source.as_ref(),
        width,
        height,
        imageops::FilterType::Triangle,
    );
    Ok(BackdropTexture::new(imageops::blur(
        &downscaled,
        PREBLUR_SIGMA,
    )))
}

#[cfg(test)]
mod tests {
    // Test threads intentionally join the runtime and gate a worker; no UI thread exists here.
    #![allow(clippy::disallowed_methods)]

    use super::*;
    use image::Rgba;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    fn source(width: u32, height: u32) -> Arc<RgbaImage> {
        Arc::new(RgbaImage::from_pixel(
            width,
            height,
            Rgba([40, 80, 120, 255]),
        ))
    }

    async fn await_ready(updates: &mut watch::Receiver<BackdropState>) -> Arc<BackdropTexture> {
        loop {
            if let BackdropState::Ready(texture) = updates.borrow_and_update().clone() {
                return texture;
            }
            updates
                .changed()
                .await
                .expect("worker sends a terminal state");
        }
    }

    #[test]
    fn request_returns_pending_while_worker_is_blocked_and_dedupes() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        let (started_tx, started_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        let release_rx = Arc::new(Mutex::new(release_rx));
        let processor = {
            let calls = calls.clone();
            let release_rx = release_rx.clone();
            Arc::new(move |image: Arc<RgbaImage>, width, height| {
                calls.fetch_add(1, Ordering::SeqCst);
                started_tx.send(()).unwrap();
                release_rx.lock().unwrap().recv().unwrap();
                preblur(image, width, height)
            }) as Processor
        };
        let cache = BackdropCache::with_processor(runtime.handle().clone(), 1024, processor);
        let key = BackdropKey::new("same-image", 2, 2);
        let first = cache.request(key.clone(), source(4, 4));
        assert!(matches!(first.state, BackdropState::Pending));
        started_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        let second = cache.request(key.clone(), source(4, 4));
        assert!(matches!(second.state, BackdropState::Pending));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        release_tx.send(()).unwrap();

        let mut updates = first.updates.clone();
        let texture = runtime.block_on(await_ready(&mut updates));
        assert_eq!(texture.image().dimensions(), (2, 2));
        assert_eq!(cache.cached_texture_count(), 1);
        let cached = cache.request(key, source(4, 4));
        assert!(matches!(cached.state, BackdropState::Ready(_)));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn lru_is_bounded_by_bytes_and_keys_include_size() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let cache = BackdropCache::with_capacity(runtime.handle().clone(), 16);
        let mut first = cache.request(BackdropKey::new("art", 1, 1), source(4, 4));
        runtime.block_on(await_ready(&mut first.updates));
        assert_eq!(cache.ready_bytes(), 4);

        let mut other_size = cache.request(BackdropKey::new("art", 2, 2), source(4, 4));
        runtime.block_on(await_ready(&mut other_size.updates));
        assert!(matches!(other_size.state, BackdropState::Pending));
        assert_eq!(cache.ready_bytes(), 16);
        assert_eq!(cache.cached_texture_count(), 1);
    }

    #[test]
    fn oversized_result_is_delivered_without_retaining_pixels() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let cache = BackdropCache::with_capacity(runtime.handle().clone(), 4);
        let mut lookup = cache.request(BackdropKey::new("large", 2, 2), source(4, 4));
        let texture = runtime.block_on(await_ready(&mut lookup.updates));
        assert_eq!(texture.decoded_bytes(), 16);
        assert_eq!(cache.cached_texture_count(), 0);
        assert_eq!(cache.ready_bytes(), 0);
        let weak = Arc::downgrade(&texture);
        drop(texture);
        drop(lookup);
        assert!(
            weak.upgrade().is_none(),
            "the cache must not retain oversized pixels"
        );
        let next = cache.request(BackdropKey::new("large", 2, 2), source(4, 4));
        assert!(matches!(next.state, BackdropState::Failed));
    }

    #[test]
    fn invalid_dimensions_fail_without_starting_work() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let cache = BackdropCache::new(runtime.handle().clone());
        let lookup = cache.request(BackdropKey::new("empty", 0, 2), source(2, 2));
        assert!(matches!(lookup.state, BackdropState::Failed));
        assert_eq!(cache.cached_texture_count(), 0);
    }

    #[test]
    fn preblur_downscales_to_the_requested_size() {
        let texture = preblur(source(8, 4), 4, 2).unwrap();
        assert_eq!(texture.image().dimensions(), (4, 2));
        assert_eq!(texture.decoded_bytes(), 32);
    }
}

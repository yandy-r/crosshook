//! Runtime-only pre-blur cache built on M1-21's byte-weighted LRU. Requests
//! only lock small state transitions; resize and blur run on tokio's blocking
//! pool and publish through `watch`, never by polling from a frame.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard};

use gpui::RenderImage;
use image::{imageops, Frame, RgbaImage};
use tokio::sync::watch;

use crate::media::{lru::WeightedLru, Rgb};
use crosshook_view_model::profile::backdrop::{relative_luminance, Rgb as ContrastRgb};

/// A backdrop-specific budget, separate from M1-21's cover-texture cache
/// ([`crate::media::DEFAULT_TEXTURE_BUDGET`]).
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
    image: Arc<RenderImage>,
    bytes: usize,
    darkest: Rgb,
    brightest: Rgb,
}

impl BackdropTexture {
    fn new(mut image: RgbaImage) -> Arc<Self> {
        let bytes = image.as_raw().len();
        let (darkest, brightest) = contrast_extremes(&image);
        // gpui textures are BGRA; the cache's image operations use RGBA.
        for pixel in image.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        Arc::new(Self {
            image: Arc::new(RenderImage::new([Frame::new(image)])),
            bytes,
            darkest,
            brightest,
        })
    }

    /// The pre-blurred BGRA texture, ready for `ImageSource::Render`.
    pub fn image(&self) -> &Arc<RenderImage> {
        &self.image
    }

    #[cfg(test)]
    pub fn decoded_bytes(&self) -> usize {
        self.bytes
    }

    /// Actual pre-blurred pixels with the lowest and highest WCAG luminance.
    /// The view checks text against the conservative one, not a global mean.
    pub fn contrast_extremes(&self) -> (Rgb, Rgb) {
        (self.darkest, self.brightest)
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

impl BackdropLookup {
    /// Waits for the final state (`Ready` or `Failed`, never `Pending`).
    /// Cancelled work counts as failed.
    pub async fn settled(self) -> BackdropState {
        let mut updates = self.updates;
        loop {
            let state = updates.borrow_and_update().clone();
            if !matches!(state, BackdropState::Pending) {
                return state;
            }
            if updates.changed().await.is_err() {
                return BackdropState::Failed;
            }
        }
    }
}

struct InFlight {
    id: u64,
    updates: watch::Sender<BackdropState>,
}

struct CacheInner {
    textures: WeightedLru<BackdropKey, Arc<BackdropTexture>>,
    in_flight: HashMap<BackdropKey, InFlight>,
    next_request: u64,
    /// Textures evicted on a worker; the view drains and drops their atlas entries.
    retired: Vec<Arc<BackdropTexture>>,
    /// Oversized or failed keys retain no pixels and do not restart work every frame.
    missing: HashSet<BackdropKey>,
}

impl CacheInner {
    fn new(capacity: usize) -> Self {
        Self {
            textures: WeightedLru::new(capacity),
            in_flight: HashMap::new(),
            next_request: 0,
            retired: Vec::new(),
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
enum BackdropExecutor {
    Tokio(tokio::runtime::Handle),
    #[cfg(feature = "test-support")]
    Gpui(gpui::BackgroundExecutor),
}

#[derive(Clone)]
pub struct BackdropCache {
    inner: Arc<Mutex<CacheInner>>,
    executor: BackdropExecutor,
    processor: Processor,
}

impl BackdropCache {
    pub fn new(runtime: tokio::runtime::Handle) -> Self {
        Self::with_capacity(runtime, DEFAULT_BACKDROP_CAPACITY)
    }

    pub fn with_capacity(runtime: tokio::runtime::Handle, capacity: usize) -> Self {
        Self::with_executor(BackdropExecutor::Tokio(runtime), capacity)
    }

    fn with_executor(executor: BackdropExecutor, capacity: usize) -> Self {
        Self {
            inner: Arc::new(Mutex::new(CacheInner::new(capacity))),
            executor,
            processor: Arc::new(preblur),
        }
    }

    /// Uses GPUI's deterministic scheduler while exercising real pre-blur.
    #[cfg(feature = "test-support")]
    pub fn for_simulator(executor: gpui::BackgroundExecutor) -> Self {
        Self::with_executor(BackdropExecutor::Gpui(executor), DEFAULT_BACKDROP_CAPACITY)
    }

    #[cfg(test)]
    fn with_processor(
        runtime: tokio::runtime::Handle,
        capacity: usize,
        processor: Processor,
    ) -> Self {
        Self {
            processor,
            ..Self::with_capacity(runtime, capacity)
        }
    }

    /// Returns a cached/pending state immediately. Duplicate misses share one worker and receiver.
    pub fn request(&self, key: BackdropKey, source: Arc<RgbaImage>) -> BackdropLookup {
        self.request_with(key, move || Ok(source))
    }

    /// Requests a pre-blur of a decoded cover. BGRA-to-RGBA conversion, resize
    /// and blur all run on the blocking worker, never on the gpui thread.
    pub fn request_render(&self, key: BackdropKey, source: Arc<RenderImage>) -> BackdropLookup {
        self.request_with(key, move || rgba_from_render(source))
    }

    fn request_with(
        &self,
        key: BackdropKey,
        source: impl FnOnce() -> Result<Arc<RgbaImage>, BackdropError> + Send + 'static,
    ) -> BackdropLookup {
        if key.image_hash.trim().is_empty()
            || key.width == 0
            || key.height == 0
            || key.width > crate::media::MAX_TEXTURE_SIDE
            || key.height > crate::media::MAX_TEXTURE_SIDE
        {
            return failed_lookup();
        }

        let (receiver, request_id) = {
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
            if let Some(in_flight) = inner.in_flight.get(&key) {
                return BackdropLookup {
                    state: BackdropState::Pending,
                    updates: in_flight.updates.subscribe(),
                };
            }
            let (sender, receiver) = watch::channel(BackdropState::Pending);
            let request_id = inner.next_request;
            inner.next_request = inner.next_request.wrapping_add(1);
            inner.in_flight.insert(
                key.clone(),
                InFlight {
                    id: request_id,
                    updates: sender,
                },
            );
            (receiver, request_id)
        };
        let processor = self.processor.clone();
        let worker_key = key.clone();
        let inner = self.inner.clone();
        let work = move || {
            let result =
                source().and_then(|source| processor(source, worker_key.width, worker_key.height));
            let mut inner = CacheInner::lock(&inner);
            // A clear followed by a same-key request must not let this old
            // worker remove or publish over the replacement request.
            if inner
                .in_flight
                .get(&worker_key)
                .is_none_or(|current| current.id != request_id)
            {
                return;
            }
            let Some(in_flight) = inner.in_flight.remove(&worker_key) else {
                return;
            };
            match result {
                Ok(texture) => {
                    let bytes = texture.bytes;
                    let evicted = inner
                        .textures
                        .insert(worker_key.clone(), texture.clone(), bytes);
                    // An oversized value is returned by the LRU but still
                    // delivered to this waiter. Never retire that live image;
                    // replaced/evicted older textures are drained by the view.
                    inner.retired.extend(
                        evicted
                            .into_iter()
                            .filter(|old| !Arc::ptr_eq(old, &texture)),
                    );
                    // M1-21's LRU returns oversized values instead of storing them. Deliver
                    // this one, then mark it missing so the next frame does not recompute it.
                    if !inner.textures.contains(&worker_key) {
                        inner.missing.insert(worker_key);
                    }
                    let _ = in_flight.updates.send(BackdropState::Ready(texture));
                }
                Err(_) => {
                    inner.missing.insert(worker_key);
                    let _ = in_flight.updates.send(BackdropState::Failed);
                }
            }
        };
        match &self.executor {
            BackdropExecutor::Tokio(runtime) => {
                runtime.spawn_blocking(work);
            }
            #[cfg(feature = "test-support")]
            BackdropExecutor::Gpui(executor) => executor.spawn(async move { work() }).detach(),
        }
        BackdropLookup {
            state: BackdropState::Pending,
            updates: receiver,
        }
    }

    /// Forgets every texture and cancels publication of in-flight work. The
    /// caller must `drop_image` every returned texture on the gpui thread.
    pub fn clear(&self) -> Vec<Arc<BackdropTexture>> {
        let mut inner = CacheInner::lock(&self.inner);
        let mut textures = inner.textures.drain();
        textures.append(&mut inner.retired);
        inner.in_flight.clear();
        inner.missing.clear();
        textures
    }

    /// Takes worker-side LRU evictions for the view to `drop_image` on gpui's
    /// thread. No worker talks to the atlas directly.
    pub fn drain_retired(&self) -> Vec<Arc<BackdropTexture>> {
        std::mem::take(&mut CacheInner::lock(&self.inner).retired)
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

fn contrast_extremes(image: &RgbaImage) -> (Rgb, Rgb) {
    let mut darkest = Rgb { r: 0, g: 0, b: 0 };
    let mut brightest = Rgb {
        r: 255,
        g: 255,
        b: 255,
    };
    let mut darkest_lum = f32::INFINITY;
    let mut brightest_lum = f32::NEG_INFINITY;
    for pixel in image.pixels() {
        let colour = Rgb {
            r: pixel[0],
            g: pixel[1],
            b: pixel[2],
        };
        let lum = relative_luminance(ContrastRgb::new(colour.r, colour.g, colour.b));
        if lum < darkest_lum {
            darkest = colour;
            darkest_lum = lum;
        }
        if lum > brightest_lum {
            brightest = colour;
            brightest_lum = lum;
        }
    }
    (darkest, brightest)
}

fn rgba_from_render(image: Arc<RenderImage>) -> Result<Arc<RgbaImage>, BackdropError> {
    let size = image.size(0);
    let width = u32::try_from(size.width.0.max(0)).map_err(|_| BackdropError)?;
    let height = u32::try_from(size.height.0.max(0)).map_err(|_| BackdropError)?;
    if width == 0 || height == 0 {
        return Err(BackdropError);
    }
    let mut bytes = image.as_bytes(0).ok_or(BackdropError)?.to_vec();
    if bytes.len() != width as usize * height as usize * 4 {
        return Err(BackdropError);
    }
    for pixel in bytes.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    RgbaImage::from_raw(width, height, bytes)
        .map(Arc::new)
        .ok_or(BackdropError)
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
mod tests;

// Test threads intentionally join the runtime and gate a worker; no UI thread exists here.
#![allow(clippy::disallowed_methods)]

use super::*;
use image::{imageops, Frame, Rgba};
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
    let size = texture.image().size(0);
    assert_eq!((size.width.0, size.height.0), (2, 2));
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
    let retired = cache.drain_retired();
    assert_eq!(retired.len(), 1);
    assert_eq!(retired[0].decoded_bytes(), 4, "the old 1x1 texture");
    assert!(cache.drain_retired().is_empty(), "draining is once-only");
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
    assert!(
        cache.drain_retired().is_empty(),
        "the delivered oversized texture was not retired under its waiter"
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
fn render_frames_become_rgba_on_the_worker() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let cache = BackdropCache::new(runtime.handle().clone());
    let bgra = RgbaImage::from_fn(2, 2, |x, y| {
        Rgba([
            30 + (x * 20) as u8,
            20 + (y * 30) as u8,
            10 + (x + y) as u8,
            255,
        ])
    });
    let mut rgba = bgra.clone();
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let mut expected = imageops::blur(&rgba, PREBLUR_SIGMA);
    for pixel in expected.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let image = Arc::new(RenderImage::new([Frame::new(bgra)]));
    let mut lookup = cache.request_render(BackdropKey::new("art", 2, 2), image);
    let texture = runtime.block_on(await_ready(&mut lookup.updates));
    assert_eq!(texture.image().as_bytes(0).unwrap(), expected.as_raw());
    let (darkest, brightest) = texture.contrast_extremes();
    assert_ne!(darkest, brightest);
    assert!(
        relative_luminance(ContrastRgb::new(darkest.r, darkest.g, darkest.b))
            < relative_luminance(ContrastRgb::new(brightest.r, brightest.g, brightest.b))
    );
}

#[test]
fn clear_allows_one_recompute_and_oversized_dimensions_never_start() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = calls.clone();
    let processor = Arc::new(move |image: Arc<RgbaImage>, width, height| {
        counter.fetch_add(1, Ordering::SeqCst);
        preblur(image, width, height)
    }) as Processor;
    let cache = BackdropCache::with_processor(runtime.handle().clone(), 1024, processor);
    let key = BackdropKey::new("same-image", 2, 2);
    let mut first = cache.request(key.clone(), source(4, 4));
    runtime.block_on(await_ready(&mut first.updates));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(cache.clear().len(), 1);
    assert_eq!(cache.cached_texture_count(), 0);
    let mut second = cache.request(key.clone(), source(4, 4));
    runtime.block_on(await_ready(&mut second.updates));
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert!(matches!(
        cache.request(key, source(4, 4)).state,
        BackdropState::Ready(_)
    ));
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    let too_large = BackdropKey::new("huge", crate::media::MAX_TEXTURE_SIDE + 1, 2);
    assert!(matches!(
        cache.request(too_large, source(4, 4)).state,
        BackdropState::Failed
    ));
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[test]
fn a_stale_worker_cannot_publish_over_the_same_key_after_clear() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let (started_tx, started_rx) = std::sync::mpsc::channel();
    let (finished_tx, finished_rx) = std::sync::mpsc::channel();
    let (first_tx, first_rx) = std::sync::mpsc::channel();
    let (second_tx, second_rx) = std::sync::mpsc::channel();
    let releases = Arc::new(vec![Mutex::new(first_rx), Mutex::new(second_rx)]);
    let processor = {
        let calls = calls.clone();
        let releases = releases.clone();
        Arc::new(move |image: Arc<RgbaImage>, width, height| {
            let index = calls.fetch_add(1, Ordering::SeqCst);
            started_tx.send(index).unwrap();
            releases[index].lock().unwrap().recv().unwrap();
            let result = preblur(image, width, height);
            finished_tx.send(index).unwrap();
            result
        }) as Processor
    };
    let cache = BackdropCache::with_processor(runtime.handle().clone(), 1024, processor);
    let key = BackdropKey::new("same-image", 2, 2);
    let first = cache.request(key.clone(), source(4, 4));
    assert_eq!(started_rx.recv_timeout(Duration::from_secs(2)), Ok(0));
    assert!(cache.clear().is_empty());
    drop(first);

    let mut second = cache.request(key.clone(), source(4, 4));
    assert_eq!(started_rx.recv_timeout(Duration::from_secs(2)), Ok(1));
    second_tx.send(()).unwrap();
    runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(2), await_ready(&mut second.updates))
            .await
            .expect("replacement completes first");
    });
    assert_eq!(finished_rx.recv_timeout(Duration::from_secs(2)), Ok(1));

    first_tx.send(()).unwrap();
    assert_eq!(finished_rx.recv_timeout(Duration::from_secs(2)), Ok(0));
    assert_eq!(cache.cached_texture_count(), 1);
    assert!(matches!(
        cache.request(key, source(4, 4)).state,
        BackdropState::Ready(_)
    ));
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[test]
fn preblur_downscales_to_the_requested_size() {
    let texture = preblur(source(8, 4), 4, 2).unwrap();
    let size = texture.image().size(0);
    assert_eq!((size.width.0, size.height.0), (4, 2));
    assert_eq!(texture.decoded_bytes(), 32);
}

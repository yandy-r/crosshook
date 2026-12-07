use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::RenderImage;
use image::{Frame, RgbaImage};

use super::{with_prefetch, CoverState, CoverStore};
use crate::media::cover::{ContentHash, Cover, CoverFailure, CoverKey, TextureSize};
use crate::media::decode::DecodeError;

/// A cover claiming `bytes` decoded bytes (the LRU weight).
fn cover(bytes: usize) -> Cover {
    Cover {
        image: Arc::new(RenderImage::new([Frame::new(RgbaImage::new(1, 1))])),
        colour: None,
        hash: ContentHash::of(&bytes.to_le_bytes()),
        bytes,
    }
}

/// A 1x1 key: its atlas footprint (32 bytes) is below every test weight,
/// so the decoded bytes are the LRU weight.
fn key(app_id: &str) -> CoverKey {
    CoverKey::new(app_id, TextureSize::new(1, 1)).expect("valid id")
}

/// An in-flight handle that counts live requests, like a gpui task whose drop
/// cancels the work.
struct Request(Rc<Cell<usize>>);

impl Drop for Request {
    fn drop(&mut self) {
        self.0.set(self.0.get() - 1);
    }
}

struct Harness {
    store: CoverStore<Request>,
    live: Rc<Cell<usize>>,
    started: Vec<String>,
}

impl Harness {
    fn new(budget: usize) -> Self {
        Self {
            store: CoverStore::new(budget),
            live: Rc::default(),
            started: Vec::new(),
        }
    }

    fn want(&mut self, ids: &[&str]) -> Vec<Cover> {
        let live = &self.live;
        let started = &mut self.started;
        self.store.want(ids.iter().map(|id| key(id)), |key| {
            started.push(key.app_id.clone());
            live.set(live.get() + 1);
            Request(live.clone())
        })
    }
}

#[test]
fn concurrent_requests_for_one_key_start_once() {
    let mut harness = Harness::new(1000);
    harness.want(&["10", "20"]);
    harness.want(&["10", "20"]);
    harness.want(&["20", "10"]);
    let mut started = harness.started.clone();
    started.sort();
    assert_eq!(started, ["10", "20"], "re-wanting never restarts");
    assert_eq!(harness.live.get(), 2);
    assert!(matches!(
        harness.store.state(&key("10")),
        CoverState::Loading
    ));

    harness.store.finish(key("10"), Ok(cover(100)));
    harness.want(&["10", "20"]);
    assert_eq!(
        harness.started.len(),
        2,
        "a cached key is not requested again"
    );
    assert!(matches!(
        harness.store.state(&key("10")),
        CoverState::Ready(_)
    ));
}

#[test]
fn scrolling_away_cancels_the_request_and_drops_its_late_result() {
    let mut harness = Harness::new(1000);
    harness.want(&["10", "20"]);
    harness.want(&["20", "30"]);
    assert_eq!(harness.live.get(), 2, "the request for 10 was dropped");
    assert_eq!(harness.store.in_flight(), 2);

    let late = harness.store.finish(key("10"), Ok(cover(100)));
    assert_eq!(
        late.evicted.len(),
        1,
        "the late cover is handed back, not cached"
    );
    assert_eq!(harness.store.texture_bytes(), 0);

    // Scrolling back starts it again.
    harness.want(&["10"]);
    assert_eq!(harness.started.iter().filter(|id| *id == "10").count(), 2);
}

#[test]
fn covers_no_longer_wanted_are_evicted_least_recently_used_first() {
    let mut harness = Harness::new(250);
    harness.want(&["1", "2", "3"]);
    for id in ["1", "2", "3"] {
        assert!(
            harness
                .store
                .finish(key(id), Ok(cover(100)))
                .evicted
                .is_empty(),
            "wanted covers are never evicted"
        );
    }
    assert_eq!(
        harness.store.texture_bytes(),
        300,
        "over budget while wanted"
    );
    // Showing "1" again makes "2" the least recently used.
    assert!(matches!(
        harness.store.state(&key("1")),
        CoverState::Ready(_)
    ));
    // Scrolled on: "1" and "2" are no longer wanted, and only the least
    // recently used of them goes, down to the budget.
    let evicted = harness.want(&["3", "4"]);
    assert_eq!(evicted.len(), 1);
    assert_eq!(evicted[0].bytes, 100);
    assert_eq!(harness.store.texture_bytes(), 200);
    assert!(matches!(
        harness.store.state(&key("2")),
        CoverState::Loading
    ));
    assert!(matches!(
        harness.store.state(&key("1")),
        CoverState::Ready(_)
    ));

    // A new cover evicts unwanted ones, not wanted ones.
    let finished = harness.store.finish(key("4"), Ok(cover(100)));
    assert_eq!(finished.evicted.len(), 1);
    assert!(matches!(
        harness.store.state(&key("1")),
        CoverState::Loading
    ));
    assert!(matches!(
        harness.store.state(&key("3")),
        CoverState::Ready(_)
    ));

    // An evicted key that is wanted again is requested again.
    harness.want(&["1", "2", "3"]);
    assert_eq!(harness.started.iter().filter(|id| *id == "2").count(), 2);
}

#[test]
fn a_cover_over_the_whole_budget_is_not_cached() {
    let mut harness = Harness::new(50);
    harness.want(&["1"]);
    let finished = harness.store.finish(key("1"), Ok(cover(51)));
    assert_eq!(finished.evicted.len(), 1);
    assert_eq!(harness.store.texture_bytes(), 0);
    assert!(matches!(
        harness.store.state(&key("1")),
        CoverState::Missing
    ));
    harness.want(&["1"]);
    assert_eq!(harness.started.len(), 1, "not reloaded on every pass");
}

#[test]
fn loads_start_in_the_callers_order() {
    let mut harness = Harness::new(1000);
    harness.want(&["30", "10", "20", "40"]);
    assert_eq!(harness.started, ["30", "10", "20", "40"]);
}

#[test]
fn failures_show_missing_and_log_once_per_hash() {
    let mut harness = Harness::new(1000);
    let corrupt = |hash: u8| CoverFailure::Decode {
        hash: ContentHash::of(&[hash]),
        error: DecodeError::Corrupt("bad".into()),
    };
    harness.want(&["1", "2", "3", "4"]);
    let first = harness.store.finish(key("1"), Err(corrupt(7)));
    assert_eq!(first.log, Some(corrupt(7)));
    // Same art bytes behind another profile: logged already.
    assert_eq!(harness.store.finish(key("2"), Err(corrupt(7))).log, None);
    assert!(harness
        .store
        .finish(key("3"), Err(corrupt(8)))
        .log
        .is_some());
    // No art (e.g. offline) is expected and never logged.
    assert_eq!(
        harness
            .store
            .finish(key("4"), Err(CoverFailure::Unavailable))
            .log,
        None
    );
    assert!(matches!(
        harness.store.state(&key("1")),
        CoverState::Missing
    ));
    assert!(matches!(
        harness.store.state(&key("4")),
        CoverState::Missing
    ));

    harness.want(&["1", "4"]);
    assert_eq!(harness.started.len(), 4, "missing keys are not retried");
    harness.store.forget_missing();
    harness.want(&["1", "4"]);
    assert_eq!(harness.started.len(), 6, "until forgotten");
}

#[test]
fn a_load_cancelled_while_wanted_is_not_restarted() {
    // E.g. app shutdown cancels every load: the view must not re-request.
    let mut harness = Harness::new(1000);
    harness.want(&["1"]);
    let finished = harness.store.finish(key("1"), Err(CoverFailure::Cancelled));
    assert!(finished.log.is_none() && finished.evicted.is_empty());
    assert!(matches!(
        harness.store.state(&key("1")),
        CoverState::Missing
    ));
    harness.want(&["1"]);
    assert_eq!(harness.started.len(), 1);
}

#[test]
fn clear_cancels_and_returns_everything() {
    let mut harness = Harness::new(1000);
    harness.want(&["1", "2"]);
    harness.store.finish(key("1"), Ok(cover(10)));
    assert_eq!(harness.store.clear().len(), 1);
    assert_eq!(harness.live.get(), 0);
    assert_eq!(
        (harness.store.texture_bytes(), harness.store.in_flight()),
        (0, 0)
    );
}

#[test]
fn prefetch_adds_one_row_each_side() {
    assert_eq!(with_prefetch(8..16, 4, 100), 4..20);
    assert_eq!(with_prefetch(0..3, 4, 5), 0..5);
    assert_eq!(with_prefetch(5..9, 1, 9), 4..9);
    assert_eq!(with_prefetch(0..0, 0, 0), 0..0);
    assert_eq!(
        with_prefetch(50..60, 4, 10),
        10..10,
        "a stale range past the end is empty"
    );
}

/// A cover that really holds `width` x `height` BGRA pixels.
fn resident_cover(width: u32, height: u32) -> Cover {
    let image = RenderImage::new([Frame::new(RgbaImage::new(width, height))]);
    Cover {
        image: Arc::new(image),
        colour: Some(crate::media::Rgb {
            r: 10,
            g: 20,
            b: 30,
        }),
        hash: ContentHash::of(b"resident"),
        bytes: (width * height * 4) as usize,
    }
}

#[test]
fn releasing_pixels_keeps_the_image_id_and_the_budget_weight() {
    let mut harness = Harness::new(10_000);
    harness.want(&["10"]);
    let cover = resident_cover(20, 30);
    let id = cover.image.id;
    harness.store.finish(key("10"), Ok(cover));
    let other = RenderImage::new([Frame::new(RgbaImage::new(1, 1))]).id;
    assert!(
        !harness.store.release_pixels(&key("10"), other),
        "only the painted texture is released"
    );
    assert!(harness.store.release_pixels(&key("10"), id));

    let CoverState::Ready(released) = harness.store.state(&key("10")) else {
        panic!("the cover stays cached");
    };
    assert!(!released.holds_pixels());
    assert_eq!(released.image.id, id, "the atlas tile stays addressable");
    assert_eq!(released.image.as_bytes(0), Some(&[30, 20, 10, 255][..]));
    assert_eq!(released.bytes, 20 * 30 * 4);
    assert_eq!(
        harness.store.texture_bytes(),
        20 * 30 * 4,
        "the budget now bounds the atlas copy"
    );
    assert!(
        !harness.store.release_pixels(&key("10"), id),
        "a second release is a no-op"
    );
    assert!(!harness.store.release_pixels(&key("20"), id), "unknown key");
}

#[test]
fn a_missing_custom_file_shows_missing_and_is_logged_once_per_file() {
    use crosshook_view_model::profile::editor::ArtKind;

    let custom = |width: u32| {
        CoverKey::for_art(
            "220",
            Some("/media/gone.png"),
            ArtKind::Cover,
            TextureSize::new(width, width),
        )
        .expect("custom key")
    };
    let missing = || CoverFailure::Read("entity not found".into());
    let mut store: CoverStore<()> = CoverStore::new(1000);
    store.want([custom(10), custom(20)], |_| ());

    // Two tile sizes of one missing file: the first failure is logged, the
    // second is not, and both show the placeholder.
    assert_eq!(
        store.finish(custom(10), Err(missing())).log,
        Some(missing())
    );
    assert_eq!(store.finish(custom(20), Err(missing())).log, None);
    assert!(matches!(store.state(&custom(10)), CoverState::Missing));
    assert!(matches!(store.state(&custom(20)), CoverState::Missing));

    // A retry after a resync fails again and stays quiet.
    store.forget_missing();
    store.want([custom(10)], |_| ());
    assert_eq!(store.finish(custom(10), Err(missing())).log, None);
    assert!(matches!(store.state(&custom(10)), CoverState::Missing));
}

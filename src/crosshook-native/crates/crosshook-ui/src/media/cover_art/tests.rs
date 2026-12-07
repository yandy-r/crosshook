//! [`CoverArt`] on gpui with a scripted source: loads are answered by hand,
//! so de-duplication and cancellation are observed at the source.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{AppContext as _, Entity, RenderImage, TestAppContext};
use image::{Frame, RgbaImage};
use tokio::sync::oneshot;

use super::{CoverArt, CoverSource};
use crate::bridge::LocalFuture;
use crate::media::cover::{ContentHash, Cover, CoverFailure, CoverKey, TextureSize};
use crate::media::image_cache::CoverState;

type Reply = oneshot::Sender<Result<Cover, CoverFailure>>;

#[derive(Default)]
struct ScriptedSource {
    loads: RefCell<Vec<(CoverKey, Reply)>>,
}

impl CoverSource for Rc<ScriptedSource> {
    fn load(&self, key: CoverKey) -> LocalFuture<Result<Cover, CoverFailure>> {
        let (reply, answer) = oneshot::channel();
        self.loads.borrow_mut().push((key, reply));
        Box::pin(async move { answer.await.unwrap_or(Err(CoverFailure::Cancelled)) })
    }
}

impl ScriptedSource {
    fn requested(&self) -> Vec<String> {
        self.loads
            .borrow()
            .iter()
            .map(|(key, _)| key.app_id.clone())
            .collect()
    }

    /// Whether the load for `app_id` was cancelled (its future dropped).
    fn cancelled(&self, app_id: &str) -> bool {
        self.loads
            .borrow()
            .iter()
            .find(|(key, _)| key.app_id == app_id)
            .is_some_and(|(_, reply)| reply.is_closed())
    }

    fn answer(&self, app_id: &str, result: Result<Cover, CoverFailure>) {
        let index = self
            .loads
            .borrow()
            .iter()
            .position(|(key, _)| key.app_id == app_id)
            .expect("requested");
        let (_, reply) = self.loads.borrow_mut().remove(index);
        let _ = reply.send(result);
    }
}

/// A 1x1 key: its atlas footprint is below every test weight.
fn key(app_id: &str) -> CoverKey {
    CoverKey::new(app_id, TextureSize::new(1, 1)).expect("valid id")
}

fn cover(bytes: usize) -> Cover {
    Cover {
        image: Arc::new(RenderImage::new([Frame::new(RgbaImage::new(1, 1))])),
        colour: None,
        hash: ContentHash::of(&bytes.to_le_bytes()),
        bytes,
    }
}

fn setup(cx: &mut TestAppContext, budget: usize) -> (Entity<CoverArt>, Rc<ScriptedSource>) {
    let source = Rc::new(ScriptedSource::default());
    let shared: Rc<dyn CoverSource> = Rc::new(source.clone());
    let art = cx.new(|cx| CoverArt::with_budget(shared, budget, cx));
    (art, source)
}

fn want(art: &Entity<CoverArt>, ids: &[&str], cx: &mut TestAppContext) {
    art.update(cx, |art, cx| art.want(ids.iter().map(|id| key(id)), cx));
    cx.run_until_parked();
}

fn state(art: &Entity<CoverArt>, id: &str, cx: &mut TestAppContext) -> CoverState {
    art.update(cx, |art, _| art.state(&key(id)))
}

#[gpui::test]
fn concurrent_wants_load_each_key_once(cx: &mut TestAppContext) {
    let (art, source) = setup(cx, 1000);
    want(&art, &["1", "2"], cx);
    want(&art, &["2", "1"], cx);
    want(&art, &["1", "2"], cx);
    let mut requested = source.requested();
    requested.sort();
    assert_eq!(requested, ["1", "2"]);

    source.answer("1", Ok(cover(10)));
    cx.run_until_parked();
    assert!(matches!(state(&art, "1", cx), CoverState::Ready(_)));
    assert!(matches!(state(&art, "2", cx), CoverState::Loading));
    want(&art, &["1", "2"], cx);
    assert_eq!(source.requested(), ["2"], "only the open load remains");
}

#[gpui::test]
fn a_tile_scrolled_away_cancels_its_load(cx: &mut TestAppContext) {
    let (art, source) = setup(cx, 1000);
    want(&art, &["1", "2"], cx);
    want(&art, &["2", "3"], cx);
    assert!(source.cancelled("1"), "the load future for 1 was dropped");
    assert!(!source.cancelled("2"));
    assert_eq!(art.read_with(cx, |art, _| art.in_flight()), 2);
}

#[gpui::test]
fn covers_scrolled_away_are_evicted_down_to_the_budget(cx: &mut TestAppContext) {
    let (art, source) = setup(cx, 250);
    want(&art, &["1", "2", "3"], cx);
    for id in ["1", "2", "3"] {
        source.answer(id, Ok(cover(100)));
        cx.run_until_parked();
    }
    assert_eq!(
        art.read_with(cx, |art, _| art.texture_bytes()),
        300,
        "wanted covers stay"
    );
    want(&art, &["2", "3"], cx);
    assert_eq!(art.read_with(cx, |art, _| art.texture_bytes()), 200);
    assert!(
        matches!(state(&art, "1", cx), CoverState::Loading),
        "oldest evicted"
    );
    assert!(matches!(state(&art, "3", cx), CoverState::Ready(_)));
}

#[gpui::test]
fn an_art_change_evicts_ready_textures_and_reloads_once(cx: &mut TestAppContext) {
    let (art, source) = setup(cx, 1000);
    want(&art, &["1"], cx);
    source.answer("1", Ok(cover(100)));
    cx.run_until_parked();
    assert_eq!(art.read_with(cx, |art, _| art.texture_bytes()), 100);
    art.update(cx, CoverArt::invalidate_all);
    assert_eq!(art.read_with(cx, |art, _| art.texture_bytes()), 0);
    assert!(matches!(state(&art, "1", cx), CoverState::Loading));
    want(&art, &["1"], cx);
    want(&art, &["1"], cx);
    assert_eq!(
        source.requested(),
        ["1"],
        "only the replacement load remains"
    );
    source.answer("1", Ok(cover(100)));
    cx.run_until_parked();
    assert!(matches!(state(&art, "1", cx), CoverState::Ready(_)));
}

#[gpui::test]
fn missing_art_is_retried_only_on_request(cx: &mut TestAppContext) {
    let (art, source) = setup(cx, 1000);
    want(&art, &["1"], cx);
    source.answer("1", Err(CoverFailure::Unavailable));
    cx.run_until_parked();
    assert!(matches!(state(&art, "1", cx), CoverState::Missing));
    want(&art, &["1"], cx);
    assert!(source.requested().is_empty());
    art.update(cx, |art, _| art.retry_missing());
    want(&art, &["1"], cx);
    assert_eq!(source.requested(), ["1"]);
}

#[gpui::test]
fn an_atlas_reset_drops_the_cache_and_the_next_want_reloads(cx: &mut TestAppContext) {
    let (art, source) = setup(cx, 1000);
    want(&art, &["1"], cx);
    source.answer("1", Ok(cover(100)));
    cx.run_until_parked();
    want(&art, &["1"], cx);
    assert!(source.requested().is_empty(), "cached: nothing to load");

    art.update(cx, |art, _| art.simulate_atlas_reset());
    want(&art, &["1"], cx);
    assert_eq!(
        source.requested(),
        ["1"],
        "released covers cannot re-upload"
    );
    assert_eq!(art.read_with(cx, |art, _| art.texture_bytes()), 0);
    source.answer("1", Ok(cover(100)));
    cx.run_until_parked();
    assert!(matches!(state(&art, "1", cx), CoverState::Ready(_)));
}

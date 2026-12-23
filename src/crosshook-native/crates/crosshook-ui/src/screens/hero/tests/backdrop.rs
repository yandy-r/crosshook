//! The background art behind the header (YAN-3406): source precedence, the
//! pre-blurred texture, and the plain header when there is nothing to show.

use std::sync::Arc;

use crosshook_view_model::profile::editor::ArtKind;
use crosshook_widgets::theme::{Contrast, ThemeOptions};
use gpui::{Bounds, Pixels, RenderImage};
use image::{Frame, Rgba, RgbaImage};
use tokio::sync::oneshot;

use super::*;
use crate::media::{ContentHash, Rgb};
use crate::theme::backdrop::BackdropCache;

/// Which art a load asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Art {
    /// The profile's own background file.
    Custom,
    /// Automatic background art.
    Background,
    /// The Steam header art.
    Header,
    Portrait,
}

fn art_of(key: &CoverKey) -> Art {
    match key.kind {
        ArtKind::Background if key.custom_path.is_some() => Art::Custom,
        ArtKind::Background => Art::Background,
        ArtKind::Cover => Art::Header,
        ArtKind::Portrait => Art::Portrait,
    }
}

type Reply = oneshot::Sender<Result<Cover, CoverFailure>>;

/// Serves a solid cover for each art in `available`; everything else is
/// missing. Held loads wait for [`Self::release`].
#[derive(Clone, Default)]
struct Covers {
    available: Rc<RefCell<Vec<Art>>>,
    loads: Rc<RefCell<Vec<Art>>>,
    hold: Rc<Cell<bool>>,
    held: Rc<RefCell<Vec<(CoverKey, Reply)>>>,
}

impl Covers {
    fn answer(&self, key: &CoverKey) -> Result<Cover, CoverFailure> {
        let art = art_of(key);
        if !self.available.borrow().contains(&art) {
            return Err(CoverFailure::Unavailable);
        }
        let (width, height) = (key.size.width(), key.size.height());
        let shade = 40 * (art as u8 + 1);
        let pixels = RgbaImage::from_pixel(width, height, Rgba([shade, 90, 160, 255]));
        Ok(Cover {
            image: Arc::new(RenderImage::new([Frame::new(pixels)])),
            colour: Some(Rgb {
                r: 160,
                g: 90,
                b: shade,
            }),
            hash: ContentHash::of(
                format!("{art:?} {} {:?}", key.app_id, key.custom_path).as_bytes(),
            ),
            bytes: key.size.bytes(),
        })
    }

    fn release(&self) {
        self.hold.set(false);
        for (key, reply) in self.held.borrow_mut().drain(..) {
            let _ = reply.send(self.answer(&key));
        }
    }

    /// The backdrop loads so far (without portraits), forgetting them.
    fn take_loads(&self) -> Vec<Art> {
        let loads = std::mem::take(&mut *self.loads.borrow_mut());
        loads
            .into_iter()
            .filter(|&art| art != Art::Portrait)
            .collect()
    }
}

impl CoverSource for Covers {
    fn load(&self, key: CoverKey) -> LocalFuture<Result<Cover, CoverFailure>> {
        self.loads.borrow_mut().push(art_of(&key));
        if !self.hold.get() {
            return Box::pin(ready(self.answer(&key)));
        }
        let (reply, answer) = oneshot::channel();
        self.held.borrow_mut().push((key, reply));
        Box::pin(async move { answer.await.unwrap_or(Err(CoverFailure::Cancelled)) })
    }
}

/// The shell with `available` art and `custom` as every profile's background.
fn open_with_art<'a>(
    cx: &'a mut TestAppContext,
    custom: &str,
    available: &[Art],
) -> (Entity<Shell>, &'a mut VisualTestContext, Harness, Covers) {
    let (mut host, harness) = shell_host();
    {
        let mut backend = harness.backend.borrow_mut();
        backend.background_art = custom.to_owned();
        let mut cards = cards();
        cards[1].steam_app_id = "200".into();
        backend.profile_cards = Some(cards);
    }
    let covers = Covers::default();
    covers.available.borrow_mut().extend(available);
    let hero = host.hero.as_mut().expect("hero host");
    hero.covers = Rc::new(covers.clone());
    hero.backdrop = Some(BackdropCache::for_simulator(cx.background_executor.clone()));
    let (view, cx) = open_with_host(cx, host);
    (view, cx, harness, covers)
}

fn header(cx: &mut VisualTestContext) -> Bounds<Pixels> {
    cx.debug_bounds("hero.header").expect("header drawn")
}

fn has_art(cx: &mut VisualTestContext) -> bool {
    cx.debug_bounds("hero.backdrop-image").is_some()
}

fn has_panel(cx: &mut VisualTestContext) -> bool {
    has_art(cx) || cx.debug_bounds("hero.backdrop-loading").is_some()
}

#[gpui::test]
fn the_custom_background_is_drawn_behind_the_whole_header(cx: &mut TestAppContext) {
    let (view, cx, _harness, covers) = open_with_art(
        cx,
        "/art/background.png",
        &[Art::Custom, Art::Background, Art::Header],
    );
    enter_alpha(&view, cx);
    let image = cx
        .debug_bounds("hero.backdrop-image")
        .expect("background art drawn");
    assert_eq!(image, header(cx));
    assert_eq!(cx.debug_bounds("hero.backdrop-scrim"), Some(image));
    // The texture is cropped to the panel, not drawn past its corners.
    assert_eq!(cx.debug_bounds("hero.backdrop-texture"), Some(image));
    let portrait = cx.debug_bounds("hero.portrait").expect("portrait drawn");
    assert!(image.contains(&portrait.origin) && image.contains(&portrait.bottom_right()));
    // The custom file wins, so no automatic art is fetched.
    assert_eq!(covers.take_loads(), [Art::Custom]);

    // One texture serves every window size.
    cx.simulate_resize(size(px(2560.), px(1440.)));
    settle(cx);
    assert!(has_art(cx));
    assert_eq!(covers.take_loads(), []);
}

#[gpui::test]
fn missing_art_falls_back_in_order(cx: &mut TestAppContext) {
    let custom = "/art/gone.png";
    for (custom, available, loads) in [
        (custom, Art::Background, &[Art::Custom, Art::Background][..]),
        (
            custom,
            Art::Header,
            &[Art::Custom, Art::Background, Art::Header][..],
        ),
        ("", Art::Background, &[Art::Background][..]),
        ("", Art::Header, &[Art::Background, Art::Header][..]),
    ] {
        let (view, cx, _harness, covers) = open_with_art(cx, custom, &[available]);
        enter_alpha(&view, cx);
        assert!(has_art(cx), "{custom:?} with {available:?}");
        assert_eq!(covers.take_loads(), loads, "{custom:?} with {available:?}");
    }
}

#[gpui::test]
fn a_game_without_art_keeps_the_plain_header(cx: &mut TestAppContext) {
    let plain = {
        let (view, cx, _harness) = open(cx);
        enter_alpha(&view, cx);
        header(cx)
    };
    let (view, cx, harness, covers) = open_with_art(cx, "", &[]);
    enter_alpha(&view, cx);
    assert!(!has_panel(cx));
    assert_eq!(header(cx), plain);

    // A reload asks again, without moving the header meanwhile.
    covers.take_loads();
    covers.hold.set(true);
    let reload = || {
        harness
            .hero_events
            .send(UiEvent::Resync)
            .expect("resync event");
    };
    reload();
    settle(cx);
    assert_eq!(covers.take_loads(), [Art::Background]);
    assert!(!has_panel(cx));
    assert_eq!(header(cx), plain);

    // Art that turned up since is shown.
    covers.available.borrow_mut().push(Art::Background);
    covers.release();
    settle(cx);
    assert!(has_art(cx));
}

#[gpui::test]
fn high_contrast_loads_and_draws_no_background(cx: &mut TestAppContext) {
    let (view, cx, _harness, covers) = open_with_art(cx, "/art/background.png", &[Art::Custom]);
    let set_contrast = |cx: &mut VisualTestContext, contrast| {
        cx.update(|window, cx| {
            Theme::set_global(
                Theme::new(ThemeOptions {
                    contrast,
                    ..ThemeOptions::default()
                }),
                cx,
            );
            window.refresh();
        });
        settle(cx);
    };
    set_contrast(cx, Contrast::High);
    enter_alpha(&view, cx);
    assert!(!has_panel(cx));
    assert_eq!(covers.take_loads(), []);

    // Turning it off shows the art; turning it on again removes it.
    set_contrast(cx, Contrast::Standard);
    assert!(has_art(cx));
    set_contrast(cx, Contrast::High);
    assert!(!has_panel(cx));
}

#[gpui::test]
fn loading_art_reserves_the_panel_and_an_art_change_keeps_the_old_art(cx: &mut TestAppContext) {
    let (view, cx, harness, covers) = open_with_art(cx, "/art/background.png", &[Art::Custom]);
    covers.hold.set(true);
    enter_alpha(&view, cx);
    assert!(cx.debug_bounds("hero.backdrop-loading").is_some());
    let loading = header(cx);
    covers.release();
    settle(cx);
    assert!(has_art(cx));
    assert_eq!(header(cx), loading, "the header does not move");
    covers.take_loads();

    covers.hold.set(true);
    harness
        .hero_events
        .send(UiEvent::GameArtChanged)
        .expect("art event");
    settle(cx);
    assert_eq!(covers.take_loads(), [Art::Custom]);
    assert!(has_art(cx), "the old art stays until the new one is here");
    // The new file turns out to be unusable, and there is no other art.
    covers.available.borrow_mut().clear();
    covers.release();
    settle(cx);
    assert!(!has_panel(cx));
}

/// After `switch`, the header shows nothing of the art before it:
/// not while the profile loads, and not while the new art does.
fn assert_switch_drops_the_art(
    cx: &mut TestAppContext,
    switch: impl FnOnce(&mut HeroScreen, &[ProfileCard], &mut gpui::Context<HeroScreen>),
) {
    let (view, cx, harness, covers) = open_with_art(cx, "/art/one.png", &[Art::Custom]);
    enter_alpha(&view, cx);
    assert!(has_art(cx));

    covers.hold.set(true);
    let cards = {
        let mut backend = harness.backend.borrow_mut();
        backend.background_art = "/art/two.png".into();
        backend.held_profiles = Some(Vec::new());
        backend.profile_cards.clone().expect("cards")
    };
    hero(&view, cx).update(cx, |screen, cx| switch(screen, &cards, cx));
    settle(cx);
    assert!(!has_art(cx), "gone while the profile loads");
    harness.backend.borrow_mut().held_profiles = None;
    settle(cx);
    assert!(!has_art(cx), "gone while the new art loads");
    assert!(has_panel(cx));
    covers.release();
    settle(cx);
    assert!(has_art(cx));
}

#[gpui::test]
fn another_game_never_shows_the_previous_art(cx: &mut TestAppContext) {
    assert_switch_drops_the_art(cx, |screen, cards, cx| {
        screen.open(
            &cards[1],
            crosshook_view_model::hero::TabRequest::Remembered,
            cx,
        );
    });
}

#[gpui::test]
fn another_profile_of_the_game_never_keeps_the_previous_art(cx: &mut TestAppContext) {
    assert_switch_drops_the_art(cx, |screen, _, cx| {
        screen.send(
            crosshook_view_model::hero::HeroIntent::SelectProfile("alpha-coop".into()),
            cx,
        );
    });
}

/// A game without an App ID has no art to expect until its profile names a custom file; that
/// file then gets the loading panel, not a late jump of the header.
#[gpui::test]
fn custom_art_without_an_app_id_reserves_the_panel(cx: &mut TestAppContext) {
    let (view, cx, harness, covers) = open_with_art(cx, "/art/one.png", &[Art::Custom]);
    let mut beta = harness
        .backend
        .borrow()
        .profile_cards
        .clone()
        .expect("cards")[1]
        .clone();
    beta.steam_app_id.clear();
    let library = view.read_with(cx, |shell, _| shell.library().clone());
    library.update(cx, |screen, cx| {
        screen.send(
            crosshook_view_model::library::LibraryIntent::ProfilesLoaded(Ok(vec![beta.clone()])),
            cx,
        );
    });
    covers.hold.set(true);
    harness.backend.borrow_mut().held_profiles = Some(Vec::new());
    enter_alpha(&view, cx);
    assert!(!has_panel(cx), "nothing to expect yet");
    harness.backend.borrow_mut().held_profiles = None;
    settle(cx);
    assert!(cx.debug_bounds("hero.backdrop-loading").is_some());
    covers.release();
    settle(cx);
    assert!(has_art(cx));
}

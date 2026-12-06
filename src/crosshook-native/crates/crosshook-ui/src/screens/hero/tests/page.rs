//! Hero Detail as a page (YAN-797): the wheel scrolls the one page scroll container from any
//! tab, the Deck layout has no inspector, and no tab overflows the window sideways at the
//! viewports Classic's smoke suite sweeps.

use crosshook_view_model::library::LibraryIntent;
use gpui::{point, Bounds, Pixels, ScrollDelta, ScrollEvent};

use super::launch_options::open_with_options;
use super::profile_navigation::open_editor_with;
use super::*;
use crate::shell::layout::Bucket;
use crate::shell::view::RegionProbe;

/// The viewports of Classic's `SWEEP_VIEWPORTS` plus the Deck's 1024x800.
const VIEWPORTS: [(f32, f32); 5] = [
    (1280.0, 800.0),
    (1920.0, 1080.0),
    (2560.0, 1440.0),
    (3440.0, 1440.0),
    (1024.0, 800.0),
];

/// The page's vertical scroll offset (negative once scrolled down).
fn page_offset(view: &Entity<Shell>, cx: &mut VisualTestContext) -> f32 {
    hero(view, cx).read_with(cx, |s, _| f32::from(s.scroll_handle().offset().y))
}

/// Turns the wheel by `dy` pixels (negative scrolls down) over `at`.
fn wheel(cx: &mut VisualTestContext, at: Bounds<Pixels>, dy: f32) {
    // An inner point, as Classic hovers 20px into the target.
    let position = at.origin + point(gpui::px(20.), gpui::px(20.));
    cx.simulate_event(ScrollEvent {
        position,
        delta: ScrollDelta::Pixels(point(gpui::px(0.), gpui::px(dy))),
        ..Default::default()
    });
    settle(cx);
}

/// Wheeling over `target` (a drawn selector inside the tab) scrolls the page down and, turned
/// back, returns it.
fn assert_wheel_scrolls_the_page(
    view: &Entity<Shell>,
    cx: &mut VisualTestContext,
    target: &'static str,
) {
    let bounds = cx
        .debug_bounds(target)
        .unwrap_or_else(|| panic!("{target} drawn"));
    let window = cx.update(|window, _| window.viewport_size());
    assert!(
        bounds.origin.y + gpui::px(20.) < window.height,
        "{target} starts inside the window: {bounds:?}"
    );
    let before = page_offset(view, cx);
    assert_eq!(before, 0.0, "the page starts at the top");

    wheel(cx, bounds, -200.0);
    let after = page_offset(view, cx);
    assert!(after < before, "the wheel scrolled the page: {after}");

    wheel(cx, bounds, 200.0);
    assert!(
        page_offset(view, cx) >= before,
        "the opposite turn scrolls back"
    );
}

/// Classic: smoke.spec.ts › library inspector › the wheel over Hero Detail Overview scrolls the
/// Library route (1280x800).
#[gpui::test]
fn the_wheel_over_the_overview_scrolls_the_hero_page(cx: &mut TestAppContext) {
    let (view, cx, _) = open(cx);
    cx.simulate_resize(size(px(1280.), px(800.)));
    enter_alpha(&view, cx);
    assert_eq!(tab(&view, cx), Some(HeroTab::Overview));
    assert_wheel_scrolls_the_page(&view, cx, "hero.panel");
}

/// Classic: smoke.spec.ts › library inspector › the wheel over Hero Detail Profiles scrolls the
/// Library route (1280x800): the wheel lands on the embedded Profile editor.
#[gpui::test]
fn the_wheel_over_the_profiles_tab_scrolls_the_hero_page(cx: &mut TestAppContext) {
    let (view, _, _, cx) = open_editor_with(cx, |_, _| {}, |_| {});
    cx.simulate_resize(size(px(1280.), px(800.)));
    settle(cx);
    assert_eq!(tab(&view, cx), Some(HeroTab::Profiles));
    assert_wheel_scrolls_the_page(&view, cx, "profile-editor");
}

/// Classic: smoke.spec.ts › hero detail works at deck width without inspector (1024x800): the
/// shell is in the Deck bucket with no inspector region, Hero Detail is drawn, and Back closes
/// it with focus on the Library grid.
#[gpui::test]
fn hero_detail_works_at_deck_width_without_the_inspector(cx: &mut TestAppContext) {
    let (view, cx, _) = open(cx);
    let layout_at = |cx: &mut VisualTestContext| {
        view.read_with(cx, |shell, _| shell.layout())
            .expect("laid out")
    };

    // The control: one bucket up the inspector is part of the layout.
    cx.simulate_resize(size(px(1280.), px(800.)));
    cx.run_until_parked();
    assert_eq!(layout_at(cx).key.bucket, Bucket::Narrow);
    assert!(layout_at(cx).inspector, "1280x800 has an inspector");

    cx.simulate_resize(size(px(1024.), px(800.)));
    enter_alpha(&view, cx);
    let layout = layout_at(cx);
    assert_eq!(layout.key.bucket, Bucket::Deck);
    assert!(!layout.inspector, "the Deck layout has no inspector");

    // Drawn regions, not just the layout: the body is, the inspector is not.
    let probe = RegionProbe::default();
    view.update(cx, |shell, _| shell.set_probe(probe.clone()));
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    {
        let drawn = probe.borrow();
        assert!(drawn.contains_key("body"), "{:?}", drawn.keys());
        assert!(
            !drawn.contains_key("inspector"),
            "no inspector region: {:?}",
            drawn.keys()
        );
    }
    assert!(hero(&view, cx).read_with(cx, |s, _| s.view_model().is_open()));
    assert!(cx.debug_bounds("hero.panel").is_some(), "Hero Detail drawn");

    focus(&view, cx, BACK_ID);
    cx.simulate_keystrokes("enter");
    settle(cx);
    assert!(!hero(&view, cx).read_with(cx, |s, _| s.view_model().is_open()));
    assert_eq!(focused(&view, cx).as_deref(), Some("library.grid"));
}

/// The hero panel and every selector in `selectors` are drawn inside the window horizontally,
/// and no selector ends past the panel.
fn assert_no_horizontal_overflow(
    cx: &mut VisualTestContext,
    (width, height): (f32, f32),
    tab: &str,
    selectors: &[&'static str],
) {
    // Edge snapping, as the HiDPI layout tests allow.
    const EPSILON: f32 = 0.5;
    let panel = cx.debug_bounds("hero.panel").expect("hero.panel drawn");
    let (panel_left, panel_right) = (
        f32::from(panel.origin.x),
        f32::from(panel.origin.x + panel.size.width),
    );
    assert!(
        panel_left >= -EPSILON && panel_right <= width + EPSILON,
        "[{width}x{height}] {tab}: hero.panel {panel_left}..{panel_right} must sit inside the window"
    );
    for selector in selectors {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("[{width}x{height}] {tab}: {selector} drawn"));
        let (left, right) = (
            f32::from(bounds.origin.x),
            f32::from(bounds.origin.x + bounds.size.width),
        );
        assert!(
            left >= -EPSILON && right <= width + EPSILON,
            "[{width}x{height}] {tab}: {selector} {left}..{right} must sit inside the window"
        );
        assert!(
            right <= panel_right + EPSILON,
            "[{width}x{height}] {tab}: {selector} ends at {right}, past the panel ({panel_right})"
        );
    }
}

/// Classic: smoke.spec.ts › hero detail responsive no-horizontal-overflow › launch-options tab
/// (1280x800, 1920x1080, 2560x1440, 3440x1440, 1024x800).
#[gpui::test]
fn the_launch_options_tab_does_not_overflow_horizontally(cx: &mut TestAppContext) {
    let (view, cx, _fake) = open_with_options(cx);
    enter_alpha(&view, cx);
    hero(&view, cx).update(cx, |s, cx| {
        s.send(
            crosshook_view_model::hero::HeroIntent::SelectTab(HeroTab::LaunchOptions),
            cx,
        );
    });
    for viewport in VIEWPORTS {
        cx.simulate_resize(size(px(viewport.0), px(viewport.1)));
        settle(cx);
        assert_eq!(tab(&view, cx), Some(HeroTab::LaunchOptions));
        assert_no_horizontal_overflow(
            cx,
            viewport,
            "launch-options",
            &[
                "hero.header",
                "hero.tabs",
                "hero.launch-options",
                "launch.options",
                "launch.tabs",
                "launch.options.body",
            ],
        );
    }
}

/// Classic: smoke.spec.ts › hero detail responsive no-horizontal-overflow › profiles tab, at the
/// same five viewports, with the Profile editor mounted.
#[gpui::test]
fn the_profiles_tab_does_not_overflow_horizontally(cx: &mut TestAppContext) {
    let (view, _, _, cx) = open_editor_with(cx, |_, _| {}, |_| {});
    for viewport in VIEWPORTS {
        cx.simulate_resize(size(px(viewport.0), px(viewport.1)));
        settle(cx);
        assert_eq!(tab(&view, cx), Some(HeroTab::Profiles));
        assert_no_horizontal_overflow(
            cx,
            viewport,
            "profiles",
            &["hero.header", "hero.tabs", "profile-editor"],
        );
    }
}

/// Classic keeps the Library inspector beside Hero Detail and hides only the context rail
/// (`contextRailVariants.ts`): the inspector is drawn at the narrow, desk and ultrawide widths
/// and shows the open game (YAN-3229), while the context rail stays hidden even at 3440 px.
#[gpui::test]
fn hero_detail_keeps_the_inspector_and_hides_the_context_rail(cx: &mut TestAppContext) {
    let (view, cx, _) = open(cx);
    enter_alpha(&view, cx);
    let probe = RegionProbe::default();
    view.update(cx, |shell, _| shell.set_probe(probe.clone()));
    for (width, height) in [
        (1280.0, 800.0),
        (1440.0, 900.0),
        (1920.0, 1080.0),
        (2560.0, 1440.0),
        (3440.0, 1440.0),
    ] {
        cx.simulate_resize(size(px(width), px(height)));
        probe.borrow_mut().clear();
        settle(cx);
        assert!(hero(&view, cx).read_with(cx, |s, _| s.view_model().is_open()));
        let drawn = probe.borrow().keys().copied().collect::<Vec<_>>();
        assert!(
            drawn.contains(&"inspector"),
            "[{width}x{height}] the inspector is drawn beside Hero Detail: {drawn:?}"
        );
        assert!(
            !drawn.contains(&"context-rail"),
            "[{width}x{height}] the context rail stays hidden in detail mode: {drawn:?}"
        );
    }
    // The inspector is the Library's, on the open game: its actions are focusable.
    focus(&view, cx, "library.inspector.launch");
    let selected = view.read_with(cx, |shell, cx| {
        shell.library().and_then(|library| {
            library
                .read(cx)
                .view_model()
                .selected()
                .map(|c| c.name.clone())
        })
    });
    let game = hero(&view, cx).read_with(cx, |s, _| s.view_model().game().map(str::to_owned));
    assert_eq!(selected, game, "the inspector shows the open game");
}

/// History Back and Forward across two games keep the inspector on the open game: the Library
/// selection follows the restored Hero (review of YAN-3229).
#[gpui::test]
fn history_keeps_the_inspector_on_the_restored_game(cx: &mut TestAppContext) {
    let (view, cx, _) = open(cx);
    let library = view.read_with(cx, |shell, _| shell.library().cloned().expect("library"));
    let selected = |cx: &mut VisualTestContext| {
        library.read_with(cx, |screen, _| {
            screen.view_model().selected().map(|card| card.name.clone())
        })
    };
    let game = |cx: &mut VisualTestContext| {
        hero(&view, cx).read_with(cx, |s, _| s.view_model().game().map(str::to_owned))
    };
    // Hero for alpha, the Library from the sidebar (a new history entry), then Hero for beta.
    enter_alpha(&view, cx);
    view.update_in(cx, |shell, window, cx| {
        shell.navigate(Route::Library, window, cx);
    });
    settle(cx);
    focus(&view, cx, "library.grid");
    library.update(cx, |screen, cx| {
        screen.send(LibraryIntent::Select(Some("beta".to_owned())), cx);
    });
    settle(cx);
    cx.simulate_keystrokes("enter");
    settle(cx);
    assert_eq!(game(cx).as_deref(), Some("beta"));

    // Back twice: the Library, then Hero for alpha.
    view.update_in(cx, Shell::go_back);
    settle(cx);
    view.update_in(cx, Shell::go_back);
    settle(cx);
    assert_eq!(game(cx).as_deref(), Some("alpha"));
    assert_eq!(
        selected(cx),
        game(cx),
        "the inspector shows the restored game"
    );

    // Forward twice: Hero for beta again.
    view.update_in(cx, Shell::go_forward);
    settle(cx);
    view.update_in(cx, Shell::go_forward);
    settle(cx);
    assert_eq!(game(cx).as_deref(), Some("beta"));
    assert_eq!(
        selected(cx),
        game(cx),
        "the inspector shows the restored game"
    );
}

//! Tab strips in a column narrower than their tabs (YAN-3230). A 960 px window at
//! `ui_scale = 1.5` is the Deck bucket, and neither the Hero strip nor the Launch options
//! sub-tab strip fits it: each keeps its tabs at their natural width and scrolls sideways,
//! shift+wheel scrolls it (a plain wheel still scrolls the page), and the arrow keys scroll the
//! tab they focus into view.

use gpui::{point, Bounds, Pixels, ScrollDelta, ScrollEvent};

use super::launch_options::open_with_options;
use super::*;
use crosshook_widgets::theme::ThemeOptions;

/// Edge snapping, as the HiDPI layout tests allow.
const EPSILON: f32 = 0.5;

/// A raised UI scale with reduced motion, so a reveal jumps instead of animating.
fn set_scale(cx: &mut VisualTestContext, ui_scale: f32) {
    cx.update(|_, cx| {
        Theme::set_global(
            Theme::new(ThemeOptions {
                ui_scale,
                reduced_motion: true,
                ..ThemeOptions::default()
            }),
            cx,
        );
    });
}

fn bounds(cx: &mut VisualTestContext, selector: &'static str) -> Bounds<Pixels> {
    cx.debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} drawn"))
}

fn tab_bounds(cx: &mut VisualTestContext, prefix: &str, index: usize) -> Bounds<Pixels> {
    // `debug_bounds` takes a static selector; a test leaks a few short strings.
    bounds(
        cx,
        Box::leak(format!("tab:{prefix}.{index}").into_boxed_str()),
    )
}

/// The tab widths of a strip with `count` tabs.
fn widths(cx: &mut VisualTestContext, prefix: &str, count: usize) -> Vec<f32> {
    (0..count)
        .map(|index| f32::from(tab_bounds(cx, prefix, index).size.width))
        .collect()
}

fn assert_inside(cx: &mut VisualTestContext, strip: &'static str, tab: Bounds<Pixels>, what: &str) {
    let strip = bounds(cx, strip);
    let (left, right) = (f32::from(tab.left()), f32::from(tab.right()));
    assert!(
        left >= f32::from(strip.left()) - EPSILON && right <= f32::from(strip.right()) + EPSILON,
        "{what}: {left}..{right} must be visible in the strip {strip:?}"
    );
}

/// Scrolls by `(dx, dy)` over the start of `at`; shift+wheel arrives as `dx`.
fn wheel(cx: &mut VisualTestContext, at: Bounds<Pixels>, (dx, dy): (f32, f32)) {
    let position = at.origin + point(gpui::px(10.), gpui::px(5.));
    cx.simulate_event(ScrollEvent {
        position,
        delta: ScrollDelta::Pixels(point(gpui::px(dx), gpui::px(dy))),
        ..Default::default()
    });
    settle(cx);
}

/// The Launch options sub-tabs: natural widths at the Deck width, shift+wheel scrolls the strip,
/// and walking right to the last tab leaves it fully visible.
#[gpui::test]
fn the_launch_options_sub_tabs_scroll_sideways_at_a_raised_ui_scale(cx: &mut TestAppContext) {
    let (view, cx, _fake) = open_with_options(cx);
    set_scale(cx, 1.5);
    // The natural widths, where the strip fits.
    cx.simulate_resize(size(px(3440.), px(1440.)));
    enter_alpha(&view, cx);
    hero(&view, cx).update(cx, |s, cx| {
        s.send(
            crosshook_view_model::hero::HeroIntent::SelectTab(HeroTab::LaunchOptions),
            cx,
        );
    });
    settle(cx);
    let count = hero(&view, cx).read_with(cx, |s, cx| {
        s.launch_options().expect("mounted").read(cx).tabs().len()
    });
    let natural = widths(cx, "launch.tab", count);

    cx.simulate_resize(size(px(960.), px(800.)));
    settle(cx);
    assert_eq!(
        widths(cx, "launch.tab", count),
        natural,
        "the tabs keep their natural width instead of squeezing"
    );
    let strip = bounds(cx, "launch.tabs");
    let last = tab_bounds(cx, "launch.tab", count - 1);
    assert!(
        last.right() > strip.right(),
        "the strip is wider than its column: {last:?} past {strip:?}"
    );

    // Shift+wheel over the strip scrolls it sideways, and back.
    let first = tab_bounds(cx, "launch.tab", 0);
    wheel(cx, strip, (-120.0, 0.0));
    assert!(
        tab_bounds(cx, "launch.tab", 0).left() < first.left(),
        "shift+wheel scrolled the strip"
    );
    wheel(cx, strip, (120.0, 0.0));
    assert_eq!(tab_bounds(cx, "launch.tab", 0).left(), first.left());
    // A plain wheel over the strip scrolls the page, not the strip.
    let page = hero(&view, cx).read_with(cx, |s, _| s.scroll_handle().offset().y);
    wheel(cx, strip, (0.0, -120.0));
    assert_eq!(tab_bounds(cx, "launch.tab", 0).left(), first.left());
    assert!(
        hero(&view, cx).read_with(cx, |s, _| s.scroll_handle().offset().y) < page,
        "the plain wheel scrolled the page"
    );

    // The arrows walk to the last tab and scroll it into view.
    focus(&view, cx, "launch.tab.0");
    for _ in 1..count {
        cx.simulate_keystrokes("right");
        settle(cx);
    }
    assert_eq!(
        focused(&view, cx),
        Some(format!("launch.tab.{}", count - 1))
    );
    let last = tab_bounds(cx, "launch.tab", count - 1);
    assert_inside(cx, "launch.tabs", last, "the focused last sub-tab");
    // Home goes back to the first tab and scrolls it into view again.
    cx.simulate_keystrokes("home");
    settle(cx);
    let first = tab_bounds(cx, "launch.tab", 0);
    assert_inside(cx, "launch.tabs", first, "the focused first sub-tab");
}

/// The Hero strip clips the same way at that width: it scrolls too, and the arrows reveal the
/// tab they focus.
#[gpui::test]
fn the_hero_tabs_scroll_sideways_at_a_raised_ui_scale(cx: &mut TestAppContext) {
    let (view, cx, _) = open(cx);
    set_scale(cx, 1.5);
    cx.simulate_resize(size(px(3440.), px(1440.)));
    enter_alpha(&view, cx);
    let count = hero(&view, cx).read_with(cx, |s, _| s.view_model().visible_tabs().len());
    let natural = widths(cx, "hero.tab", count);

    cx.simulate_resize(size(px(960.), px(800.)));
    settle(cx);
    assert_eq!(
        widths(cx, "hero.tab", count),
        natural,
        "the Hero tabs keep their natural width"
    );
    let strip = bounds(cx, "hero.tabs");
    assert!(
        tab_bounds(cx, "hero.tab", count - 1).right() > strip.right(),
        "the Hero strip is wider than its column"
    );

    focus(&view, cx, tab_focus_id(0));
    cx.simulate_keystrokes("end");
    settle(cx);
    assert_eq!(
        focused(&view, cx),
        Some(tab_focus_id(count - 1).to_string())
    );
    let last = tab_bounds(cx, "hero.tab", count - 1);
    assert_inside(cx, "hero.tabs", last, "the focused last Hero tab");
}

/// Where the strip fits, nothing scrolls: the first tab stays at the strip's start after the
/// arrows walk the whole strip (the blessed pixels at those widths are unchanged).
#[gpui::test]
fn a_strip_that_fits_does_not_scroll(cx: &mut TestAppContext) {
    let (view, cx, _) = open(cx);
    set_scale(cx, 1.0);
    cx.simulate_resize(size(px(1920.), px(1080.)));
    enter_alpha(&view, cx);
    let count = hero(&view, cx).read_with(cx, |s, _| s.view_model().visible_tabs().len());
    let first = tab_bounds(cx, "hero.tab", 0);
    focus(&view, cx, tab_focus_id(0));
    cx.simulate_keystrokes("end");
    settle(cx);
    assert_eq!(
        focused(&view, cx),
        Some(tab_focus_id(count - 1).to_string())
    );
    assert_eq!(tab_bounds(cx, "hero.tab", 0).left(), first.left());
}

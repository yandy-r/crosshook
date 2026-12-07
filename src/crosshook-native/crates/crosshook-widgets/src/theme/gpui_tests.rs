//! Headless GPUI tests for theme styles and window-size breakpoints. They need no gallery,
//! so they run under a default `cargo test -p crosshook-widgets`.

use gpui::{
    div, px, size, AnyWindowHandle, AppContext as _, Bounds, Context, CursorStyle,
    InteractiveElement as _, IntoElement, Render, Styled as _, TestAppContext, Window,
    WindowBounds, WindowOptions,
};

use super::styles::{self, ButtonSize, ButtonVariant};
use super::{Contrast, LengthToken, Theme, ThemeOptions};

#[gpui::test]
fn only_enabled_button_faces_use_the_hand_cursor() {
    let theme = Theme::default();
    for variant in ButtonVariant::ALL {
        let style = styles::button(&theme, variant, ButtonSize::Regular);
        let mut enabled = style.apply(div().id("enabled-button"), true);
        let mut disabled = style.apply(div().id("disabled-button"), false);

        assert_eq!(
            enabled.style().mouse_cursor,
            Some(CursorStyle::PointingHand),
            "{variant:?} enabled"
        );
        assert_eq!(disabled.style().mouse_cursor, None, "{variant:?} disabled");
    }
}

/// The smallest root view: it draws nothing, but keeps the theme current with its window.
struct Page;

impl Render for Page {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        Theme::sync_viewport(window, cx);
        div().size_full()
    }
}

/// Installs `options` as the application theme, before any window exists.
fn install(cx: &mut TestAppContext, options: ThemeOptions) {
    cx.update(|cx| Theme::set_global(Theme::new(options), cx));
}

/// Opens a page at `width`×`height` and draws it.
fn open(cx: &mut TestAppContext, width: f32, height: f32) -> AnyWindowHandle {
    let window = cx.update(|cx| {
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: gpui::Point::default(),
                    size: size(px(width), px(height)),
                })),
                ..Default::default()
            },
            |_, cx| cx.new(|_| Page),
        )
        .expect("open window")
        .into()
    });
    draw(cx, window);
    window
}

/// Lets `window` draw once more.
fn draw(cx: &mut TestAppContext, window: AnyWindowHandle) {
    cx.run_until_parked();
    window.update(cx, |_, window, _| window.refresh()).unwrap();
    cx.run_until_parked();
}

fn resize(cx: &mut TestAppContext, window: AnyWindowHandle, width: f32, height: f32) {
    cx.simulate_window_resize(window, size(px(width), px(height)));
    draw(cx, window);
}

fn page_padding(cx: &mut TestAppContext) -> gpui::Pixels {
    cx.update(|cx| Theme::global(cx).length(LengthToken::PagePadding))
}

#[gpui::test]
fn follows_the_owner_window_across_the_breakpoints(cx: &mut TestAppContext) {
    install(cx, ThemeOptions::default());
    let window = open(cx, 1600., 1000.);
    // `:root` defaults, like a window past every `max-width`/`max-height` block.
    assert_eq!(page_padding(cx), px(32.));
    // `@media (max-width: 1360px)`, inclusive.
    resize(cx, window, 1360., 900.);
    assert_eq!(page_padding(cx), px(20.));
    // `@media (max-width: 900px)`.
    resize(cx, window, 900., 900.);
    assert_eq!(page_padding(cx), px(16.));
    // `@media (max-height: 820px)` comes later in the cascade and wins.
    resize(cx, window, 900., 820.);
    assert_eq!(page_padding(cx), px(14.));
    // Back out of every block.
    resize(cx, window, 1600., 1000.);
    assert_eq!(page_padding(cx), px(32.));
}

/// Two windows on different sides of a breakpoint must not take turns re-resolving the
/// app-wide theme (each refresh would redraw the other, forever): the first window owns it,
/// until it closes.
#[gpui::test]
fn the_first_window_owns_the_breakpoints_until_it_closes(cx: &mut TestAppContext) {
    install(cx, ThemeOptions::default());
    let owner = open(cx, 800., 700.);
    let other = open(cx, 1600., 1000.);
    assert_eq!(page_padding(cx), px(14.));
    draw(cx, other);
    assert_eq!(page_padding(cx), px(14.));

    owner
        .update(cx, |_, window, _| window.remove_window())
        .unwrap();
    assert!(!cx.update(|cx| cx.windows()).contains(&owner));
    draw(cx, other);
    assert_eq!(page_padding(cx), px(32.));
    // The old owner's size no longer counts.
    resize(cx, other, 900., 820.);
    assert_eq!(page_padding(cx), px(14.));
}

/// The shell rebuilds the theme with `Theme::with_options` when a setting changes; that must
/// not hand the breakpoints to another window.
#[gpui::test]
fn option_changes_keep_the_breakpoint_owner(cx: &mut TestAppContext) {
    install(cx, ThemeOptions::default());
    let owner = open(cx, 800., 700.);
    let other = open(cx, 1600., 1000.);
    cx.update(|cx| {
        let theme = Theme::global(cx);
        let next = theme.with_options(ThemeOptions {
            contrast: Contrast::High,
            ..*theme.options()
        });
        Theme::set_global(next, cx);
    });
    draw(cx, other);
    assert_eq!(page_padding(cx), px(14.));
    // The owner still drives: controller mode's short-window block applies at its size.
    cx.update(|cx| {
        let theme = Theme::global(cx);
        let next = theme.with_options(ThemeOptions {
            controller_mode: true,
            ..*theme.options()
        });
        Theme::set_global(next, cx);
    });
    draw(cx, owner);
    let touch = cx.update(|cx| Theme::global(cx).length(LengthToken::TouchTargetMin));
    assert_eq!(touch, px(50.));
}

/// `Theme::with_viewport` keeps the owner too: a theme re-seated at another size still follows
/// the window that owned the breakpoints, so the other window cannot take them over.
#[gpui::test]
fn viewport_changes_keep_the_breakpoint_owner(cx: &mut TestAppContext) {
    install(cx, ThemeOptions::default());
    let owner = open(cx, 800., 700.);
    let other = open(cx, 1600., 1000.);
    cx.update(|cx| {
        let next = Theme::global(cx).with_viewport(size(px(1600.), px(1000.)));
        Theme::set_global(next, cx);
    });
    // The other window is ignored while the owner is open, so the re-seated size stays.
    draw(cx, other);
    assert_eq!(page_padding(cx), px(32.));
    // Had `with_viewport` dropped the owner, `other` would own them now and this would stay 32.
    draw(cx, owner);
    assert_eq!(page_padding(cx), px(14.));
}

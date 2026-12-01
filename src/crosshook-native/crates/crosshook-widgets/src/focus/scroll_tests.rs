//! Headless focus-reveal tests on a real gpui scroll handle, driven through the real keymap.

use std::time::Duration;

use gpui::{
    div, point, px, size, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, ScrollHandle, StatefulInteractiveElement as _, Styled as _,
    TestAppContext, Window, WindowBounds, WindowHandle, WindowOptions,
};

use super::{bind_keys, A11y, FocusLayer, Focusable, Nav, Role, Zone};
use crate::test_support::{pump, pump_for, FRAME};
use crate::theme::{Theme, ThemeOptions};

const ROWS: usize = 12;
const LONG: Duration = Duration::from_secs(1);

struct Shell {
    focus: FocusLayer,
    scroll: ScrollHandle,
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        self.focus
            .track_scroll(&self.scroll, |id| id.as_str().starts_with("card."));
        let mut rows = div().flex().flex_col();
        for index in 0..ROWS {
            let id = format!("card.{index}");
            let card = Focusable::new(
                id.clone(),
                Zone::Content,
                A11y::new(Role::ListItem, id.clone()),
                div().w(px(180.)).h(px(36.)).child(id),
            )
            .build(&mut self.focus, window, cx);
            rows = rows.child(card);
        }
        let list = div()
            .id("focus-scroll-list")
            .w(px(220.))
            .h(px(200.))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(rows);
        self.focus.install(
            div().size_full().child(list),
            |shell: &mut Shell| &mut shell.focus,
            cx,
        )
    }
}

fn open(cx: &mut TestAppContext, theme: ThemeOptions) -> (WindowHandle<Shell>, Entity<Shell>) {
    let window = cx.update(|cx| {
        bind_keys(cx);
        Theme::set_global(Theme::new(theme), cx);
        let bounds = gpui::Bounds {
            origin: gpui::Point::default(),
            size: size(px(640.), px(480.)),
        };
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            |_, cx| {
                cx.new(|cx| Shell {
                    focus: FocusLayer::new("library", cx),
                    scroll: ScrollHandle::new(),
                })
            },
        )
        .expect("open window")
    });
    cx.run_until_parked();
    let view = window.root(cx).expect("root view");
    (window, view)
}

fn keys(window: WindowHandle<Shell>, cx: &mut TestAppContext, keys: &str) {
    cx.simulate_keystrokes(window.into(), keys);
    cx.run_until_parked();
}

fn focused(view: &Entity<Shell>, cx: &mut TestAppContext) -> Option<String> {
    view.read_with(cx, |shell, _| {
        shell
            .focus
            .zones()
            .focused()
            .map(|id| id.as_str().to_owned())
    })
}

fn offset_y(view: &Entity<Shell>, cx: &mut TestAppContext) -> f32 {
    view.read_with(cx, |shell, _| shell.scroll.offset().y.as_f32())
}

fn assert_fully_visible(view: &Entity<Shell>, cx: &mut TestAppContext) {
    view.read_with(cx, |shell, _| {
        let target = shell.focus.focused_rect().expect("a focused card");
        let viewport = shell.scroll.bounds();
        const TOLERANCE: f32 = 0.01;
        assert!(
            target.x >= viewport.origin.x.as_f32() - TOLERANCE
                && target.y >= viewport.origin.y.as_f32() - TOLERANCE
                && target.right() <= viewport.bottom_right().x.as_f32() + TOLERANCE
                && target.bottom() <= viewport.bottom_right().y.as_f32() + TOLERANCE,
            "focused rect {target:?} is outside viewport {viewport:?}"
        );
    });
}

fn reduced_theme() -> ThemeOptions {
    ThemeOptions {
        reduced_motion: true,
        ..ThemeOptions::default()
    }
}

#[gpui::test]
fn tab_and_arrow_moves_reveal_the_focused_card(cx: &mut TestAppContext) {
    let (window, view) = open(cx, reduced_theme());
    keys(window, cx, "tab");
    assert_eq!(focused(&view, cx).as_deref(), Some("card.0"));
    assert_eq!(offset_y(&view, cx), 0.0);
    assert_fully_visible(&view, cx);

    keys(window, cx, "tab tab tab tab tab");
    assert_eq!(focused(&view, cx).as_deref(), Some("card.5"));
    assert!(offset_y(&view, cx) < 0.0, "Tab revealed an off-screen card");
    assert_fully_visible(&view, cx);

    let before = offset_y(&view, cx);
    keys(window, cx, "down");
    assert_eq!(focused(&view, cx).as_deref(), Some("card.6"));
    assert!(offset_y(&view, cx) < before, "Down revealed the next card");
    assert_fully_visible(&view, cx);

    keys(window, cx, "end");
    assert_eq!(focused(&view, cx).as_deref(), Some("card.11"));
    let end_offset = offset_y(&view, cx);
    assert!(end_offset < 0.0);
    assert_fully_visible(&view, cx);
    keys(window, cx, "home");
    assert!(offset_y(&view, cx) > end_offset);
    assert_fully_visible(&view, cx);
    keys(window, cx, "shift-tab");
    assert_eq!(focused(&view, cx).as_deref(), Some("card.11"));
    assert!(offset_y(&view, cx) < 0.0);
    assert_fully_visible(&view, cx);
}

#[gpui::test]
fn a_click_moves_focus_without_scrolling(cx: &mut TestAppContext) {
    let (window, view) = open(cx, reduced_theme());
    keys(window, cx, "tab end");
    assert_eq!(focused(&view, cx).as_deref(), Some("card.11"));
    let before = offset_y(&view, cx);
    assert!(before < 0.0);

    {
        let mut vcx = gpui::VisualTestContext::from_window(window.into(), cx);
        vcx.simulate_click(point(px(100.), px(100.)), gpui::Modifiers::none());
    }
    cx.run_until_parked();
    assert_ne!(focused(&view, cx).as_deref(), Some("card.11"));
    assert_eq!(offset_y(&view, cx), before, "the click did not scroll");
    assert_fully_visible(&view, cx);
}

#[gpui::test]
fn the_reveal_animates_settles_and_then_requests_no_frames(cx: &mut TestAppContext) {
    let (window, view) = open(cx, ThemeOptions::default());
    keys(window, cx, "tab end");
    assert_eq!(focused(&view, cx).as_deref(), Some("card.11"));
    assert_eq!(offset_y(&view, cx), 0.0, "no frame has advanced the tween");

    assert!(pump(window, cx, FRAME) > 0, "the reveal requested a frame");
    let partway = offset_y(&view, cx);
    assert!(partway < 0.0, "the first frame moved the offset");

    assert!(pump_for(window, cx, Duration::from_millis(300)) > 0);
    let settled = offset_y(&view, cx);
    assert!(
        partway > settled,
        "the first frame was not the final offset"
    );
    assert!(settled < 0.0);
    assert_fully_visible(&view, cx);
    assert_eq!(
        pump_for(window, cx, LONG),
        0,
        "a settled reveal requests no idle frames"
    );
    assert_eq!(offset_y(&view, cx), settled);
}

#[gpui::test]
fn a_move_before_the_reveal_repaint_retargets_from_rendered_geometry(cx: &mut TestAppContext) {
    let (window, view) = open(cx, ThemeOptions::default());
    keys(window, cx, "tab end");
    cx.executor().advance_clock(FRAME);
    window
        .update(cx, |shell, window, cx| {
            assert_eq!(window.simulate_next_frame(cx), 1);
            assert!(shell.scroll.offset().y < px(0.0));
            // Stay in this window update: the callback changed the live offset and requested a
            // repaint, but the registered card rects still belong to the previous offset.
            shell.focus.navigate(Nav::First, window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    assert!(pump_for(window, cx, Duration::from_millis(300)) > 0);
    assert_eq!(offset_y(&view, cx), 0.0);
    assert_eq!(focused(&view, cx).as_deref(), Some("card.0"));
    assert_fully_visible(&view, cx);
}

#[derive(Clone, Copy, Debug)]
enum Switch {
    Theme,
    Gpui,
}

#[gpui::test]
fn either_reduced_motion_switch_makes_the_reveal_instant(cx: &mut TestAppContext) {
    for switch in [Switch::Theme, Switch::Gpui] {
        let (window, view) = match switch {
            Switch::Theme => open(cx, reduced_theme()),
            Switch::Gpui => {
                let opened = open(cx, ThemeOptions::default());
                cx.update(|cx| cx.set_reduce_motion(true));
                opened
            }
        };
        keys(window, cx, "tab end");
        assert!(
            offset_y(&view, cx) < 0.0,
            "{switch:?} jumped straight to the reveal target"
        );
        assert_fully_visible(&view, cx);
        assert_eq!(
            pump_for(window, cx, LONG),
            0,
            "{switch:?} requested no animation frames"
        );
    }
}

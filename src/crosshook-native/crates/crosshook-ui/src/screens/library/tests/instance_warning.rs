use crosshook_widgets::focus::{FocusId, Rect};
use crosshook_widgets::theme::{fonts, Theme};
use gpui::{px, size, AppContext as _, Entity, TestAppContext, VisualTestContext, WindowOptions};

use super::{focus, shell_host, Backend};
use crate::app::MIN_WINDOW;
use crate::platform::kit_focus;
use crate::screens::library::toolbar::SEARCH_ID;
use crate::shell::Shell;

const DISMISS: &str = "instance.warning.dismiss";

fn open(cx: &mut TestAppContext) -> (Entity<Shell>, &mut VisualTestContext) {
    let (mut host, _) = shell_host(Backend::default(), true);
    host.instance_unguarded = true;
    let (window, view) = cx.update(|cx| {
        gpui_kit::init(cx);
        fonts::register(cx).expect("the embedded UI fonts load");
        Theme::set_global(Theme::default(), cx);
        kit_focus::bind_keys(cx);
        gpui_kit::open_window(WindowOptions::default(), cx, |window, cx| {
            cx.new(|cx| Shell::new(host, window, cx))
        })
        .expect("a native window opens")
    });
    let cx = VisualTestContext::from_window(window, cx).into_mut();
    cx.run_until_parked();
    (view, cx)
}

#[gpui::test]
fn tab_reaches_unguarded_instance_warning_before_library_search(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    cx.simulate_resize(size(px(MIN_WINDOW.width), px(MIN_WINDOW.height)));
    cx.run_until_parked();
    let focused = |cx: &mut VisualTestContext| {
        view.read_with(cx, |shell, _| shell.focus().zones().focused().cloned())
    };
    focus(&view, cx, "nav.toggle-sidebar");
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    assert_eq!(focused(cx), Some(FocusId::from(DISMISS)));
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    assert_eq!(focused(cx), Some(FocusId::from(SEARCH_ID)));
    cx.simulate_keystrokes("shift-tab");
    cx.run_until_parked();
    assert_eq!(focused(cx), Some(FocusId::from(DISMISS)));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(!view.read_with(cx, |shell, _| shell.instance_warning_visible()));
}

#[gpui::test]
fn unguarded_instance_warning_dismiss_fits_the_window(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    for (width, height) in [(1360., 900.), (MIN_WINDOW.width, MIN_WINDOW.height)] {
        cx.simulate_resize(size(px(width), px(height)));
        cx.run_until_parked();
        focus(&view, cx, DISMISS);
        let (bounds, body) = view.read_with(cx, |shell, _| {
            (shell.focus().focused_rect(), shell.drawn_body())
        });
        let Rect {
            x,
            y,
            width: w,
            height: h,
        } = bounds.expect("Dismiss button is drawn");
        let body = body.expect("page body is drawn");
        assert!(
            w > 0.
                && h > 0.
                && x >= body.x
                && y >= body.y
                && x + w <= body.x + body.w
                && y + h <= body.y + body.h,
            "Dismiss bounds ({x}, {y}, {w}, {h}) exceed page body {body} at {width}×{height}"
        );
    }
}

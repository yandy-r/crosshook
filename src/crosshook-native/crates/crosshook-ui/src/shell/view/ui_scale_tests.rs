//! The `[ui] scale` override and the shell breakpoints: the layout is picked from the window
//! size in UI units, so a larger UI scale behaves like a smaller window.

use crosshook_widgets::theme::{Theme, ThemeOptions};
use gpui::{TestAppContext, VisualTestContext};

use super::tests::{open, DEFAULTS};
use crate::shell::layout::{Bucket, ShellLayout};

fn set_ui_scale(cx: &mut VisualTestContext, ui_scale: f32) {
    cx.update(|window, cx| {
        let options = ThemeOptions {
            ui_scale,
            ..ThemeOptions::default()
        };
        Theme::set_global(Theme::new(options), cx);
        window.refresh();
    });
    cx.run_until_parked();
}

fn layout(view: &gpui::Entity<super::Shell>, cx: &mut VisualTestContext) -> ShellLayout {
    view.read_with(cx, |shell, _| shell.layout())
        .expect("laid out")
}

#[gpui::test]
fn the_ui_scale_moves_the_breakpoint_live(cx: &mut TestAppContext) {
    let (view, cx, _) = open(cx, DEFAULTS, (1280.0, 800.0));
    assert_eq!(layout(&view, cx).key.bucket, Bucket::Narrow);
    assert!(layout(&view, cx).inspector);

    // 1280 / 1.5 ≈ 853 UI units: a Deck-sized layout, without the inspector squeezing the
    // content column.
    set_ui_scale(cx, 1.5);
    assert_eq!(layout(&view, cx).key.bucket, Bucket::Deck);
    assert!(!layout(&view, cx).inspector);

    // 1280 / 0.85 ≈ 1506 UI units: room for the desk layout.
    set_ui_scale(cx, 0.85);
    assert_eq!(layout(&view, cx).key.bucket, Bucket::Desk);

    set_ui_scale(cx, 1.0);
    assert_eq!(layout(&view, cx).key.bucket, Bucket::Narrow);
}

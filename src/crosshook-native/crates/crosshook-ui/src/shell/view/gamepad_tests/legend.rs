//! The controller prompt legend under the controller (YAN-813): drawn only in controller mode,
//! A/B only while a dialog is open, and the strip comes off the bottom of the page body. It
//! shares the harness of `super`.

use crosshook_view_model::navigation::prompts::PromptContext;
use gpui::{AppContext as _, TestAppContext, VisualTestContext};
use tokio::sync::mpsc;

use super::{depth, open, open_dialog, open_sectioned_dialog, Harness, PadControl};
use super::{tests, Gamepad, CHANNEL_CAPACITY, DEFAULTS, DESK};
use crate::shell::view::assist::LEGEND_HEIGHT;

fn legend(h: &Harness, cx: &mut VisualTestContext) -> Option<PromptContext> {
    h.view.read_with(cx, |shell, _| shell.drawn_legend())
}

#[gpui::test]
fn no_legend_without_controller_mode(cx: &mut TestAppContext) {
    let (view, cx, _) = tests::open(cx, DEFAULTS, DESK);
    let (mode, drawn) = view.read_with(cx, |shell, _| {
        (shell.controller_mode(), shell.drawn_legend())
    });
    assert!(!mode);
    assert_eq!(drawn, None);
}

#[gpui::test]
fn the_legend_follows_the_dialog_context(cx: &mut TestAppContext) {
    let (h, cx) = open(cx);
    h.tap(PadControl::South, cx);
    assert_eq!(
        legend(&h, cx),
        Some(PromptContext {
            modal: false,
            context_menu: false,
            zone_cycling: false,
        }),
        "the base UI: A, B, the bumpers and the triggers"
    );
    assert!(open_dialog(&h, cx, "Confirm"));
    assert_eq!(depth(&h, cx), 1);
    assert_eq!(legend(&h, cx).map(|c| c.modal), Some(true), "A/B only");
    h.tap(PadControl::East, cx);
    assert_eq!(depth(&h, cx), 0, "B closed the dialog");
    assert_eq!(legend(&h, cx).map(|c| c.modal), Some(false));
}

#[gpui::test]
fn a_sectioned_dialog_keeps_the_bumpers_in_the_legend(cx: &mut TestAppContext) {
    let (h, cx) = open(cx);
    h.tap(PadControl::South, cx);
    let (opened, ..) = open_sectioned_dialog(&h, cx);
    assert!(opened);
    assert_eq!(
        legend(&h, cx),
        Some(PromptContext {
            modal: true,
            context_menu: false,
            zone_cycling: true,
        }),
        "the wizard's LB/RB stay listed while it is open"
    );
    h.tap(PadControl::East, cx);
    assert_eq!(depth(&h, cx), 0, "B closed the dialog");
    assert_eq!(legend(&h, cx).map(|c| c.zone_cycling), Some(false));
}

#[gpui::test]
fn the_legend_strip_comes_off_the_page_body(cx: &mut TestAppContext) {
    let (h, cx) = open(cx);
    h.tap(PadControl::South, cx);
    let (regions, body) = h.view.read_with(cx, |shell, _| {
        let layout = shell.layout().expect("laid out");
        (layout.regions(DESK, shell.prefs(), 1.0), shell.drawn_body())
    });
    let body = body.expect("drawn");
    assert_eq!(body.y, regions.body.y);
    assert_eq!(body.h, regions.body.h - LEGEND_HEIGHT);
}

#[gpui::test]
fn controller_mode_from_the_first_frame_draws_before_any_rendered_tree(cx: &mut TestAppContext) {
    // Startup with controller mode on attaches the reader before the shell's first frame, when
    // gpui has no rendered dispatch tree yet; asking it for the context menu then panicked.
    let (_tx, rx) = mpsc::channel(CHANNEL_CAPACITY);
    let (view, cx, _) = tests::open_with(cx, DEFAULTS, DESK, move |shell, window, cx| {
        let gamepad = cx.new(|cx| Gamepad::from_receiver(rx, cx));
        shell.apply_controller_choice(
            crosshook_view_model::settings::ControllerChoice::On,
            true,
            cx,
        );
        shell.attach_gamepad(&gamepad, window, cx);
    });
    cx.run_until_parked();
    let drawn = view.read_with(cx, |shell, _| shell.drawn_legend());
    assert_eq!(drawn.map(|context| context.modal), Some(false));
}

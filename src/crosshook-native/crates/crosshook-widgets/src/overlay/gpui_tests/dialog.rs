//! Dialog suite: initial focus, the arming delay and the fail-closed paths of confirms and alerts.
//!
//! Every answer is awaited through [`spawn_confirm`] (`cx.spawn`, never `block_on`), time moves only
//! through [`advance`], and mouse input goes through a [`gpui::VisualTestContext`] at the centre of
//! a control's registered rect.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    point, px, Entity, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, TestAppContext,
    WindowHandle,
};

use super::harness::{
    advance, focused, gpui_focused, keys, open, rect_of, spawn_confirm, update, visual,
    HarnessOpts, Shell,
};
use crate::overlay::{AlertSpec, ConfirmSpec, DismissOverlayBack, Overlays};

/// The arming delay of a confirm, in the test clock.
const ARM: Duration = Duration::from_millis(400);

/// Opens the shell with focus on `base.open`, so a closed dialog has an opener to restore.
fn shell(cx: &mut TestAppContext) -> (WindowHandle<Shell>, Entity<Shell>) {
    open(
        cx,
        HarnessOpts {
            focus_first: true,
            ..HarnessOpts::default()
        },
    )
}

fn destructive() -> ConfirmSpec {
    ConfirmSpec::destructive("Delete profile", "This cannot be undone.", "Delete")
}

/// How many overlays are open.
fn depth(window: WindowHandle<Shell>, cx: &mut TestAppContext) -> usize {
    window
        .update(cx, |shell, _, cx| shell.overlays.depth(cx))
        .unwrap()
}

/// The `overlay.<n>.` prefix of the open dialog's controls, read off the focused id (a dialog opens
/// focused on one of its own buttons).
fn dialog_prefix(view: &Entity<Shell>, cx: &mut TestAppContext) -> String {
    let id = focused(view, cx).expect("a dialog holds focus");
    let (prefix, _) = id.rsplit_once('.').expect("a dotted overlay id");
    assert!(
        prefix.starts_with("overlay."),
        "{id} is a control of an overlay"
    );
    format!("{prefix}.")
}

/// A single click (press and release) on the control `id`, at the centre of its rect.
fn click(
    window: WindowHandle<Shell>,
    view: &Entity<Shell>,
    cx: &mut TestAppContext,
    id: &str,
    click_count: usize,
) {
    let rect = rect_of(view, cx, id.to_owned()).unwrap_or_else(|| panic!("{id} registered a rect"));
    let position = point(
        px(rect.x + rect.width / 2.0),
        px(rect.y + rect.height / 2.0),
    );
    let mut visual = visual(window, cx);
    visual.simulate_event(MouseDownEvent {
        button: MouseButton::Left,
        position,
        modifiers: Modifiers::none(),
        click_count,
        first_mouse: false,
    });
    visual.simulate_event(MouseUpEvent {
        button: MouseButton::Left,
        position,
        modifiers: Modifiers::none(),
        click_count,
    });
    cx.run_until_parked();
}

/// Asserts the dialog closed with `expected` as its answer and focus back on the opener.
fn assert_closed_with(
    expected: bool,
    answer: &Rc<Cell<Option<bool>>>,
    window: WindowHandle<Shell>,
    view: &Entity<Shell>,
    cx: &mut TestAppContext,
) {
    assert_eq!(answer.get(), Some(expected), "the dialog's answer");
    assert_eq!(depth(window, cx), 0, "the dialog closed");
    assert_eq!(
        focused(view, cx).as_deref(),
        Some("base.open"),
        "focus is back on the opener"
    );
}

#[gpui::test]
fn a_destructive_confirm_opens_on_cancel_and_enter_answers_false(cx: &mut TestAppContext) {
    let (window, view) = shell(cx);
    let answer = spawn_confirm(&view, window, cx, destructive());

    let prefix = dialog_prefix(&view, cx);
    let cancel = format!("{prefix}cancel");
    assert_eq!(
        focused(&view, cx).as_deref(),
        Some(cancel.as_str()),
        "a destructive confirm opens on Cancel, never on Confirm"
    );
    assert!(gpui_focused(window, cx, cancel.clone()), "gpui agrees");
    assert_eq!(depth(window, cx), 1);
    assert_eq!(answer.get(), None, "nothing answered yet");

    keys(window, cx, "enter");
    assert_closed_with(false, &answer, window, &view, cx);
}

#[gpui::test]
fn a_non_destructive_confirm_also_opens_on_cancel(cx: &mut TestAppContext) {
    let (window, view) = shell(cx);
    let answer = spawn_confirm(
        &view,
        window,
        cx,
        ConfirmSpec::new("Apply changes", "Apply the change?"),
    );

    let prefix = dialog_prefix(&view, cx);
    let cancel = format!("{prefix}cancel");
    assert_eq!(focused(&view, cx).as_deref(), Some(cancel.as_str()));
    assert!(gpui_focused(window, cx, cancel));

    keys(window, cx, "enter");
    assert_closed_with(false, &answer, window, &view, cx);
}

#[gpui::test]
fn tab_reaches_confirm_and_enter_is_ignored_until_it_arms(cx: &mut TestAppContext) {
    let (window, view) = shell(cx);
    let answer = spawn_confirm(&view, window, cx, destructive());
    let confirm = format!("{}confirm", dialog_prefix(&view, cx));

    keys(window, cx, "tab");
    assert_eq!(
        focused(&view, cx).as_deref(),
        Some(confirm.as_str()),
        "Tab moves from Cancel to Confirm"
    );
    assert!(gpui_focused(window, cx, confirm.clone()));

    keys(window, cx, "enter");
    assert_eq!(answer.get(), None, "Confirm ignores Enter while it arms");
    assert_eq!(depth(window, cx), 1, "the dialog stays open");

    advance(cx, ARM - Duration::from_millis(1));
    keys(window, cx, "enter");
    assert_eq!(answer.get(), None, "still not armed at 399 ms");
    assert_eq!(depth(window, cx), 1);

    advance(cx, Duration::from_millis(1));
    keys(window, cx, "enter");
    assert_closed_with(true, &answer, window, &view, cx);
}

#[gpui::test]
fn a_double_click_on_confirm_is_ignored_even_after_it_arms(cx: &mut TestAppContext) {
    let (window, view) = shell(cx);
    let answer = spawn_confirm(&view, window, cx, destructive());
    let confirm = format!("{}confirm", dialog_prefix(&view, cx));

    advance(cx, ARM + Duration::from_millis(50));
    click(window, &view, cx, &confirm, 2);
    assert_eq!(
        answer.get(),
        None,
        "a press that is part of a double click never confirms"
    );
    assert_eq!(depth(window, cx), 1, "the dialog stays open");

    // The guard, not a dead button, ignored it: a single click on the same button confirms.
    click(window, &view, cx, &confirm, 1);
    assert_closed_with(true, &answer, window, &view, cx);
}

#[gpui::test]
fn a_confirm_press_started_before_arming_is_rejected_on_release(cx: &mut TestAppContext) {
    let (window, view) = shell(cx);
    let answer = spawn_confirm(&view, window, cx, destructive());
    let confirm = format!("{}confirm", dialog_prefix(&view, cx));
    let rect = rect_of(&view, cx, confirm.clone()).unwrap();
    let position = point(
        px(rect.x + rect.width / 2.0),
        px(rect.y + rect.height / 2.0),
    );
    visual(window, cx).simulate_event(MouseDownEvent {
        button: MouseButton::Left,
        position,
        modifiers: Modifiers::none(),
        click_count: 1,
        first_mouse: false,
    });
    advance(cx, ARM);
    visual(window, cx).simulate_event(MouseUpEvent {
        button: MouseButton::Left,
        position,
        modifiers: Modifiers::none(),
        click_count: 1,
    });
    cx.run_until_parked();
    assert_eq!(answer.get(), None);
    click(window, &view, cx, &confirm, 1);
    assert_closed_with(true, &answer, window, &view, cx);
}

#[gpui::test]
fn a_double_click_on_the_focus_ring_is_rejected(cx: &mut TestAppContext) {
    let (window, view) = shell(cx);
    let answer = spawn_confirm(&view, window, cx, destructive());
    let confirm = format!("{}confirm", dialog_prefix(&view, cx));
    advance(cx, ARM);
    let rect = rect_of(&view, cx, confirm.clone()).unwrap();
    let position = point(px(rect.x - 1.0), px(rect.y + rect.height / 2.0));
    let mut visual = visual(window, cx);
    visual.simulate_event(MouseDownEvent {
        button: MouseButton::Left,
        position,
        modifiers: Modifiers::none(),
        click_count: 2,
        first_mouse: false,
    });
    visual.simulate_event(MouseUpEvent {
        button: MouseButton::Left,
        position,
        modifiers: Modifiers::none(),
        click_count: 2,
    });
    cx.run_until_parked();
    assert_eq!(answer.get(), None);
    click(window, &view, cx, &confirm, 1);
    assert_closed_with(true, &answer, window, &view, cx);
}

#[gpui::test]
fn escape_works_when_overlays_install_first(cx: &mut TestAppContext) {
    let (window, view) = open(
        cx,
        HarnessOpts {
            focus_first: true,
            overlays_first: true,
            ..HarnessOpts::default()
        },
    );
    let answer = spawn_confirm(&view, window, cx, destructive());
    keys(window, cx, "escape");
    assert_closed_with(false, &answer, window, &view, cx);
}

#[gpui::test]
fn a_single_click_on_an_armed_confirm_answers_true(cx: &mut TestAppContext) {
    let (window, view) = shell(cx);
    let answer = spawn_confirm(&view, window, cx, destructive());
    let confirm = format!("{}confirm", dialog_prefix(&view, cx));

    advance(cx, ARM + Duration::from_millis(50));
    click(window, &view, cx, &confirm, 1);
    assert_closed_with(true, &answer, window, &view, cx);
}

#[gpui::test]
fn a_click_on_confirm_before_it_arms_does_nothing(cx: &mut TestAppContext) {
    let (window, view) = shell(cx);
    let answer = spawn_confirm(&view, window, cx, destructive());
    let confirm = format!("{}confirm", dialog_prefix(&view, cx));

    advance(cx, Duration::from_millis(100));
    click(window, &view, cx, &confirm, 1);
    assert_eq!(answer.get(), None, "an unarmed Confirm ignores the mouse");
    assert_eq!(depth(window, cx), 1);
}

#[gpui::test]
fn escape_answers_false(cx: &mut TestAppContext) {
    let (window, view) = shell(cx);
    let answer = spawn_confirm(&view, window, cx, destructive());

    keys(window, cx, "escape");
    assert_closed_with(false, &answer, window, &view, cx);
    assert_eq!(
        view.read_with(cx, |shell, _| shell.escaped.get()),
        0,
        "an open dialog consumes Escape"
    );
}

#[gpui::test]
fn back_answers_false(cx: &mut TestAppContext) {
    let (window, view) = shell(cx);
    let answer = spawn_confirm(&view, window, cx, destructive());

    update(&view, window, cx, |_, window, cx| {
        window.dispatch_action(Box::new(DismissOverlayBack), cx);
    });
    assert_closed_with(false, &answer, window, &view, cx);
}

#[gpui::test]
fn closing_the_dialog_by_id_answers_false(cx: &mut TestAppContext) {
    let (window, view) = shell(cx);
    let answer = Rc::new(Cell::new(None::<bool>));
    let slot = answer.clone();
    let id = update(&view, window, cx, |shell, _, cx| {
        shell
            .overlays
            .confirm_then(destructive(), cx, move |result, _, _| {
                slot.set(Some(result));
            })
    })
    .expect("the stack has room");
    assert_eq!(depth(window, cx), 1);
    assert_eq!(answer.get(), None);

    update(&view, window, cx, |shell, _, cx| {
        shell.overlays.close(id, cx);
    });
    assert_closed_with(false, &answer, window, &view, cx);
}

#[gpui::test]
fn dropping_the_host_answers_false(cx: &mut TestAppContext) {
    let (window, view) = shell(cx);
    let answer = spawn_confirm(&view, window, cx, destructive());
    assert_eq!(answer.get(), None);

    // Replace the shell's handle: the old host loses its last strong reference once the frames
    // that cloned it into their listeners are redrawn, and its pending resolver answers false.
    update(&view, window, cx, |shell, _, cx| {
        shell.overlays = Overlays::new(cx);
    });
    for _ in 0..3 {
        update(&view, window, cx, |_, _, _| {});
    }
    assert_eq!(
        answer.get(),
        Some(false),
        "a dropped host fails the confirm closed"
    );
}

#[gpui::test]
fn a_backdrop_click_on_a_confirm_does_nothing(cx: &mut TestAppContext) {
    let (window, view) = shell(cx);
    let answer = spawn_confirm(&view, window, cx, destructive());
    let cancel = format!("{}cancel", dialog_prefix(&view, cx));

    advance(cx, ARM + Duration::from_millis(50));
    let mut visual = visual(window, cx);
    visual.simulate_click(point(px(10.), px(10.)), Modifiers::none());
    cx.run_until_parked();

    assert_eq!(answer.get(), None, "a backdrop click resolves nothing");
    assert_eq!(depth(window, cx), 1, "the dialog stays open");
    assert_eq!(
        focused(&view, cx).as_deref(),
        Some(cancel.as_str()),
        "focus stays in the dialog"
    );
    assert!(gpui_focused(window, cx, cancel));
}

#[gpui::test]
fn an_alert_opens_on_ok_and_enter_answers_true(cx: &mut TestAppContext) {
    let (window, view) = shell(cx);
    let confirmation = update(&view, window, cx, |shell, _, cx| {
        shell
            .overlays
            .alert(AlertSpec::new("Export failed", "Try again later."), cx)
    });
    let answer = Rc::new(Cell::new(None::<bool>));
    let slot = answer.clone();
    cx.spawn(async move |_| slot.set(Some(confirmation.await)))
        .detach();
    cx.run_until_parked();

    let prefix = dialog_prefix(&view, cx);
    let ok = format!("{prefix}ok");
    assert_eq!(
        focused(&view, cx).as_deref(),
        Some(ok.as_str()),
        "an alert opens on OK"
    );
    assert!(gpui_focused(window, cx, ok));
    assert_eq!(answer.get(), None);

    keys(window, cx, "enter");
    assert_closed_with(true, &answer, window, &view, cx);
}

mod lifecycle;

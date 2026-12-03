//! Smoke tests of the host wired into a real root view: the stack and the focus layer stay in
//! lockstep, Escape reaches the handlers the frame after an open, confirms fail closed, and the
//! toast timer follows the executor clock. The full behaviour suites live in `gpui_tests`.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{div, px, Styled as _, TestAppContext, WindowHandle};

use crate::focus::{A11y, FocusId, Role};
use crate::overlay::gpui_tests::harness::{self, advance, HarnessOpts, Shell};
use crate::overlay::{
    AnchorTarget, ConfirmSpec, MenuItem, ModalId, ModalSpec, ToastSpec, TooltipTrigger,
};

fn open(cx: &mut TestAppContext) -> (WindowHandle<Shell>, gpui::Entity<Shell>) {
    harness::open(cx, HarnessOpts::default())
}

fn modal(window: WindowHandle<Shell>, cx: &mut TestAppContext) -> ModalId {
    let id = window
        .update(cx, |shell, _, cx| {
            shell.overlays.open_modal(
                ModalSpec::new("Test").initial_focus("ok"),
                |ids, focus, window, cx| {
                    ids.focusable(
                        "ok",
                        A11y::new(Role::Button, "OK"),
                        div().w(px(80.)).h(px(30.)),
                    )
                    .build(focus, window, cx)
                },
                cx,
            )
        })
        .unwrap()
        .expect("the stack has room");
    cx.run_until_parked();
    id
}

fn modal_depth(window: WindowHandle<Shell>, cx: &mut TestAppContext) -> usize {
    window
        .update(cx, |shell, _, _| shell.focus.zones().modal_depth())
        .unwrap()
}

fn depth(window: WindowHandle<Shell>, cx: &mut TestAppContext) -> usize {
    window
        .update(cx, |shell, _, cx| shell.overlays.depth(cx))
        .unwrap()
}

fn focused(window: WindowHandle<Shell>, cx: &mut TestAppContext) -> Option<String> {
    window
        .update(cx, |shell, _, _| {
            shell
                .focus
                .zones()
                .focused()
                .map(|id| id.as_str().to_owned())
        })
        .unwrap()
}

fn host_has_timers(window: WindowHandle<Shell>, cx: &mut TestAppContext) -> (bool, bool) {
    window
        .update(cx, |shell, _, cx| {
            let host = shell.overlays.0.read(cx);
            (host.toast_timer.is_some(), host.tooltip_timer.is_some())
        })
        .unwrap()
}

#[gpui::test]
fn opening_and_closing_a_modal_keeps_the_focus_depth_in_step(cx: &mut TestAppContext) {
    let (window, _) = open(cx);
    assert_eq!((depth(window, cx), modal_depth(window, cx)), (0, 0));

    let id = modal(window, cx);
    assert_eq!((depth(window, cx), modal_depth(window, cx)), (1, 1));
    assert_eq!(
        focused(window, cx),
        Some(format!("overlay.{}.ok", id.get())),
        "the modal opens on its initial control"
    );

    window
        .update(cx, |shell, _, cx| shell.overlays.close(id, cx))
        .unwrap();
    cx.run_until_parked();
    assert_eq!((depth(window, cx), modal_depth(window, cx)), (0, 0));
}

#[gpui::test]
fn closing_a_lower_modal_closes_the_ones_above_it(cx: &mut TestAppContext) {
    let (window, _) = open(cx);
    let lower = modal(window, cx);
    let upper = modal(window, cx);
    assert_eq!((depth(window, cx), modal_depth(window, cx)), (2, 2));

    window
        .update(cx, |shell, _, cx| shell.overlays.close(lower, cx))
        .unwrap();
    cx.run_until_parked();
    assert_eq!((depth(window, cx), modal_depth(window, cx)), (0, 0));
    let still_open = window
        .update(cx, |shell, _, cx| shell.overlays.is_open(upper, cx))
        .unwrap();
    assert!(!still_open);
}

#[gpui::test]
fn escape_closes_the_top_modal_right_after_it_opens(cx: &mut TestAppContext) {
    let (window, _) = open(cx);
    modal(window, cx);
    cx.simulate_keystrokes(window.into(), "escape");
    cx.run_until_parked();
    assert_eq!((depth(window, cx), modal_depth(window, cx)), (0, 0));
    let escaped = window
        .update(cx, |shell, _, _| shell.escaped.get())
        .unwrap();
    assert_eq!(escaped, 0, "a handled Escape does not propagate");
}

#[gpui::test]
fn escape_propagates_when_nothing_is_open(cx: &mut TestAppContext) {
    let (window, _) = open(cx);
    cx.simulate_keystrokes(window.into(), "tab escape");
    cx.run_until_parked();
    let escaped = window
        .update(cx, |shell, _, _| shell.escaped.get())
        .unwrap();
    assert_eq!(escaped, 1);
}

#[gpui::test]
fn a_confirm_resolves_false_on_escape_and_after_the_host_closes_it(cx: &mut TestAppContext) {
    let (window, _) = open(cx);
    let answers = Rc::new(Cell::new((None::<bool>, None::<bool>)));
    for slot in 0..2 {
        let confirmation = window
            .update(cx, |shell, _, cx| {
                shell
                    .overlays
                    .confirm(ConfirmSpec::destructive("Delete", "Sure?", "Delete"), cx)
            })
            .unwrap();
        let answers = answers.clone();
        cx.spawn(async move |_| {
            let answer = confirmation.await;
            let mut now = answers.get();
            if slot == 0 {
                now.0 = Some(answer);
            } else {
                now.1 = Some(answer);
            }
            answers.set(now);
        })
        .detach();
        cx.run_until_parked();
        assert_eq!(
            focused(window, cx)
                .as_deref()
                .map(|id| id.ends_with(".cancel")),
            Some(true),
            "a confirm opens on Cancel"
        );
        if slot == 0 {
            cx.simulate_keystrokes(window.into(), "escape");
        } else {
            let top = window
                .update(cx, |shell, _, cx| {
                    shell.overlays.0.read(cx).stack.top().map(|top| top.id)
                })
                .unwrap()
                .expect("the confirm is open");
            window
                .update(cx, |shell, _, cx| shell.overlays.close(top, cx))
                .unwrap();
        }
        cx.run_until_parked();
    }
    assert_eq!(answers.get(), (Some(false), Some(false)));
    assert_eq!((depth(window, cx), modal_depth(window, cx)), (0, 0));
}

#[gpui::test]
fn a_toast_expires_on_the_executor_clock_and_leaves_no_timer_behind(cx: &mut TestAppContext) {
    let (window, _) = open(cx);
    assert_eq!(
        host_has_timers(window, cx),
        (false, false),
        "idle: no timers"
    );

    window
        .update(cx, |shell, _, cx| {
            shell.overlays.toast(ToastSpec::info("Saved"), cx);
        })
        .unwrap();
    cx.run_until_parked();
    let visible = |cx: &mut TestAppContext| {
        window
            .update(cx, |shell, _, cx| shell.overlays.visible_toasts(cx))
            .unwrap()
    };
    assert_eq!(visible(cx), 1);
    assert_eq!(host_has_timers(window, cx), (true, false));

    cx.executor().advance_clock(Duration::from_millis(4900));
    cx.run_until_parked();
    assert_eq!(visible(cx), 1, "still visible just before 5 s");

    cx.executor().advance_clock(Duration::from_millis(200));
    cx.run_until_parked();
    assert_eq!(visible(cx), 0, "gone after 5 s");
    assert_eq!(host_has_timers(window, cx), (false, false), "idle again");
}

#[gpui::test]
fn only_an_armed_confirm_resolves_true(cx: &mut TestAppContext) {
    let (window, _) = open(cx);
    let answer = Rc::new(Cell::new(None::<bool>));
    let confirmation = window
        .update(cx, |shell, _, cx| {
            shell
                .overlays
                .confirm(ConfirmSpec::destructive("Delete", "Sure?", "Delete"), cx)
        })
        .unwrap();
    let slot = answer.clone();
    cx.spawn(async move |_| slot.set(Some(confirmation.await)))
        .detach();
    cx.run_until_parked();

    cx.simulate_keystrokes(window.into(), "tab enter");
    cx.run_until_parked();
    assert_eq!(
        answer.get(),
        None,
        "Confirm ignores activation while it arms"
    );
    assert_eq!(depth(window, cx), 1);

    cx.executor().advance_clock(Duration::from_millis(450));
    cx.run_until_parked();
    cx.simulate_keystrokes(window.into(), "enter");
    cx.run_until_parked();
    assert_eq!(answer.get(), Some(true));
    assert_eq!((depth(window, cx), modal_depth(window, cx)), (0, 0));
}

#[gpui::test]
fn a_menu_choice_runs_after_the_menu_closes_so_it_can_open_a_dialog(cx: &mut TestAppContext) {
    let (window, _) = open(cx);
    let chosen = Rc::new(Cell::new(false));
    let seen = chosen.clone();
    window
        .update(cx, |shell, _, cx| {
            let overlays = shell.overlays.clone();
            let _ = shell.overlays.open_menu(
                AnchorTarget::Point { x: 10.0, y: 10.0 },
                vec![MenuItem::action("delete", "Delete")],
                move |id, _, cx| {
                    assert_eq!(id, "delete");
                    seen.set(true);
                    let _ = overlays.confirm_then(
                        ConfirmSpec::new("Delete", "Sure?"),
                        cx,
                        |_, _, _| {},
                    );
                },
                cx,
            );
        })
        .unwrap();
    cx.run_until_parked();
    assert_eq!((depth(window, cx), modal_depth(window, cx)), (1, 1));

    cx.simulate_keystrokes(window.into(), "enter");
    cx.run_until_parked();
    assert!(chosen.get());
    assert_eq!(
        (depth(window, cx), modal_depth(window, cx)),
        (1, 1),
        "the dialog opened by the choice survives the menu closing"
    );
    assert_eq!(
        focused(window, cx)
            .as_deref()
            .map(|id| id.ends_with(".cancel")),
        Some(true)
    );
}

fn tooltip_shown(window: WindowHandle<Shell>, cx: &mut TestAppContext) -> Option<String> {
    window
        .update(cx, |shell, _, cx| {
            shell
                .overlays
                .tooltip_shown(cx)
                .map(|key| key.as_str().to_owned())
        })
        .unwrap()
}

#[gpui::test]
fn a_keyboard_tooltip_shows_after_300ms_and_a_key_dismisses_it_for_good(cx: &mut TestAppContext) {
    let (window, _) = open(cx);
    cx.simulate_keystrokes(window.into(), "tab tab tab tab");
    cx.run_until_parked();
    assert_eq!(focused(window, cx).as_deref(), Some("base.tip"));
    assert_eq!(host_has_timers(window, cx), (false, true));
    advance(cx, Duration::from_millis(299));
    assert_eq!(tooltip_shown(window, cx), None);
    advance(cx, Duration::from_millis(2));
    assert_eq!(tooltip_shown(window, cx).as_deref(), Some("base.tip"));

    cx.simulate_keystrokes(window.into(), "a");
    cx.run_until_parked();
    assert_eq!(tooltip_shown(window, cx), None, "any key hides it");
    advance(cx, Duration::from_secs(5));
    assert_eq!(
        tooltip_shown(window, cx),
        None,
        "it stays dismissed until focus moves"
    );
    assert_eq!(host_has_timers(window, cx), (false, false));
}

#[gpui::test]
fn a_pointer_tooltip_shows_after_500ms_unless_suppressed(cx: &mut TestAppContext) {
    let (window, _) = open(cx);
    let request = |cx: &mut TestAppContext, suppressed: bool| {
        window
            .update(cx, |shell, _, cx| {
                shell.overlays.request_tooltip(
                    FocusId::from("base.tip"),
                    TooltipTrigger::Pointer,
                    suppressed,
                    cx,
                );
            })
            .unwrap();
    };

    request(cx, true);
    advance(cx, Duration::from_secs(5));
    assert_eq!(
        tooltip_shown(window, cx),
        None,
        "suppressed requests do nothing"
    );

    request(cx, false);
    advance(cx, Duration::from_millis(499));
    assert_eq!(tooltip_shown(window, cx), None);
    advance(cx, Duration::from_millis(2));
    assert_eq!(tooltip_shown(window, cx).as_deref(), Some("base.tip"));
}

#[gpui::test]
fn a_popover_carries_its_spec_label_as_its_accessible_name(cx: &mut TestAppContext) {
    let (window, _) = open(cx);
    window
        .update(cx, |shell, _, cx| {
            shell.overlays.open_popover(
                AnchorTarget::Point { x: 100.0, y: 100.0 },
                crate::overlay::Placement::BELOW_START,
                ModalSpec::new("Filters").description("Changes apply at once"),
                |_, _, _, _| gpui::IntoElement::into_any_element(div()),
                cx,
            )
        })
        .unwrap()
        .expect("the stack has room");
    cx.run_until_parked();
    let label = window
        .update(cx, |shell, _, cx| {
            let snapshot = shell.overlays.0.read(cx).snapshot();
            match &snapshot.layers[0].content {
                super::LayerContent::Popover {
                    label, description, ..
                } => format!("{label} | {}", description.as_deref().unwrap_or("")),
                _ => panic!("the open layer is a popover"),
            }
        })
        .unwrap();
    assert_eq!(label, "Filters | Changes apply at once");
}

#[gpui::test]
fn a_weak_handle_does_not_keep_the_host_alive(cx: &mut TestAppContext) {
    let (overlays, weak) = cx.update(|cx| {
        let overlays = crate::overlay::Overlays::new(cx);
        let weak = overlays.downgrade();
        (overlays, weak)
    });
    assert!(
        weak.upgrade().is_some(),
        "alive while a strong handle exists"
    );
    drop(overlays);
    cx.run_until_parked();
    assert!(
        weak.upgrade().is_none(),
        "gone once the last strong handle drops"
    );
}

#[gpui::test]
fn only_the_topmost_overlay_is_top(cx: &mut TestAppContext) {
    let (window, _view) = open(cx);
    let first = modal(window, cx);
    let second = modal(window, cx);
    let tops = window
        .update(cx, |shell, _, cx| {
            let top = |id| shell.overlays.is_top(id, cx);
            [top(first), top(second)]
        })
        .unwrap();
    assert_eq!(tops, [false, true]);
    window
        .update(cx, |shell, _, cx| shell.overlays.close(second, cx))
        .unwrap();
    cx.run_until_parked();
    let after = window
        .update(cx, |shell, _, cx| shell.overlays.is_top(first, cx))
        .unwrap();
    assert!(after, "the first modal is top again");
}

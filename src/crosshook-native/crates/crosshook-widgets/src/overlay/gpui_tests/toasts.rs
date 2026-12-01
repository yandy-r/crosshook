//! Toast suite: expiry, pause on hover and focus, the visible limit and announcements.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gpui::{point, px, AppContext as _, Entity, Modifiers, TestAppContext, WindowHandle};

use super::harness::{advance, focused, keys, open, rect_of, update, visual, HarnessOpts, Shell};
use crate::focus::FocusId;
use crate::overlay::{Politeness, ToastId, ToastSpec};

fn secs(s: f64) -> Duration {
    Duration::from_secs_f64(s)
}

fn dismiss_of(id: ToastId) -> FocusId {
    FocusId::new(format!("toast.{}.dismiss", id.0))
}

fn action_of(id: ToastId) -> FocusId {
    FocusId::new(format!("toast.{}.action", id.0))
}

fn show(
    view: &Entity<Shell>,
    window: WindowHandle<Shell>,
    cx: &mut TestAppContext,
    spec: ToastSpec,
) -> ToastId {
    update(view, window, cx, |shell, _, cx| {
        shell.overlays.toast(spec, cx)
    })
}

fn visible(view: &Entity<Shell>, window: WindowHandle<Shell>, cx: &mut TestAppContext) -> usize {
    update(view, window, cx, |shell, _, cx| {
        shell.overlays.visible_toasts(cx)
    })
}

fn dismiss(
    view: &Entity<Shell>,
    window: WindowHandle<Shell>,
    cx: &mut TestAppContext,
    id: ToastId,
) {
    update(view, window, cx, |shell, _, cx| {
        shell.overlays.dismiss_toast(id, cx);
    });
}

/// Presses Tab until the focus layer sits on `target`, and returns how many it took.
fn tab_to(
    view: &Entity<Shell>,
    window: WindowHandle<Shell>,
    cx: &mut TestAppContext,
    target: &FocusId,
) -> usize {
    for presses in 1..=16 {
        keys(window, cx, "tab");
        if focused(view, cx).as_deref() == Some(target.as_str()) {
            return presses;
        }
    }
    panic!("Tab never reached {}", target.as_str());
}

fn centre_of(
    view: &Entity<Shell>,
    cx: &mut TestAppContext,
    id: &FocusId,
) -> gpui::Point<gpui::Pixels> {
    let rect =
        rect_of(view, cx, id.clone()).unwrap_or_else(|| panic!("{} registered", id.as_str()));
    point(
        px(rect.x + rect.width / 2.0),
        px(rect.y + rect.height / 2.0),
    )
}

#[gpui::test]
fn an_info_toast_expires_after_five_seconds(cx: &mut TestAppContext) {
    let (window, view) = open(cx, HarnessOpts::default());
    show(&view, window, cx, ToastSpec::info("Saved"));
    assert_eq!(visible(&view, window, cx), 1);

    advance(cx, secs(4.9));
    assert_eq!(visible(&view, window, cx), 1, "still up at 4.9 s");
    advance(cx, secs(0.2));
    assert_eq!(visible(&view, window, cx), 0, "gone after 5.1 s");
}

#[gpui::test]
fn hovering_a_toast_pauses_it_until_the_pointer_leaves(cx: &mut TestAppContext) {
    let (window, view) = open(cx, HarnessOpts::default());
    let id = show(&view, window, cx, ToastSpec::info("Saved"));
    let over = centre_of(&view, cx, &dismiss_of(id));

    let mut mouse = visual(window, cx);
    mouse.simulate_mouse_move(over, None, Modifiers::none());
    cx.run_until_parked();
    advance(cx, secs(60.0));
    assert_eq!(visible(&view, window, cx), 1, "hover holds the toast");

    let mut mouse = visual(window, cx);
    mouse.simulate_mouse_move(point(px(5.), px(5.)), None, Modifiers::none());
    cx.run_until_parked();
    advance(cx, secs(4.9));
    assert_eq!(
        visible(&view, window, cx),
        1,
        "the full time restarts on leave"
    );
    advance(cx, secs(0.2));
    assert_eq!(
        visible(&view, window, cx),
        0,
        "gone once the pointer has left"
    );
}

#[gpui::test]
fn keyboard_focus_on_a_toast_pauses_it(cx: &mut TestAppContext) {
    let (window, view) = open(cx, HarnessOpts::default());
    let id = show(&view, window, cx, ToastSpec::info("Saved"));

    let presses = tab_to(&view, window, cx, &dismiss_of(id));
    assert!(
        presses >= 1,
        "Tab reached the dismiss button in {presses} presses"
    );
    advance(cx, secs(60.0));
    assert_eq!(visible(&view, window, cx), 1, "focus holds the toast");

    keys(window, cx, "shift-tab");
    advance(cx, secs(5.1));
    assert_eq!(visible(&view, window, cx), 0, "gone once focus left");
}

#[gpui::test]
fn an_error_toast_is_sticky(cx: &mut TestAppContext) {
    let (window, view) = open(cx, HarnessOpts::default());
    let id = show(&view, window, cx, ToastSpec::error("Failed"));

    advance(cx, secs(3600.0));
    assert_eq!(visible(&view, window, cx), 1, "an error outlives an hour");
    dismiss(&view, window, cx, id);
    assert_eq!(visible(&view, window, cx), 0, "dismissing removes it");
}

#[gpui::test]
fn at_most_three_toasts_show_and_a_dismissal_promotes_the_fourth(cx: &mut TestAppContext) {
    let (window, view) = open(cx, HarnessOpts::default());
    let ids: Vec<ToastId> = ["One", "Two", "Three", "Four"]
        .into_iter()
        .map(|title| show(&view, window, cx, ToastSpec::info(title)))
        .collect();
    assert_eq!(visible(&view, window, cx), 3, "four toasts draw three");
    assert!(
        rect_of(&view, cx, dismiss_of(ids[3])).is_none(),
        "the fourth is not drawn"
    );

    advance(cx, secs(2.0));
    dismiss(&view, window, cx, ids[0]);
    assert_eq!(
        visible(&view, window, cx),
        3,
        "the fourth took the free slot"
    );
    assert!(
        rect_of(&view, cx, dismiss_of(ids[3])).is_some(),
        "the fourth is drawn"
    );

    // The first three expire at 5 s; the fourth became visible at 2 s and lives to 7 s.
    advance(cx, secs(4.9));
    assert_eq!(
        visible(&view, window, cx),
        1,
        "only the promoted toast is left at 6.9 s"
    );
    advance(cx, secs(0.2));
    assert_eq!(visible(&view, window, cx), 0, "it lived its full 5 s");
}

#[gpui::test]
fn toasts_announce_politely_for_info_and_assertively_for_errors(cx: &mut TestAppContext) {
    let (window, view) = open(cx, HarnessOpts::default());
    show(&view, window, cx, ToastSpec::info("Saved"));
    show(&view, window, cx, ToastSpec::error("Failed"));

    assert_eq!(
        view.read_with(cx, |shell, _| shell.announced.borrow().clone()),
        [
            ("Saved".to_owned(), Politeness::Polite),
            ("Failed".to_owned(), Politeness::Assertive)
        ]
    );
}

#[gpui::test]
fn nothing_redraws_once_every_toast_is_gone(cx: &mut TestAppContext) {
    let (window, view) = open(cx, HarnessOpts::default());
    show(&view, window, cx, ToastSpec::info("Saved"));
    let sticky = show(&view, window, cx, ToastSpec::error("Failed"));
    advance(cx, secs(5.1));
    dismiss(&view, window, cx, sticky);
    assert_eq!(visible(&view, window, cx), 0);

    let renders = view.read_with(cx, |shell, _| shell.renders.get());
    advance(cx, secs(3600.0));
    assert_eq!(
        view.read_with(cx, |shell, _| shell.renders.get()),
        renders,
        "no frame is drawn while idle"
    );
}

#[gpui::test]
fn toast_actions_reach_only_their_owners_on_a_shared_host(cx: &mut TestAppContext) {
    let (window, view) = open(cx, HarnessOpts::default());
    let owners: [Entity<Vec<(ToastId, String)>>; 2] =
        cx.update(|cx| std::array::from_fn(|_| cx.new(|_| Vec::new())));
    let ids = owners.each_ref().map(|owner| {
        let owner = owner.downgrade();
        update(&view, window, cx, |shell, _, cx| {
            shell.overlays.toast_with_action(
                ToastSpec::info("Saved"),
                "undo",
                "Undo",
                move |id, action, _, cx| {
                    owner
                        .update(cx, |calls, _| calls.push((id, action.to_owned())))
                        .unwrap();
                },
                cx,
            )
        })
    });

    assert_eq!(visible(&view, window, cx), 2);
    tab_to(&view, window, cx, &action_of(ids[1]));
    keys(window, cx, "enter");
    assert!(owners[0].read_with(cx, |calls, _| calls.is_empty()));
    tab_to(&view, window, cx, &action_of(ids[0]));
    keys(window, cx, "enter");

    for (owner, id) in owners.iter().zip(ids) {
        owner.read_with(cx, |calls, _| assert_eq!(calls, &[(id, "undo".to_owned())]));
    }
    assert_eq!(visible(&view, window, cx), 0);
}

#[gpui::test]
fn a_toast_action_does_not_keep_its_owner_alive(cx: &mut TestAppContext) {
    let (window, view) = open(cx, HarnessOpts::default());
    let ran = Rc::new(Cell::new(false));
    let owner = cx.update(|cx| cx.new(|_| ran.clone()));
    let weak = owner.downgrade();
    let id = update(&view, window, cx, |shell, _, cx| {
        shell.overlays.toast_with_action(
            ToastSpec::info("Saved"),
            "undo",
            "Undo",
            move |_, _, _, cx| {
                weak.update(cx, |ran, _| ran.set(true)).ok();
            },
            cx,
        )
    });
    drop(owner);
    cx.run_until_parked();

    tab_to(&view, window, cx, &action_of(id));
    keys(window, cx, "enter");
    assert!(!ran.get());
    assert_eq!(visible(&view, window, cx), 0);
}

#[gpui::test]
fn dismissing_a_focused_toast_moves_focus_to_a_live_control_and_releases_the_pause(
    cx: &mut TestAppContext,
) {
    let (window, view) = open(cx, HarnessOpts::default());
    let id = show(&view, window, cx, ToastSpec::info("Saved"));
    let target = dismiss_of(id);
    tab_to(&view, window, cx, &target);

    keys(window, cx, "enter");
    assert_eq!(
        visible(&view, window, cx),
        0,
        "Enter on dismiss removed the toast"
    );
    let now = focused(&view, cx).expect("focus stays on a control");
    assert!(
        rect_of(&view, cx, FocusId::new(now.clone())).is_some(),
        "{now} is drawn this frame, not the vanished toast button"
    );

    // A second toast is not held by a stale focus pause: it expires on time.
    show(&view, window, cx, ToastSpec::info("Again"));
    advance(cx, secs(5.1));
    assert_eq!(visible(&view, window, cx), 0, "no pause left behind");
}

#[gpui::test]
fn with_max_toasts_bounds_the_visible_toasts(cx: &mut TestAppContext) {
    let (window, view) = open(cx, HarnessOpts::default());
    update(&view, window, cx, |shell, _, cx| {
        shell.overlays = shell.overlays.clone().with_max_toasts(1, cx);
    });
    for title in ["One", "Two", "Three"] {
        show(&view, window, cx, ToastSpec::info(title));
    }
    assert_eq!(
        visible(&view, window, cx),
        1,
        "one visible, the rest queued"
    );
}

#[gpui::test]
fn an_action_from_a_replaced_toast_is_ignored(cx: &mut TestAppContext) {
    let (window, view) = open(cx, HarnessOpts::default());
    let original = Rc::new(());
    let original_lifetime = Rc::downgrade(&original);
    let replacement_runs = Rc::new(Cell::new(0));
    let seen = replacement_runs.clone();
    let id = update(&view, window, cx, |shell, _, cx| {
        shell.overlays.toast_with_action(
            ToastSpec::info("Saved"),
            "undo",
            "Undo",
            move |_, _, _, _| panic!("the dismissed toast ran {original:?}"),
            cx,
        )
    });
    assert_eq!(visible(&view, window, cx), 1);
    let replacement = update(&view, window, cx, |shell, window, cx| {
        shell.overlays.dismiss_toast(id, cx);
        let replacement = shell.overlays.toast_with_action(
            ToastSpec::info("Updated"),
            "undo",
            "Undo",
            move |_, _, _, _| seen.set(seen.get() + 1),
            cx,
        );
        shell.overlays.run_toast_action(id, "undo", window, cx);
        replacement
    });
    assert!(original_lifetime.upgrade().is_none());
    assert_eq!(replacement_runs.get(), 0);
    assert_eq!(visible(&view, window, cx), 1);

    tab_to(&view, window, cx, &action_of(replacement));
    keys(window, cx, "enter");
    assert_eq!(replacement_runs.get(), 1);
}

#[gpui::test]
fn toast_removals_report_exactly_one_id_and_reason(cx: &mut TestAppContext) {
    use crate::overlay::ToastCloseReason;

    let (window, view) = open(cx, HarnessOpts::default());
    let closed = Rc::new(RefCell::new(Vec::new()));
    let record = closed.clone();
    let opener = view.downgrade();
    update(&view, window, cx, |shell, _, cx| {
        shell.overlays.on_toast_closed(
            move |id, reason, _, cx| {
                opener
                    .update(cx, |shell, cx| {
                        assert!(shell.overlays.visible_toasts(cx) < 3);
                    })
                    .unwrap();
                record.borrow_mut().push((id, reason));
            },
            cx,
        );
    });

    let expired = show(&view, window, cx, ToastSpec::info("Saved"));
    let dismissed = show(&view, window, cx, ToastSpec::error("Failed"));
    let acted_on = show(
        &view,
        window,
        cx,
        ToastSpec::info("Updated").action("undo", "Undo"),
    );
    dismiss(&view, window, cx, dismissed);
    dismiss(&view, window, cx, dismissed);
    advance(cx, secs(5.0));
    let at = centre_of(&view, cx, &action_of(acted_on));
    visual(window, cx).simulate_click(at, Modifiers::none());
    cx.run_until_parked();

    assert_eq!(
        *closed.borrow(),
        [
            (dismissed, ToastCloseReason::Dismissed),
            (expired, ToastCloseReason::Expired),
            (acted_on, ToastCloseReason::Action),
        ]
    );
}

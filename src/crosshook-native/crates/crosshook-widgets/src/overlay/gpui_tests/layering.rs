//! Layering suite: how overlays at different priorities share one press, and callbacks that
//! reach back into the root view.

use gpui::{div, point, px, Entity, Modifiers, Styled as _, TestAppContext, WindowHandle};

use super::harness::{keys, open, rect_of, update, visual, HarnessOpts, Shell};
use crate::focus::{A11y, Role};
use crate::overlay::view::toast::dismiss_id;
use crate::overlay::{AnchorTarget, ConfirmSpec, MenuItem, ModalSpec, ToastSpec};

fn depth(window: WindowHandle<Shell>, view: &Entity<Shell>, cx: &mut TestAppContext) -> usize {
    update(view, window, cx, |shell, _, cx| shell.overlays.depth(cx))
}

/// Opens a plain modal (`DismissPolicy::MODAL`: an outside click closes it).
fn open_plain_modal(window: WindowHandle<Shell>, view: &Entity<Shell>, cx: &mut TestAppContext) {
    update(view, window, cx, |shell, _, cx| {
        shell.overlays.open_modal(
            ModalSpec::new("Settings").initial_focus("ok"),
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
    .expect("the stack has room");
}

fn click(window: WindowHandle<Shell>, cx: &mut TestAppContext, x: f32, y: f32) {
    visual(window, cx).simulate_click(point(px(x), px(y)), Modifiers::none());
    cx.run_until_parked();
}

#[gpui::test]
fn an_outside_click_closes_a_menu_but_not_the_modal_under_it(cx: &mut TestAppContext) {
    let (window, view) = open(cx, HarnessOpts::default());
    open_plain_modal(window, &view, cx);
    update(&view, window, cx, |shell, _, cx| {
        shell.overlays.open_menu(
            AnchorTarget::Point { x: 100.0, y: 100.0 },
            vec![MenuItem::action("one", "One")],
            |_, _, _| {},
            cx,
        )
    })
    .expect("the stack has room");
    assert_eq!(depth(window, &view, cx), 2);

    click(window, cx, 1200.0, 700.0);
    assert_eq!(
        depth(window, &view, cx),
        1,
        "the press closed the menu only; the modal stays open"
    );

    click(window, cx, 1200.0, 700.0);
    assert_eq!(
        depth(window, &view, cx),
        0,
        "the next press closes the modal"
    );
}

#[gpui::test]
fn while_a_modal_is_open_toasts_sit_under_its_backdrop(cx: &mut TestAppContext) {
    let (window, view) = open(cx, HarnessOpts::default());
    open_plain_modal(window, &view, cx);
    let toast = update(&view, window, cx, |shell, _, cx| {
        shell.overlays.toast(ToastSpec::info("Saved").sticky(), cx)
    });
    let dismiss = rect_of(&view, cx, dismiss_id(toast)).expect("the toast drew its dismiss button");

    // The press lands on the backdrop above the toast: the modal closes, the toast stays.
    click(
        window,
        cx,
        dismiss.x + dismiss.width / 2.0,
        dismiss.y + dismiss.height / 2.0,
    );
    assert_eq!(depth(window, &view, cx), 0, "the backdrop took the press");
    assert!(
        rect_of(&view, cx, dismiss_id(toast)).is_some(),
        "the toast's dismiss button never saw the press"
    );
}

#[gpui::test]
fn a_menu_opened_inside_a_popover_keeps_the_popover_open(cx: &mut TestAppContext) {
    let (window, view) = open(cx, HarnessOpts::default());
    update(&view, window, cx, |shell, _, cx| {
        shell.overlays.open_popover(
            AnchorTarget::Point { x: 200.0, y: 200.0 },
            crate::overlay::Placement::BELOW_START,
            ModalSpec::new("Filters"),
            |_, _, _, _| gpui::IntoElement::into_any_element(div().w(px(100.)).h(px(40.))),
            cx,
        )
    })
    .expect("the stack has room");
    update(&view, window, cx, |shell, _, cx| {
        shell.overlays.open_menu(
            AnchorTarget::Point { x: 220.0, y: 220.0 },
            vec![MenuItem::action("one", "One")],
            |_, _, _| {},
            cx,
        )
    })
    .expect("the stack has room");
    assert_eq!(
        depth(window, &view, cx),
        2,
        "the menu stacked on the popover"
    );

    update(&view, window, cx, |shell, _, cx| {
        shell.overlays.open_menu(
            AnchorTarget::Point { x: 240.0, y: 240.0 },
            vec![MenuItem::action("two", "Two")],
            |_, _, _| {},
            cx,
        )
    })
    .expect("the stack has room");
    assert_eq!(
        depth(window, &view, cx),
        2,
        "a second menu replaced the first, not the popover"
    );
}

#[gpui::test]
fn a_menu_choice_can_update_the_root_view(cx: &mut TestAppContext) {
    let (window, view) = open(cx, HarnessOpts::default());
    update(&view, window, cx, |shell, _, cx| {
        let root = cx.entity();
        shell.overlays.open_menu(
            AnchorTarget::Point { x: 100.0, y: 100.0 },
            vec![MenuItem::action("one", "One")],
            move |id, _, cx| {
                let id = id.to_owned();
                root.update(cx, |shell, _| shell.selected.borrow_mut().push(id));
            },
            cx,
        )
    })
    .expect("the stack has room");

    keys(window, cx, "enter");
    assert_eq!(depth(window, &view, cx), 0, "choosing closed the menu");
    assert_eq!(
        view.read_with(cx, |shell, _| shell.selected.borrow().clone()),
        ["one"],
        "on_select updated the root view without a double lease"
    );
}

#[gpui::test]
fn a_confirm_then_callback_can_update_the_root_view(cx: &mut TestAppContext) {
    let (window, view) = open(cx, HarnessOpts::default());
    update(&view, window, cx, |shell, _, cx| {
        let root = cx.entity();
        shell.overlays.confirm_then(
            ConfirmSpec::new("Rename", "Rename it?"),
            cx,
            move |answer, _, cx| {
                root.update(cx, |shell, _| {
                    shell.selected.borrow_mut().push(answer.to_string());
                });
            },
        )
    })
    .expect("the stack has room");

    keys(window, cx, "escape");
    assert_eq!(depth(window, &view, cx), 0);
    assert_eq!(
        view.read_with(cx, |shell, _| shell.selected.borrow().clone()),
        ["false"],
        "then updated the root view without a double lease"
    );
}

#[gpui::test]
fn a_menu_with_no_enabled_item_opens_nothing(cx: &mut TestAppContext) {
    let (window, view) = open(cx, HarnessOpts::default());
    let opened = update(&view, window, cx, |shell, _, cx| {
        shell.overlays.open_menu(
            AnchorTarget::Point { x: 100.0, y: 100.0 },
            vec![
                MenuItem::action("off", "Off").disabled(),
                MenuItem::Separator,
            ],
            |_, _, _| {},
            cx,
        )
    });
    assert_eq!(opened, None, "nothing could take focus, so nothing opened");
    assert_eq!(depth(window, &view, cx), 0);
}

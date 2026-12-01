//! Popover dismissal and focus restore on a headless window.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{div, point, px, IntoElement as _, Modifiers, Styled as _, TestAppContext};

use super::harness::{gpui_focused, keys, open, update, visual, HarnessOpts};
use crate::focus::{A11y, Role};
use crate::overlay::{AnchorTarget, DismissReason, ModalSpec, Placement};

#[gpui::test]
fn outside_press_and_escape_close_popovers_and_restore_the_opener(cx: &mut TestAppContext) {
    let (window, view) = open(
        cx,
        HarnessOpts {
            focus_first: true,
            ..HarnessOpts::default()
        },
    );
    let closed = Rc::new(RefCell::new(Vec::new()));

    for expected in [DismissReason::OutsideClick, DismissReason::Escape] {
        let record = closed.clone();
        let id = update(&view, window, cx, |shell, _, cx| {
            shell
                .overlays
                .open_popover(
                    AnchorTarget::Point { x: 150., y: 100. },
                    Placement::BELOW_START,
                    ModalSpec::new("Options")
                        .on_dismiss(move |id, reason, _, _| record.borrow_mut().push((id, reason))),
                    |modal, focus, window, cx| {
                        modal
                            .focusable(
                                "close",
                                A11y::new(Role::Button, "Close"),
                                div().w(px(100.)).h(px(36.)).into_any_element(),
                            )
                            .build(focus, window, cx)
                    },
                    cx,
                )
                .unwrap()
        });
        assert!(gpui_focused(
            window,
            cx,
            format!("overlay.{}.close", id.get())
        ));
        match expected {
            DismissReason::OutsideClick => {
                visual(window, cx).simulate_click(point(px(950.), px(650.)), Modifiers::none());
                cx.run_until_parked();
            }
            DismissReason::Escape => keys(window, cx, "escape"),
            _ => unreachable!(),
        }
        assert_eq!(closed.borrow().last(), Some(&(id, expected)));
        assert!(gpui_focused(window, cx, "base.open"));
    }
    assert_eq!(closed.borrow().len(), 2);
}

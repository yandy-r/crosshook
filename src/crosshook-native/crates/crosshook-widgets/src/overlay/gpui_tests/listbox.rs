//! List boxes (`Overlays::open_listbox`): what they refuse, where they open focused, what a pick
//! reports, and finding a window's overlays (`Overlays::for_window`).

use std::cell::RefCell;
use std::rc::Rc;

use gpui::TestAppContext;

use super::harness::{focused, gpui_focused, keys, open, update, HarnessOpts};
use crate::overlay::{AnchorTarget, ListboxOption, ListboxSpec, Overlays, MAX_MENU_ITEMS};

const ANCHOR: AnchorTarget = AnchorTarget::Point { x: 150., y: 100. };

fn options(labels: &[&str]) -> Vec<ListboxOption> {
    labels
        .iter()
        .map(|l| ListboxOption::new(l.to_string()))
        .collect()
}

#[gpui::test]
fn a_list_with_nothing_to_pick_or_too_many_options_opens_nothing(cx: &mut TestAppContext) {
    let (window, view) = open(cx, HarnessOpts::default());
    let refused = update(&view, window, cx, |shell, _, cx| {
        let none_enabled =
            ListboxSpec::new("Empty", vec![ListboxOption::new("Off").disabled(true)]);
        let too_many = ListboxSpec::new(
            "Long",
            (0..=MAX_MENU_ITEMS)
                .map(|i| ListboxOption::new(i.to_string()))
                .collect(),
        );
        [
            shell
                .overlays
                .open_listbox(ANCHOR, none_enabled, |_, _, _| {}, cx),
            shell.overlays.open_listbox(
                ANCHOR,
                ListboxSpec::new("None", Vec::new()),
                |_, _, _| {},
                cx,
            ),
            shell
                .overlays
                .open_listbox(ANCHOR, too_many, |_, _, _| {}, cx),
        ]
    });
    assert_eq!(refused, [None, None, None]);
    assert_eq!(
        update(&view, window, cx, |shell, _, cx| shell.overlays.depth(cx)),
        0
    );
}

#[gpui::test]
fn a_list_opens_on_its_highlight_and_reports_the_picked_index_after_restoring_focus(
    cx: &mut TestAppContext,
) {
    let (window, view) = open(
        cx,
        HarnessOpts {
            focus_first: true,
            ..HarnessOpts::default()
        },
    );
    let picked = Rc::new(RefCell::new(Vec::new()));
    let record = picked.clone();
    let id = update(&view, window, cx, |shell, _, cx| {
        let spec = ListboxSpec::new("Runner", options(&["A", "B", "C"]))
            .selected(Some(1))
            .highlighted(Some(1));
        shell.overlays.open_listbox(
            ANCHOR,
            spec,
            move |index, window, cx| {
                // The opener holds focus again by the time the pick is reported.
                let restored = window.focused(cx).is_some();
                record.borrow_mut().push((index, restored));
            },
            cx,
        )
    })
    .expect("the list opened");
    let option = |i: usize| format!("overlay.{}.option-{i}", id.get());
    assert_eq!(focused(&view, cx), Some(option(1)));
    assert!(gpui_focused(window, cx, option(1)));

    keys(window, cx, "down enter");
    assert_eq!(*picked.borrow(), [(2, true)]);
    assert_eq!(focused(&view, cx).as_deref(), Some("base.open"));
    assert!(gpui_focused(window, cx, "base.open"));
}

/// A window whose root view attached no overlays.
struct Bare;

impl gpui::Render for Bare {
    fn render(
        &mut self,
        _: &mut gpui::Window,
        _: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        gpui::Empty
    }
}

#[gpui::test]
fn for_window_finds_the_overlays_the_root_view_attached(cx: &mut TestAppContext) {
    let (window, view) = open(cx, HarnessOpts::default());
    let opened = window
        .update(cx, |_, window, cx| {
            let found = Overlays::for_window(window, cx)?;
            found.open_listbox(
                ANCHOR,
                ListboxSpec::new("Runner", options(&["A"])),
                |_, _, _| {},
                cx,
            )
        })
        .unwrap();
    cx.run_until_parked();
    assert!(
        opened.is_some(),
        "the found handle opens on the window's overlays"
    );
    assert_eq!(
        update(&view, window, cx, |shell, _, cx| shell.overlays.depth(cx)),
        1
    );

    let (_, bare) = cx.add_window_view(|_, _| Bare);
    let found = bare.update(|window, cx| Overlays::for_window(window, cx).is_some());
    assert!(!found, "a window without attached overlays has none");
}

#[gpui::test]
fn list_box_closes_are_not_reported_as_menu_closes(cx: &mut TestAppContext) {
    let (window, view) = open(
        cx,
        HarnessOpts {
            focus_first: true,
            ..HarnessOpts::default()
        },
    );
    let closes = Rc::new(RefCell::new(0));
    let count = closes.clone();
    update(&view, window, cx, |shell, _, cx| {
        shell
            .overlays
            .on_menu_closed(move |_, _, _, _| *count.borrow_mut() += 1, cx);
        shell.overlays.open_listbox(
            ANCHOR,
            ListboxSpec::new("Runner", options(&["A"])),
            |_, _, _| {},
            cx,
        )
    })
    .expect("the list opened");
    keys(window, cx, "escape");
    assert_eq!(*closes.borrow(), 0);
    assert_eq!(focused(&view, cx).as_deref(), Some("base.open"));
}

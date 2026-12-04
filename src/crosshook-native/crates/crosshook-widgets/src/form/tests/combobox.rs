use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    div, px, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render,
    Styled as _, TestAppContext, VisualTestContext, Window,
};

use super::{drawn, focused, keys, open, redraw, type_text};
use crate::focus::{A11y, FocusLayer, Focusable, Role, Zone};
use crate::form::{Combobox, ComboboxState, SelectOption};

fn runtimes() -> Vec<SelectOption<u32>> {
    [
        "Steam Runtime",
        "Proton GE",
        "GE-Proton",
        "Wine-GE",
        "Lutris",
    ]
    .into_iter()
    .zip(0..)
    .map(|(label, value)| SelectOption::new(value, label))
    .collect()
}

/// Debug selectors of the five options' rows.
const OPTION: [&str; 5] = [
    "combobox-option:runtime:0",
    "combobox-option:runtime:1",
    "combobox-option:runtime:2",
    "combobox-option:runtime:3",
    "combobox-option:runtime:4",
];

struct View {
    focus: FocusLayer,
    state: Entity<ComboboxState>,
    value: Option<u32>,
    changes: Rc<RefCell<Vec<u32>>>,
}

impl Render for View {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        let (changes, view) = (self.changes.clone(), cx.entity());
        let combobox = Combobox::new("runtime", &self.state, runtimes(), self.value.as_ref())
            .label("Runtime")
            .placeholder("Search runtimes")
            .on_change(move |v, _, cx| {
                changes.borrow_mut().push(*v);
                let v = *v;
                view.update(cx, |view, cx| {
                    view.value = Some(v);
                    cx.notify();
                });
            })
            .build(&mut self.focus, window, cx);
        let next = Focusable::new(
            "next",
            Zone::Content,
            A11y::new(Role::Button, "Next"),
            div().h(px(40.)).child("Next"),
        )
        .build(&mut self.focus, window, cx);
        let root = div()
            .size_full()
            .p(px(20.))
            .child(div().w(px(240.)).child(combobox))
            .child(next);
        self.focus.install(root, |v: &mut View| &mut v.focus, cx)
    }
}

fn open_view(
    cx: &mut TestAppContext,
    value: Option<u32>,
) -> (Entity<View>, &mut VisualTestContext) {
    open(cx, move |window, cx| View {
        focus: FocusLayer::new("t", cx),
        state: cx.new(|cx| ComboboxState::new(window, cx)),
        value,
        changes: Rc::default(),
    })
}

fn text(view: &Entity<View>, cx: &mut VisualTestContext) -> String {
    view.read_with(cx, |v, cx| v.state.read(cx).text(cx).to_string())
}

fn is_open(view: &Entity<View>, cx: &mut VisualTestContext) -> bool {
    view.read_with(cx, |v, cx| v.state.read(cx).is_open())
}

fn changes(view: &Entity<View>, cx: &mut VisualTestContext) -> Vec<u32> {
    view.read_with(cx, |v, _| v.changes.borrow().clone())
}

#[gpui::test]
fn typing_filters_and_down_enter_commits(cx: &mut TestAppContext) {
    let (view, cx) = open_view(cx, None);
    keys(cx, "tab");
    assert_eq!(focused(&view, cx, |v| &v.focus).as_deref(), Some("runtime"));

    type_text(cx, "ge");
    assert!(is_open(&view, cx));
    assert!(drawn(cx, "combobox-list:runtime"));
    // "GE-Proton" starts with the query; "Proton GE" and "Wine-GE" contain it.
    for shown in [1, 2, 3] {
        assert!(drawn(cx, OPTION[shown]));
    }
    for hidden in [0, 4] {
        assert!(!drawn(cx, OPTION[hidden]));
    }

    // The first match (GE-Proton) is highlighted; Down moves to Proton GE.
    keys(cx, "down enter");
    assert_eq!(changes(&view, cx), [1]);
    assert_eq!(text(&view, cx), "Proton GE");
    assert!(!is_open(&view, cx));
    assert!(!drawn(cx, "combobox-list:runtime"));
    assert_eq!(focused(&view, cx, |v| &v.focus).as_deref(), Some("runtime"));
}

#[gpui::test]
fn escape_restores_the_selected_label(cx: &mut TestAppContext) {
    let (view, cx) = open_view(cx, Some(4));
    assert_eq!(text(&view, cx), "Lutris");
    keys(cx, "tab");
    type_text(cx, "st");
    assert!(drawn(cx, OPTION[0]));
    keys(cx, "escape");
    assert!(!is_open(&view, cx));
    assert_eq!(text(&view, cx), "Lutris");
    assert!(changes(&view, cx).is_empty());

    // Down on a closed field opens the whole list on the selected option.
    keys(cx, "down");
    assert!(is_open(&view, cx));
    for option in OPTION {
        assert!(drawn(cx, option));
    }
    keys(cx, "up enter");
    assert_eq!(changes(&view, cx), [3]);
    assert_eq!(text(&view, cx), "Wine-GE");
}

#[gpui::test]
fn leaving_or_an_outside_change_shows_the_selected_label(cx: &mut TestAppContext) {
    let (view, cx) = open_view(cx, Some(0));
    keys(cx, "tab");
    type_text(cx, "lu");
    assert!(is_open(&view, cx));
    keys(cx, "tab");
    assert_eq!(focused(&view, cx, |v| &v.focus).as_deref(), Some("next"));
    assert!(!is_open(&view, cx));
    assert_eq!(text(&view, cx), "Steam Runtime");

    view.update(cx, |v, _| v.value = Some(2));
    redraw(&view, cx);
    assert_eq!(text(&view, cx), "GE-Proton");
}

#[gpui::test]
fn clicking_the_chevron_opens_and_closes_the_list(cx: &mut TestAppContext) {
    let (view, cx) = open_view(cx, Some(0));
    let chevron = cx
        .debug_bounds("combobox-chevron:runtime")
        .expect("chevron drawn");
    cx.simulate_click(chevron.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(is_open(&view, cx));
    assert!(drawn(cx, "combobox-list:runtime"));
    assert_eq!(focused(&view, cx, |v| &v.focus).as_deref(), Some("runtime"));

    cx.simulate_click(chevron.center(), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(!is_open(&view, cx));
    assert!(changes(&view, cx).is_empty());
}

#[gpui::test]
fn enter_right_after_typing_commits_the_live_first_match(cx: &mut TestAppContext) {
    let (view, cx) = open_view(cx, None);
    keys(cx, "tab");
    // Enter resolves the list from the live query and highlight, not from a frame's snapshot
    // (GPUI redraws a dirty window before each key event, so the harness cannot hold back the
    // frame in between; this pins the behaviour of the live path).
    cx.simulate_input("ge");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(changes(&view, cx), [2]);
    assert_eq!(text(&view, cx), "GE-Proton");
    assert!(!is_open(&view, cx));
}

#[gpui::test]
fn an_outside_change_while_focused_shows_the_new_label(cx: &mut TestAppContext) {
    let (view, cx) = open_view(cx, Some(0));
    keys(cx, "tab");
    assert_eq!(focused(&view, cx, |v| &v.focus).as_deref(), Some("runtime"));
    view.update(cx, |v, _| v.value = Some(4));
    redraw(&view, cx);
    assert_eq!(text(&view, cx), "Lutris");
}

#[gpui::test]
fn enter_during_composition_commits_the_preedit_and_picks_nothing(cx: &mut TestAppContext) {
    let (view, cx) = open_view(cx, None);
    keys(cx, "tab");
    type_text(cx, "ge");
    assert!(is_open(&view, cx));
    let input = view.read_with(cx, |v, cx| v.state.read(cx).input.clone());
    super::compose(&input, cx, "プ");
    keys(cx, "enter");
    assert!(changes(&view, cx).is_empty());
    assert_eq!(text(&view, cx), "geプ");
    assert_eq!(focused(&view, cx, |v| &v.focus).as_deref(), Some("runtime"));
}

#[gpui::test]
fn escape_during_composition_cancels_it_without_opening_the_list(cx: &mut TestAppContext) {
    let (view, cx) = open_view(cx, Some(2));
    keys(cx, "tab");
    let input = view.read_with(cx, |v, cx| v.state.read(cx).input.clone());
    keys(cx, "end");
    super::compose(&input, cx, "ゲ");
    keys(cx, "escape");
    assert!(!is_open(&view, cx));
    assert_eq!(text(&view, cx), "GE-Proton");
    assert!(changes(&view, cx).is_empty());
}

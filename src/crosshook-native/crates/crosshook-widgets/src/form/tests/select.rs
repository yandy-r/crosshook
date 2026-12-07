use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    div, px, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render,
    Styled as _, TestAppContext, Window,
};

use super::{drawn, focused, keys, open, redraw};
use crate::focus::{A11y, FocusLayer, Focusable, Role, Zone};
use crate::form::{filter_options, type_ahead_match, Select, SelectOption, SelectState};
use crate::theme::{Theme, ThemeOptions};

fn options(labels: &[&'static str]) -> Vec<SelectOption<&'static str>> {
    labels.iter().map(|l| SelectOption::new(*l, *l)).collect()
}

/// Proton versions; "Proton 8" is disabled.
fn protons() -> Vec<SelectOption<&'static str>> {
    vec![
        SelectOption::new("p9", "Proton 9"),
        SelectOption::new("p8", "Proton 8").disabled(true),
        SelectOption::new("ge", "GE-Proton"),
        SelectOption::new("exp", "Experimental"),
        SelectOption::new("p7", "Proton 7"),
    ]
}

struct View {
    focus: FocusLayer,
    state: Entity<SelectState>,
    options: Vec<SelectOption<&'static str>>,
    value: Rc<RefCell<Option<&'static str>>>,
    changes: Rc<RefCell<Vec<&'static str>>>,
}

impl Render for View {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        let value = *self.value.borrow();
        let (store, changes, view) = (self.value.clone(), self.changes.clone(), cx.entity());
        let select = Select::new("runner", &self.state, self.options.clone(), value.as_ref())
            .label("Proton version")
            .placeholder("Pick one")
            .description("The Proton build this game runs with.")
            .on_change(move |v, _, cx| {
                *store.borrow_mut() = Some(*v);
                changes.borrow_mut().push(*v);
                view.update(cx, |_, cx| cx.notify());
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
            .child(div().w(px(240.)).child(select))
            .child(next);
        self.focus.install(root, |v: &mut View| &mut v.focus, cx)
    }
}

fn open_view<'a>(
    cx: &'a mut TestAppContext,
    value: Option<&'static str>,
) -> (Entity<View>, &'a mut gpui::VisualTestContext) {
    open(cx, move |_, cx| View {
        focus: FocusLayer::new("t", cx),
        state: cx.new(|_| SelectState::new()),
        options: protons(),
        value: Rc::new(RefCell::new(value)),
        changes: Rc::default(),
    })
}

fn changes(view: &Entity<View>, cx: &mut gpui::VisualTestContext) -> Vec<&'static str> {
    view.read_with(cx, |v, _| v.changes.borrow().clone())
}

fn is_open(view: &Entity<View>, cx: &mut gpui::VisualTestContext) -> bool {
    view.read_with(cx, |v, cx| v.state.read(cx).is_open())
}

#[gpui::test]
fn the_description_reaches_the_trigger_node(cx: &mut TestAppContext) {
    use crate::a11y::snapshot::{tree, Recorder};

    cx.update(|cx| cx.set_global(Recorder::default()));
    let (view, cx) = open_view(cx, None);
    redraw(&view, cx);
    cx.update(|_, cx| {
        let (update, keys) = tree(cx);
        let (_, id) = keys
            .iter()
            .find(|(key, _)| key == "runner")
            .expect("recorded");
        let (_, node) = update
            .nodes
            .iter()
            .find(|(key, _)| key == id)
            .expect("node");
        assert_eq!(node.role(), gpui::Role::ComboBox);
        assert_eq!(node.label(), Some("Proton version"));
        assert_eq!(
            node.description(),
            Some("The Proton build this game runs with.")
        );
    });
}

#[gpui::test]
fn keyboard_opens_moves_past_disabled_and_commits(cx: &mut TestAppContext) {
    let (view, cx) = open_view(cx, None);
    keys(cx, "tab");
    assert_eq!(focused(&view, cx, |v| &v.focus).as_deref(), Some("runner"));
    assert!(!drawn(cx, "select-list:runner"));

    keys(cx, "enter");
    assert!(is_open(&view, cx));
    assert!(drawn(cx, "select-list:runner"));
    assert!(drawn(cx, "select-option:runner:3"));

    // Proton 9 -> (Proton 8 is disabled) GE-Proton -> Experimental.
    keys(cx, "down down enter");
    assert_eq!(changes(&view, cx), ["exp"]);
    assert!(!is_open(&view, cx));
    assert!(!drawn(cx, "select-list:runner"));
    assert_eq!(focused(&view, cx, |v| &v.focus).as_deref(), Some("runner"));
}

#[gpui::test]
fn escape_and_tab_close_without_a_change(cx: &mut TestAppContext) {
    let (view, cx) = open_view(cx, Some("ge"));
    keys(cx, "tab enter");
    // Opens on the selected option.
    assert_eq!(
        view.read_with(cx, |v, cx| v.state.read(cx).highlighted()),
        Some(2)
    );
    keys(cx, "up escape");
    assert!(!is_open(&view, cx));
    assert!(changes(&view, cx).is_empty());
    assert_eq!(focused(&view, cx, |v| &v.focus).as_deref(), Some("runner"));

    keys(cx, "space home end");
    assert!(is_open(&view, cx));
    assert_eq!(
        view.read_with(cx, |v, cx| v.state.read(cx).highlighted()),
        Some(4)
    );
    keys(cx, "tab");
    assert!(!is_open(&view, cx));
    assert!(changes(&view, cx).is_empty());
    assert_eq!(focused(&view, cx, |v| &v.focus).as_deref(), Some("next"));
}

#[gpui::test]
fn type_ahead_on_a_closed_select_picks_the_match(cx: &mut TestAppContext) {
    let (view, cx) = open_view(cx, None);
    keys(cx, "tab p");
    assert_eq!(changes(&view, cx), ["p9"]);
    assert!(!is_open(&view, cx));

    // A repeated initial cycles through the options that start with it, skipping disabled ones.
    keys(cx, "p");
    assert_eq!(changes(&view, cx), ["p9", "p7"]);
}

#[gpui::test]
fn type_ahead_in_an_open_list_moves_the_highlight(cx: &mut TestAppContext) {
    let (view, cx) = open_view(cx, None);
    keys(cx, "tab enter g");
    assert!(is_open(&view, cx));
    assert_eq!(
        view.read_with(cx, |v, cx| v.state.read(cx).highlighted()),
        Some(2)
    );
    assert!(changes(&view, cx).is_empty());
    keys(cx, "enter");
    assert_eq!(changes(&view, cx), ["ge"]);
}

#[gpui::test]
fn controller_mode_opens_a_full_height_list(cx: &mut TestAppContext) {
    let (view, cx) = open_view(cx, None);
    cx.update(|_, cx| {
        Theme::set_global(
            Theme::new(ThemeOptions {
                controller_mode: true,
                ..Default::default()
            }),
            cx,
        );
    });
    redraw(&view, cx);
    keys(cx, "tab enter");
    let list = cx.debug_bounds("select-list:runner").expect("list drawn");
    let viewport = cx.update(|window, _| window.viewport_size());
    assert_eq!(list.origin.y, px(0.));
    assert_eq!(list.size.height, viewport.height);
}

#[test]
fn type_ahead_matches_prefixes_case_insensitively_and_cycles() {
    let opts = protons();
    assert_eq!(type_ahead_match(&opts, "ge", None), Some(2));
    assert_eq!(type_ahead_match(&opts, "EXP", None), Some(3));
    assert_eq!(type_ahead_match(&opts, "proton 8", None), None, "disabled");
    assert_eq!(type_ahead_match(&opts, "x", None), None);
    assert_eq!(type_ahead_match(&opts, "", None), None);
    // One character repeated cycles from after the current option, wrapping.
    let opts = options(&["Alpha", "Beta", "Apex", "Arc"]);
    assert_eq!(type_ahead_match(&opts, "a", Some(0)), Some(2));
    assert_eq!(type_ahead_match(&opts, "aa", Some(2)), Some(3));
    assert_eq!(type_ahead_match(&opts, "aaa", Some(3)), Some(0));
    // A longer word keeps the current option while it still matches.
    assert_eq!(type_ahead_match(&opts, "ap", Some(2)), Some(2));
    assert_eq!(type_ahead_match(&opts, "al", Some(2)), Some(0));
}

#[test]
fn filter_puts_prefix_matches_before_substring_matches() {
    let opts = options(&[
        "Steam Runtime",
        "Proton GE",
        "GE-Proton",
        "Wine-GE",
        "Lutris",
    ]);
    assert_eq!(filter_options(&opts, ""), [0, 1, 2, 3, 4]);
    assert_eq!(filter_options(&opts, "  "), [0, 1, 2, 3, 4]);
    assert_eq!(filter_options(&opts, "ge"), [2, 1, 3]);
    assert_eq!(filter_options(&opts, "PROTON"), [1, 2]);
    assert!(filter_options(&opts, "xyz").is_empty());
}

#[gpui::test]
fn clicking_opens_and_picks(cx: &mut TestAppContext) {
    let (view, cx) = open_view(cx, None);
    let trigger = cx
        .debug_bounds("select-trigger:runner")
        .expect("trigger drawn");
    cx.simulate_click(trigger.center(), gpui::Modifiers::none());
    assert!(is_open(&view, cx));
    // A disabled option ignores clicks.
    let disabled = cx
        .debug_bounds("select-option:runner:1")
        .expect("option drawn");
    cx.simulate_click(disabled.center(), gpui::Modifiers::none());
    assert!(is_open(&view, cx));
    let option = cx
        .debug_bounds("select-option:runner:2")
        .expect("option drawn");
    cx.simulate_click(option.center(), gpui::Modifiers::none());
    assert_eq!(changes(&view, cx), ["ge"]);
    assert!(!is_open(&view, cx));
}

#[gpui::test]
fn shrinking_the_options_while_open_drops_a_stale_highlight(cx: &mut TestAppContext) {
    let (view, cx) = open_view(cx, None);
    let highlighted = |view: &Entity<View>, cx: &mut gpui::VisualTestContext| {
        view.read_with(cx, |v, cx| v.state.read(cx).highlighted())
    };
    // Highlights the last of five options, then leaves only `keep` of them.
    let stale = |view: &Entity<View>, cx: &mut gpui::VisualTestContext, keep: usize| {
        view.update(cx, |v, _| v.options = protons());
        redraw(view, cx);
        keys(cx, "end");
        assert_eq!(highlighted(view, cx), Some(4));
        view.update(cx, |v, _| v.options.truncate(keep));
        redraw(view, cx);
        assert!(is_open(view, cx));
    };
    keys(cx, "tab enter");

    // Down and Up from a highlight past the end start over at an end; nothing panics.
    stale(&view, cx, 2);
    keys(cx, "down");
    assert_eq!(highlighted(&view, cx), Some(0));
    stale(&view, cx, 1);
    keys(cx, "up");
    assert_eq!(highlighted(&view, cx), Some(0));
    // Enter on a stale highlight closes without a change.
    stale(&view, cx, 1);
    keys(cx, "enter");
    assert!(!is_open(&view, cx));
    assert!(changes(&view, cx).is_empty());
}

#[gpui::test]
fn clicking_the_open_trigger_closes_without_a_change(cx: &mut TestAppContext) {
    let (view, cx) = open_view(cx, Some("p9"));
    let trigger = cx
        .debug_bounds("select-trigger:runner")
        .expect("trigger drawn");
    cx.simulate_click(trigger.center(), gpui::Modifiers::none());
    assert!(is_open(&view, cx));
    keys(cx, "down");
    assert_eq!(
        view.read_with(cx, |v, cx| v.state.read(cx).highlighted()),
        Some(2)
    );
    cx.simulate_click(trigger.center(), gpui::Modifiers::none());
    assert!(!is_open(&view, cx));
    assert!(changes(&view, cx).is_empty());

    // Enter still picks the highlighted option.
    keys(cx, "enter down enter");
    assert_eq!(changes(&view, cx), ["ge"]);
}

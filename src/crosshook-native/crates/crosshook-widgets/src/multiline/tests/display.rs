//! What the field shows: help, error, counter, and the accessibility node.

use accesskit_consumer::Tree;
use gpui::{accesskit, TestAppContext, VisualTestContext};

use super::{drawn, keys, open, type_text, Setup};
use crate::a11y::snapshot;

#[gpui::test]
fn an_error_replaces_the_help_text(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, "", Setup::default());
    assert!(drawn(cx, "field-help:notes"));
    assert!(!drawn(cx, "field-error:notes"));
    assert!(drawn(cx, "field-required:notes"));

    view.update(cx, |v, cx| {
        v.setup.error = Some("Too long");
        cx.notify();
    });
    cx.run_until_parked();
    assert!(drawn(cx, "field-error:notes"));
    assert!(!drawn(cx, "field-help:notes"));
}

#[gpui::test]
fn the_counter_shows_only_with_a_max_length(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, "abc", Setup::default());
    assert!(!drawn(cx, "multiline-count:notes"));
    view.update(cx, |v, cx| {
        v.setup.max_length = Some(10);
        cx.notify();
    });
    cx.run_until_parked();
    assert!(drawn(cx, "multiline-count:notes"));
}

/// The field's node as a screen reader sees it: role, name and description.
fn node(cx: &mut VisualTestContext) -> (accesskit::Role, Option<String>, Option<String>) {
    let (update, keys) = cx.update(|_, cx| snapshot::tree(cx));
    let index = keys
        .iter()
        .position(|(key, _)| key == "notes")
        .expect("the field's node");
    let tree = Tree::new(update, true);
    let state = tree.state();
    let node = state.root().children().nth(index).expect("node");
    (node.role(), node.label(), node.description())
}

#[gpui::test]
fn the_accessible_node_is_a_named_multi_line_text_input(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, "", Setup::default());
    let (role, name, description) = node(cx);
    assert_eq!(role, accesskit::Role::MultilineTextInput);
    assert_eq!(name.as_deref(), Some("Launch notes"));
    assert_eq!(description.as_deref(), Some("Shown on the launch page"));

    keys(cx, "tab tab");
    type_text(cx, "secret-ish text");
    view.update(cx, |v, cx| {
        v.setup.error = Some("Too long");
        cx.notify();
    });
    cx.run_until_parked();
    let (_, name, description) = node(cx);
    // The value never becomes the name; the error is read as the description.
    assert_eq!(name.as_deref(), Some("Launch notes"));
    assert_eq!(description.as_deref(), Some("Too long"));
}

#[test]
fn the_counter_shows_the_real_count_and_turns_danger_past_the_limit() {
    use crate::multiline::field::counter;
    use crate::theme::ColorToken;
    assert_eq!(counter(3, 10), ("3 / 10".into(), ColorToken::TextSubtle));
    assert_eq!(counter(10, 10), ("10 / 10".into(), ColorToken::TextSubtle));
    assert_eq!(counter(12, 10), ("12 / 10".into(), ColorToken::Danger));
}

#[gpui::test]
fn an_outside_value_over_the_limit_is_shown_whole_with_its_counter(cx: &mut TestAppContext) {
    let setup = Setup {
        max_length: Some(4),
        ..Setup::default()
    };
    let (view, cx) = open(cx, "abcdef", setup);
    assert_eq!(super::shown(&view, cx), "abcdef");
    assert!(drawn(cx, "multiline-count:notes"));
    // The counter's text and colour: the real count, in the danger colour.
    let used = view.read_with(cx, |v, cx| v.state.read(cx).value(cx).chars().count());
    assert_eq!(
        crate::multiline::field::counter(used, 4),
        ("6 / 4".into(), crate::theme::ColorToken::Danger)
    );
    keys(cx, "tab tab");
    type_text(cx, "x");
    assert_eq!(super::shown(&view, cx), "abcdef", "nothing typed is added");
}

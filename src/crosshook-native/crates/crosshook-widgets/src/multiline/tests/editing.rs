//! Focus traversal, typing, newlines, the max length and Ctrl+Tab.

use gpui::TestAppContext;

use super::{focused, keys, open, shown, type_text, value, Setup};

#[gpui::test]
fn tab_enters_the_field_and_tab_and_shift_tab_leave_it(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, "", Setup::default());
    keys(cx, "tab");
    assert_eq!(focused(&view, cx).as_deref(), Some("before"));
    keys(cx, "tab");
    assert_eq!(focused(&view, cx).as_deref(), Some("notes"));
    keys(cx, "tab");
    assert_eq!(focused(&view, cx).as_deref(), Some("after"));
    keys(cx, "shift-tab");
    assert_eq!(focused(&view, cx).as_deref(), Some("notes"));
    keys(cx, "shift-tab");
    assert_eq!(focused(&view, cx).as_deref(), Some("before"));
    // Tab moved focus each time; it never indented the text.
    assert_eq!(shown(&view, cx), "");
}

#[gpui::test]
fn typing_and_enter_report_a_multi_line_value(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, "", Setup::default());
    keys(cx, "tab tab");
    type_text(cx, "first");
    keys(cx, "enter");
    type_text(cx, "second");
    assert_eq!(value(&view, cx), "first\nsecond");
    // Enter edited the text and kept focus in the field.
    assert_eq!(focused(&view, cx).as_deref(), Some("notes"));
}

#[gpui::test]
fn the_value_echo_keeps_the_caret_and_an_outside_change_replaces_the_text(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, "Alpha", Setup::default());
    keys(cx, "tab tab");
    keys(cx, "ctrl-end");
    type_text(cx, " one");
    type_text(cx, " two");
    assert_eq!(value(&view, cx), "Alpha one two");
    view.update(cx, |v, cx| {
        v.value = "Reloaded".to_owned();
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(shown(&view, cx), "Reloaded");
}

#[gpui::test]
fn max_length_stops_typing_and_cuts_a_paste(cx: &mut TestAppContext) {
    let setup = Setup {
        max_length: Some(8),
        ..Setup::default()
    };
    let (view, cx) = open(cx, "", setup);
    keys(cx, "tab tab");
    type_text(cx, "abcdef");
    keys(cx, "enter");
    type_text(cx, "g");
    assert_eq!(value(&view, cx), "abcdef\ng");
    let changes = view.read_with(cx, |v, _| v.changes);
    // At the limit: nothing is added and nothing is reported.
    type_text(cx, "h");
    type_text(cx, "i");
    assert_eq!(shown(&view, cx), "abcdef\ng");
    assert_eq!(value(&view, cx), "abcdef\ng");
    assert_eq!(view.read_with(cx, |v, _| v.changes), changes);
    // A long paste keeps what fits, and the caret ends after it.
    keys(cx, "backspace backspace backspace");
    type_text(cx, "0123456789");
    assert_eq!(value(&view, cx), "abcde012");
    type_text(cx, "x");
    assert_eq!(value(&view, cx), "abcde012");
    keys(cx, "backspace");
    type_text(cx, "Z");
    assert_eq!(value(&view, cx), "abcde01Z");
}

#[gpui::test]
fn ctrl_tab_inserts_a_tab_only_where_allowed_and_never_moves_focus(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, "", Setup::default());
    keys(cx, "tab tab");
    type_text(cx, "a");
    keys(cx, "ctrl-tab");
    assert_eq!(focused(&view, cx).as_deref(), Some("notes"));
    assert_eq!(shown(&view, cx), "a");

    let setup = Setup {
        allow_tab: true,
        max_length: Some(3),
        ..Setup::default()
    };
    view.update(cx, |v, cx| {
        v.setup = setup;
        cx.notify();
    });
    cx.run_until_parked();
    keys(cx, "ctrl-tab");
    type_text(cx, "b");
    assert_eq!(focused(&view, cx).as_deref(), Some("notes"));
    assert_eq!(value(&view, cx), "a\tb");
    // At the max length a tab does not fit either.
    keys(cx, "ctrl-tab");
    assert_eq!(shown(&view, cx), "a\tb");
    assert_eq!(focused(&view, cx).as_deref(), Some("notes"));
}

#[gpui::test]
fn a_disabled_field_is_skipped_by_tab(cx: &mut TestAppContext) {
    let setup = Setup {
        disabled: true,
        ..Setup::default()
    };
    let (view, cx) = open(cx, "", setup);
    keys(cx, "tab tab");
    assert_eq!(focused(&view, cx).as_deref(), Some("after"));
    keys(cx, "shift-tab");
    assert_eq!(focused(&view, cx).as_deref(), Some("before"));
}

#[gpui::test]
fn edits_never_cut_an_outside_value_over_the_limit(cx: &mut TestAppContext) {
    let setup = Setup {
        max_length: Some(4),
        ..Setup::default()
    };
    let (view, cx) = open(cx, "abcdef", setup);
    keys(cx, "tab tab");
    keys(cx, "ctrl-end");
    // Typing adds nothing, wherever the caret is, and cuts nothing the user did not type.
    type_text(cx, "x");
    keys(cx, "left left");
    type_text(cx, "y");
    assert_eq!(shown(&view, cx), "abcdef");
    assert_eq!(view.read_with(cx, |v, _| v.changes), 0);
    // Deletions are always allowed, and reported.
    keys(cx, "backspace");
    assert_eq!(value(&view, cx), "abcef");
    keys(cx, "backspace backspace");
    assert_eq!(value(&view, cx), "aef");
    // Under the limit again: typing fits up to it.
    type_text(cx, "XY");
    assert_eq!(value(&view, cx), "aXef");
}

#[gpui::test]
fn enter_during_composition_commits_the_preedit_without_a_newline(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, "", Setup::default());
    keys(cx, "tab tab");
    let textarea = view.read_with(cx, |v, cx| v.state.read(cx).textarea.clone());
    crate::form::tests::compose(&textarea, cx, "中文");
    keys(cx, "enter");
    assert_eq!(value(&view, cx), "中文");
    // Committed: the next Enter is a newline again.
    keys(cx, "enter");
    assert_eq!(value(&view, cx), "中文\n");
}

#[gpui::test]
fn escape_during_composition_drops_the_preedit(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, "", Setup::default());
    keys(cx, "tab tab");
    type_text(cx, "note ");
    let textarea = view.read_with(cx, |v, cx| v.state.read(cx).textarea.clone());
    crate::form::tests::compose(&textarea, cx, "한");
    keys(cx, "escape");
    assert_eq!(shown(&view, cx), "note ");
    assert_eq!(focused(&view, cx).as_deref(), Some("notes"));
}

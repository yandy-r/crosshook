use gpui::{
    div, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, Styled as _,
    TestAppContext, VisualTestContext, Window,
};

use super::{drawn, focused, keys, open, type_text};
use crate::focus::FocusLayer;
use crate::form::{row_errors, KeyValueRow, KeyValueTable, KeyValueTableState, RowError};

fn row(key: &str, value: &str) -> KeyValueRow {
    KeyValueRow::new(key, value)
}

#[test]
fn rows_without_errors_report_none() {
    assert!(row_errors(&[]).is_empty());
    let rows = [row("PROTON_LOG", "1"), row("DXVK_HUD", "fps")];
    assert_eq!(row_errors(&rows), [None, None]);
}

#[test]
fn a_fully_empty_row_is_a_draft() {
    let rows = [row("", ""), row("  ", " ")];
    assert_eq!(row_errors(&rows), [None, None]);
}

#[test]
fn a_value_without_a_name_is_an_empty_key() {
    let rows = [row("", "1"), row("   ", "x")];
    assert_eq!(
        row_errors(&rows),
        [Some(RowError::EmptyKey), Some(RowError::EmptyKey)]
    );
}

#[test]
fn every_copy_of_a_trimmed_name_is_a_duplicate() {
    let rows = [row("A", "1"), row("B", "2"), row(" A ", "3"), row("A", "")];
    assert_eq!(
        row_errors(&rows),
        [
            Some(RowError::DuplicateKey),
            None,
            Some(RowError::DuplicateKey),
            Some(RowError::DuplicateKey),
        ]
    );
}

#[test]
fn names_compare_case_sensitively() {
    let rows = [row("path", "1"), row("PATH", "2")];
    assert_eq!(row_errors(&rows), [None, None]);
}

#[test]
fn messages_are_fixed_text() {
    assert_eq!(RowError::EmptyKey.message(), "Enter a name");
    assert_eq!(RowError::DuplicateKey.message(), "Duplicate name");
}

struct View {
    focus: FocusLayer,
    kv: Entity<KeyValueTableState>,
    rows: Vec<KeyValueRow>,
}

impl Render for View {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        let view = cx.weak_entity();
        let table = KeyValueTable::new("t", &self.kv, &self.rows)
            .label("Environment variables")
            .on_change(move |rows, _, cx| {
                view.update(cx, |v, cx| {
                    v.rows = rows;
                    cx.notify();
                })
                .ok();
            })
            .build(&mut self.focus, window, cx);
        let root = div().size_full().child(table);
        self.focus.install(root, |v: &mut View| &mut v.focus, cx)
    }
}

fn table(
    cx: &mut TestAppContext,
    rows: Vec<KeyValueRow>,
) -> (Entity<View>, &mut VisualTestContext) {
    open(cx, move |window, cx| View {
        focus: FocusLayer::new("t", cx),
        kv: cx.new(|cx| KeyValueTableState::new(window, cx)),
        rows,
    })
}

fn rows(view: &Entity<View>, cx: &mut VisualTestContext) -> Vec<KeyValueRow> {
    view.read_with(cx, |v, _| v.rows.clone())
}

fn focus_of(view: &Entity<View>, cx: &mut VisualTestContext) -> Option<String> {
    focused(view, cx, |v| &v.focus)
}

#[gpui::test]
fn typing_in_a_key_cell_reports_the_edited_rows(cx: &mut TestAppContext) {
    let (view, cx) = table(cx, vec![row("", "")]);
    keys(cx, "tab");
    assert_eq!(focus_of(&view, cx).as_deref(), Some("t.0.key"));
    type_text(cx, "PROTON_LOG");
    keys(cx, "tab");
    type_text(cx, "1");
    assert_eq!(rows(&view, cx), [row("PROTON_LOG", "1")]);
}

#[gpui::test]
fn add_appends_a_row_and_focuses_its_key(cx: &mut TestAppContext) {
    let (view, cx) = table(cx, vec![row("A", "1")]);
    keys(cx, "tab tab tab tab");
    assert_eq!(focus_of(&view, cx).as_deref(), Some("t.add"));
    keys(cx, "enter");
    assert_eq!(rows(&view, cx), [row("A", "1"), row("", "")]);
    assert_eq!(focus_of(&view, cx).as_deref(), Some("t.1.key"));
    type_text(cx, "B");
    assert_eq!(rows(&view, cx), [row("A", "1"), row("B", "")]);
}

#[gpui::test]
fn a_duplicate_key_marks_both_rows_until_cleared(cx: &mut TestAppContext) {
    let (view, cx) = table(cx, vec![row("A", "1"), row("", "")]);
    assert!(!drawn(cx, "kv-error:t:0"));
    keys(cx, "tab tab tab tab");
    assert_eq!(focus_of(&view, cx).as_deref(), Some("t.1.key"));
    type_text(cx, "A");
    assert!(drawn(cx, "kv-error:t:0"));
    assert!(drawn(cx, "kv-error:t:1"));
    keys(cx, "backspace");
    assert_eq!(rows(&view, cx), [row("A", "1"), row("", "")]);
    assert!(!drawn(cx, "kv-error:t:0"));
    assert!(!drawn(cx, "kv-error:t:1"));
}

#[gpui::test]
fn remove_drops_the_row_and_focuses_a_neighbour(cx: &mut TestAppContext) {
    let (view, cx) = table(cx, vec![row("A", "1"), row("B", "2")]);
    keys(cx, "tab tab tab");
    assert_eq!(focus_of(&view, cx).as_deref(), Some("t.0.remove"));
    keys(cx, "enter");
    assert_eq!(rows(&view, cx), [row("B", "2")]);
    assert_eq!(focus_of(&view, cx).as_deref(), Some("t.0.remove"));
    keys(cx, "enter");
    assert!(rows(&view, cx).is_empty());
    assert_eq!(focus_of(&view, cx).as_deref(), Some("t.add"));
}

#[gpui::test]
fn an_external_reset_replaces_the_cell_text(cx: &mut TestAppContext) {
    let (view, cx) = table(cx, vec![row("A", "1")]);
    view.update(cx, |v, cx| {
        v.rows = vec![row("B", "2"), row("C", "3")];
        cx.notify();
    });
    cx.run_until_parked();
    // Edit row 1's value: the reported rows carry the reset text of every cell.
    keys(cx, "tab tab tab tab tab");
    assert_eq!(focus_of(&view, cx).as_deref(), Some("t.1.value"));
    type_text(cx, "4");
    assert_eq!(rows(&view, cx), [row("B", "2"), row("C", "34")]);
}

#[gpui::test]
fn an_external_reset_of_the_focused_cell_replaces_its_text(cx: &mut TestAppContext) {
    let (view, cx) = table(cx, vec![row("A", "1")]);
    keys(cx, "tab");
    assert_eq!(focus_of(&view, cx).as_deref(), Some("t.0.key"));
    view.update(cx, |v, _| v.rows = vec![row("B", "1")]);
    super::redraw(&view, cx);
    // The cell shows the reset text, so typing appends to it (not to the stale "A").
    type_text(cx, "X");
    assert_eq!(rows(&view, cx), [row("BX", "1")]);
}

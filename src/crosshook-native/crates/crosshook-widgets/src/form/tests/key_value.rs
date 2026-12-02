use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    div, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, SharedString,
    Styled as _, TestAppContext, VisualTestContext, Window,
};

use super::{drawn, focused, keys, open, type_text};
use crate::a11y::snapshot::{self, Recorder};
use crate::focus::FocusLayer;
use crate::form::{
    row_errors, CellErrors, KeyValueBlur, KeyValueCell, KeyValueRow, KeyValueTable,
    KeyValueTableState, RowError,
};

fn row(key: &str, value: &str) -> KeyValueRow {
    KeyValueRow::new(key, value)
}

fn error(message: &str) -> Option<SharedString> {
    Some(message.into())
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

/// Every blur the table reported: `(index, cell, rows)`.
type Blurs = Rc<RefCell<Vec<(usize, KeyValueCell, Vec<KeyValueRow>)>>>;

struct View {
    focus: FocusLayer,
    kv: Entity<KeyValueTableState>,
    rows: Vec<KeyValueRow>,
    /// The caller's validation, when it validates the rows itself.
    errors: Option<Vec<CellErrors>>,
    /// Set once the view reports blurs into it.
    blurs: Option<Blurs>,
}

impl Render for View {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        let view = cx.weak_entity();
        let mut table = KeyValueTable::new("t", &self.kv, &self.rows)
            .label("Environment variables")
            .on_change(move |rows, _, cx| {
                view.update(cx, |v, cx| {
                    v.rows = rows;
                    cx.notify();
                })
                .ok();
            });
        if let Some(errors) = &self.errors {
            table = table.cell_errors(errors.clone());
        }
        if let Some(blurs) = self.blurs.clone() {
            table = table.on_blur(move |blur: KeyValueBlur, _, _| {
                blurs.borrow_mut().push((blur.index, blur.cell, blur.rows));
            });
        }
        let table = table.build(&mut self.focus, window, cx);
        let root = div().size_full().child(table);
        self.focus.install(root, |v: &mut View| &mut v.focus, cx)
    }
}

/// Opens a table whose rows `rows` are validated by the caller (`errors`) and that reports
/// blurs into `blurs`; `None` leaves the table's own behaviour in place. A table that reports
/// blurs gets the active window: gpui reports focus and blur only there.
fn table_with(
    cx: &mut TestAppContext,
    rows: Vec<KeyValueRow>,
    errors: Option<Vec<CellErrors>>,
    blurs: Option<Blurs>,
) -> (Entity<View>, &mut VisualTestContext) {
    let active = blurs.is_some();
    let (view, cx) = open(cx, move |window, cx| View {
        focus: FocusLayer::new("t", cx),
        kv: cx.new(|cx| KeyValueTableState::new(window, cx)),
        rows,
        errors,
        blurs,
    });
    if active {
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
    }
    (view, cx)
}

/// Draws a frame, so gpui reports the focus change the last keystroke made.
fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
}

fn table(
    cx: &mut TestAppContext,
    rows: Vec<KeyValueRow>,
) -> (Entity<View>, &mut VisualTestContext) {
    table_with(cx, rows, None, None)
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

#[test]
fn the_row_alert_shows_the_key_cells_error_before_the_value_cells() {
    let both = CellErrors {
        key: error("Reserved name"),
        value: error("NUL byte"),
    };
    assert_eq!(both.message().as_deref(), Some("Reserved name"));
    let value = CellErrors {
        key: None,
        value: error("NUL byte"),
    };
    assert_eq!(value.message().as_deref(), Some("NUL byte"));
    assert_eq!(CellErrors::default().message(), None);
}

#[gpui::test]
fn caller_errors_replace_the_tables_own_validation(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(Recorder::default()));
    // Row 0 is one the table would flag (a value without a name) that the caller calls valid;
    // the caller flags row 1's value cell and both cells of row 2.
    let (view, cx) = table_with(
        cx,
        vec![row("", "1"), row("PATH", "a=b"), row("B", "")],
        Some(vec![
            CellErrors::default(),
            CellErrors {
                key: None,
                value: error("NUL byte"),
            },
            CellErrors {
                key: error("Reserved name"),
                value: error("NUL byte"),
            },
        ]),
        None,
    );
    assert!(!drawn(cx, "kv-error:t:0"));
    assert!(!drawn(cx, "kv-invalid:t:0.key"));
    assert!(!drawn(cx, "kv-invalid:t:0.value"));
    assert!(drawn(cx, "kv-error:t:1"));
    assert!(!drawn(cx, "kv-invalid:t:1.key"));
    assert!(drawn(cx, "kv-invalid:t:1.value"));
    assert!(drawn(cx, "kv-error:t:2"));
    assert!(drawn(cx, "kv-invalid:t:2.key"));
    assert!(drawn(cx, "kv-invalid:t:2.value"));

    // A shorter list leaves the rows past its end valid.
    view.update(cx, |v, cx| {
        v.errors = Some(Vec::new());
        cx.notify();
    });
    cx.run_until_parked();
    for index in 0..3 {
        assert!(!drawn(cx, leak(format!("kv-error:t:{index}"))));
        assert!(!drawn(cx, leak(format!("kv-invalid:t:{index}.key"))));
        assert!(!drawn(cx, leak(format!("kv-invalid:t:{index}.value"))));
    }
    // Every row is still drawn: the list never decides the row count.
    let nodes = recorded(cx);
    for index in 0..3 {
        assert!(
            name_of(&nodes, &format!("t.{index}.key.kit")).is_some(),
            "row {index} drawn"
        );
    }

    // Without caller errors the table's own validation is back: the name cell is
    // marked, the value cell never.
    view.update(cx, |v, cx| {
        v.errors = None;
        cx.notify();
    });
    cx.run_until_parked();
    assert!(drawn(cx, "kv-error:t:0"));
    assert!(drawn(cx, "kv-invalid:t:0.key"));
    assert!(!drawn(cx, "kv-invalid:t:0.value"));
    assert!(!drawn(cx, "kv-error:t:1"));
    assert!(!drawn(cx, "kv-invalid:t:1.key"));
}

#[gpui::test]
fn blur_reports_the_cell_and_the_rows_once(cx: &mut TestAppContext) {
    let blurs: Blurs = Default::default();
    let (view, cx) = table_with(cx, vec![row("", "")], None, Some(blurs.clone()));
    assert!(blurs.borrow().is_empty(), "nothing lost focus yet");
    keys(cx, "tab");
    assert_eq!(focus_of(&view, cx).as_deref(), Some("t.0.key"));
    type_text(cx, "PROTON_LOG");
    keys(cx, "tab");
    draw(cx);
    assert_eq!(
        &*blurs.borrow(),
        &[(0, KeyValueCell::Key, vec![row("PROTON_LOG", "")])],
        "the key input blurred with its edit applied"
    );
    assert_eq!(focus_of(&view, cx).as_deref(), Some("t.0.value"));
    type_text(cx, "1");
    keys(cx, "tab");
    draw(cx);
    assert_eq!(
        &*blurs.borrow(),
        &[
            (0, KeyValueCell::Key, vec![row("PROTON_LOG", "")]),
            (0, KeyValueCell::Value, vec![row("PROTON_LOG", "1")]),
        ],
        "the value input blurred once, with the current rows"
    );
    // The value's blur left the remove button focused; on to the add button: no input
    // loses focus any more.
    assert_eq!(focus_of(&view, cx).as_deref(), Some("t.0.remove"));
    keys(cx, "tab");
    draw(cx);
    assert_eq!(focus_of(&view, cx).as_deref(), Some("t.add"));
    assert_eq!(blurs.borrow().len(), 2);
    assert_eq!(rows(&view, cx), [row("PROTON_LOG", "1")]);
}

#[gpui::test]
fn a_table_without_caller_errors_or_a_blur_callback_behaves_as_before(cx: &mut TestAppContext) {
    let (view, cx) = table(cx, vec![row("", "1")]);
    // The table's own validation marks the name cell only.
    assert!(drawn(cx, "kv-error:t:0"));
    assert!(drawn(cx, "kv-invalid:t:0.key"));
    assert!(!drawn(cx, "kv-invalid:t:0.value"));
    assert_eq!(row_errors(&[row("", "1")]), [Some(RowError::EmptyKey)]);
    // Leaving the inputs edits and reports the rows, and nothing else happens.
    keys(cx, "tab");
    type_text(cx, "A");
    keys(cx, "tab");
    type_text(cx, "2");
    keys(cx, "tab");
    assert_eq!(rows(&view, cx), [row("A", "12")]);
    assert!(!drawn(cx, "kv-error:t:0"));
    assert_eq!(focus_of(&view, cx).as_deref(), Some("t.0.remove"));
}

/// Keeps a built selector alive for `drawn`.
fn leak(selector: String) -> &'static str {
    Box::leak(selector.into_boxed_str())
}

/// A table set up the way the Environment sub-tab sets it: Classic's column labels and the
/// remove button's name.
struct Labelled {
    focus: FocusLayer,
    kv: Entity<KeyValueTableState>,
    rows: Vec<KeyValueRow>,
}

impl Render for Labelled {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        let view = cx.weak_entity();
        let table = KeyValueTable::new("t", &self.kv, &self.rows)
            .key_placeholder("DXVK_HUD")
            .value_placeholder("1")
            .key_label("Key")
            .value_label("Value")
            .remove_label(REMOVE)
            .on_change(move |rows, _, cx| {
                view.update(cx, |v, cx| {
                    v.rows = rows;
                    cx.notify();
                })
                .ok();
            })
            .build(&mut self.focus, window, cx);
        let root = div().size_full().child(table);
        self.focus
            .install(root, |v: &mut Labelled| &mut v.focus, cx)
    }
}

const REMOVE: &str = "Remove this environment variable row";

/// `(key, name)` of every node the last frame recorded.
fn recorded(cx: &mut VisualTestContext) -> Vec<(String, Option<String>)> {
    let (update, keys) = cx.update(|_, cx| snapshot::tree(cx));
    let tree = accesskit_consumer::Tree::new(update, true);
    let root = tree.state().root();
    assert_eq!(root.children().len(), keys.len());
    keys.into_iter()
        .zip(root.children())
        .map(|((key, _), node)| (key, node.label()))
        .collect()
}

/// The accessible name of node `key`.
fn name_of(recorded: &[(String, Option<String>)], key: &str) -> Option<String> {
    recorded
        .iter()
        .find(|(k, _)| k == key)
        .unwrap_or_else(|| panic!("no node {key} in {recorded:?}"))
        .1
        .clone()
}

#[gpui::test]
fn a_screen_sets_the_cell_names_and_the_remove_name(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(Recorder::default()));
    let (view, cx) = open(cx, |window, cx| Labelled {
        focus: FocusLayer::new("t", cx),
        kv: cx.new(|cx| KeyValueTableState::new(window, cx)),
        rows: vec![row("DXVK_HUD", "1")],
    });
    let recorded = recorded(cx);
    assert_eq!(name_of(&recorded, "t.0.key.kit").as_deref(), Some("Key"));
    assert_eq!(
        name_of(&recorded, "t.0.value.kit").as_deref(),
        Some("Value")
    );
    assert_eq!(name_of(&recorded, "t.0.remove").as_deref(), Some(REMOVE));
    // The names change nothing about editing: the rows still report as before.
    keys(cx, "tab");
    type_text(cx, "X");
    assert_eq!(
        view.read_with(cx, |v: &Labelled, _| v.rows.clone()),
        [row("DXVK_HUDX", "1")]
    );
}

#[gpui::test]
fn without_screen_labels_the_default_names_hold(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_global(Recorder::default()));
    let (_view, cx) = table(cx, vec![row("A", "1")]);
    let recorded = recorded(cx);
    for (key, name) in [
        ("t.0.key.kit", "Name 1"),
        ("t.0.value.kit", "Value 1"),
        ("t.0.remove", "Remove row 1"),
        ("t.add", "Add variable"),
    ] {
        assert_eq!(name_of(&recorded, key).as_deref(), Some(name), "{key}");
    }
}

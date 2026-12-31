//! `#[gpui::test]` tests: each widget in a small view on a headless `TestAppContext`, driven by
//! real keystrokes, clicks and wheel events through the real keymap.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::ops::Range;
use std::rc::Rc;

use gpui::{
    div, point, px, size, AppContext as _, Context, Entity, IntoElement, Modifiers,
    ParentElement as _, Pixels, Render, ScrollDelta, ScrollEvent, Styled as _, TestAppContext,
    VisualTestContext, Window, WindowBounds, WindowHandle, WindowOptions,
};

use super::{
    bind_keys, Column, GridSpec, Layout, LogChunk, LogRing, LogView, LogViewState, SortDirection,
    SortState, VirtualList, VirtualListState, VirtualTable, VirtualTableState,
};
use crate::focus::{self, A11y, FocusLayer, Focusable, Role, Zone};

/// Height of the box the widget under test fills.
const BOX_HEIGHT: f32 = 300.0;
/// Height of the "before" button above it.
const BUTTON_HEIGHT: f32 = 40.0;
const ROW: f32 = 20.0;

#[derive(Clone)]
enum Widget {
    List(VirtualListState),
    Log(LogViewState),
    Table(VirtualTableState<Game>),
    /// A table whose view sorts the rows: header activations land in `activated`.
    ExternalTable(VirtualTableState<Game>),
}

#[derive(Clone, Debug, PartialEq)]
struct Game {
    name: &'static str,
    size: u32,
}

struct Harness {
    focus: FocusLayer,
    widget: Widget,
    /// Items built by the last frame.
    built: Rc<RefCell<BTreeSet<usize>>>,
    reported: Rc<RefCell<Vec<Range<usize>>>>,
    activated: Rc<RefCell<Vec<usize>>>,
}

impl Render for Harness {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        self.built.borrow_mut().clear();
        let before = Focusable::new(
            "before",
            Zone::Content,
            A11y::new(Role::Button, "Before"),
            div().w(px(100.)).h(px(BUTTON_HEIGHT - 4.)),
        )
        .build(&mut self.focus, window, cx);
        let widget = match self.widget.clone() {
            Widget::List(state) => {
                let built = self.built.clone();
                let reported = self.reported.clone();
                let activated = self.activated.clone();
                let measured = state.layout() == Layout::Measured;
                VirtualList::new("games", "Games", &state, move |ctx, _, _| {
                    built.borrow_mut().insert(ctx.index);
                    let height = if measured {
                        ROW + (ctx.index % 3) as f32 * 10.
                    } else {
                        ROW
                    };
                    div()
                        .w_full()
                        .h(px(height))
                        .child(format!("item {}", ctx.index))
                        .into_any_element()
                })
                .on_visible_range(move |range, _, _| reported.borrow_mut().push(range))
                .on_activate(move |ix, _, _| activated.borrow_mut().push(ix))
                .build(&mut self.focus, window, cx)
            }
            Widget::Log(state) => {
                LogView::new("log", "Launch log", &state).build(&mut self.focus, window, cx)
            }
            Widget::Table(state) => {
                let activated = self.activated.clone();
                VirtualTable::new("table", "Games", &state)
                    .on_activate(move |row, _, _| activated.borrow_mut().push(row))
                    .build(&mut self.focus, window, cx)
            }
            Widget::ExternalTable(state) => {
                let activated = self.activated.clone();
                VirtualTable::new("table", "Games", &state)
                    .on_sort(move |column, _, _| activated.borrow_mut().push(column))
                    .build(&mut self.focus, window, cx)
            }
        };
        let root = div()
            .size_full()
            .flex()
            .flex_col()
            .child(div().h(px(BUTTON_HEIGHT)).child(before))
            .child(div().w(px(1000.)).h(px(BOX_HEIGHT)).child(widget));
        self.focus.install(root, |h: &mut Harness| &mut h.focus, cx)
    }
}

type Opened = (WindowHandle<Harness>, Entity<Harness>, VisualTestContext);

fn open(cx: &mut TestAppContext, widget: Widget) -> Opened {
    let window = cx.update(|cx| {
        focus::bind_keys(cx);
        bind_keys(cx);
        let bounds = gpui::Bounds {
            origin: gpui::Point::default(),
            size: size(px(1280.), px(800.)),
        };
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            |_, cx| {
                cx.new(|cx| Harness {
                    focus: FocusLayer::new("test", cx),
                    widget,
                    built: Rc::default(),
                    reported: Rc::default(),
                    activated: Rc::default(),
                })
            },
        )
        .expect("open window")
    });
    cx.run_until_parked();
    let view = window.root(cx).expect("root view");
    let visual = VisualTestContext::from_window(window.into(), cx);
    (window, view, visual)
}

fn keys(window: WindowHandle<Harness>, cx: &mut TestAppContext, keys: &str) {
    cx.simulate_keystrokes(window.into(), keys);
    cx.run_until_parked();
}

fn redraw(window: WindowHandle<Harness>, cx: &mut TestAppContext) {
    window.update(cx, |_, _, cx| cx.notify()).unwrap();
    cx.run_until_parked();
}

fn built(view: &Entity<Harness>, cx: &mut TestAppContext) -> BTreeSet<usize> {
    view.read_with(cx, |h, _| h.built.borrow().clone())
}

fn focused(view: &Entity<Harness>, cx: &mut TestAppContext) -> Option<String> {
    view.read_with(cx, |h, _| {
        h.focus.zones().focused().map(|id| id.as_str().to_owned())
    })
}

/// Scrolls the wheel by `dy` pixels over the widget (positive scrolls up).
fn wheel(cx: &mut VisualTestContext, dy: f32) {
    cx.simulate_event(ScrollEvent {
        position: point(px(500.), px(BUTTON_HEIGHT + BOX_HEIGHT - 40.)),
        delta: ScrollDelta::Pixels(point(px(0.), px(dy))),
        ..Default::default()
    });
    cx.run_until_parked();
}

fn rows(count: usize) -> VirtualListState {
    VirtualListState::new(Layout::Rows { height: px(ROW) }, count)
}

/// Rows that fit in the box (the list's focus wrapper takes a few pixels).
const FIT: usize = (BOX_HEIGHT / ROW) as usize;

#[gpui::test]
fn only_the_rows_in_view_are_built(cx: &mut TestAppContext) {
    let state = rows(10_000);
    let (_, view, _) = open(cx, Widget::List(state.clone()));
    let built = built(&view, cx);
    assert!(
        built.len() <= FIT + 1 && built.iter().all(|&ix| ix <= FIT),
        "built {built:?} of 10,000 rows"
    );
    let visible = state.visible_range();
    assert_eq!(visible.start, 0);
    assert!(visible.end <= FIT + 1 && visible.end >= FIT - 1);
    let reported = view.read_with(cx, |h, _| h.reported.borrow().clone());
    assert_eq!(
        reported.last(),
        Some(&visible),
        "the visible range is reported"
    );
}

#[gpui::test]
fn keyboard_focus_moves_into_rows_that_were_never_built(cx: &mut TestAppContext) {
    let state = rows(10_000);
    let (window, view, _) = open(cx, Widget::List(state.clone()));
    keys(window, cx, "tab tab");
    assert_eq!(focused(&view, cx).as_deref(), Some("games"));
    assert_eq!(
        state.cursor(),
        Some(0),
        "focus puts the cursor on the first row"
    );

    for _ in 0..(FIT + 10) {
        keys(window, cx, "down");
    }
    let target = FIT + 10;
    assert_eq!(state.cursor(), Some(target));
    let built_now = built(&view, cx);
    assert!(
        built_now.contains(&target),
        "the cursor row is built: {built_now:?}"
    );
    // uniform_list also builds row 0 once per frame to measure the row height.
    assert!(
        !built_now.contains(&1),
        "the top rows are culled: {built_now:?}"
    );
    assert!(state.visible_range().contains(&target));

    keys(window, cx, "end");
    assert_eq!(state.cursor(), Some(9_999));
    assert!(built(&view, cx).contains(&9_999));
    keys(window, cx, "pageup");
    assert!(state.cursor().unwrap() < 9_999 - FIT / 2);
    keys(window, cx, "enter");
    let activated = view.read_with(cx, |h, _| h.activated.borrow().clone());
    assert_eq!(
        activated,
        vec![state.cursor().unwrap()],
        "Enter activates the cursor row"
    );

    keys(window, cx, "home");
    assert_eq!(state.cursor(), Some(0));
    assert!(built(&view, cx).contains(&0));
    keys(window, cx, "up");
    assert_eq!(
        focused(&view, cx).as_deref(),
        Some("before"),
        "Up on the first row hands off to the focus layer"
    );
}

#[gpui::test]
fn the_grid_culls_whole_rows_and_moves_by_row(cx: &mut TestAppContext) {
    let spec = GridSpec {
        min_cell_width: px(200.),
        row_height: px(100.),
        gap: px(0.),
    };
    let state = VirtualListState::new(Layout::Grid(spec), 500);
    let (window, view, _) = open(cx, Widget::List(state.clone()));
    assert_eq!(
        state.columns(),
        4,
        "1000px minus the focus ring fits four 200px cards"
    );
    let built_now = built(&view, cx);
    assert!(
        built_now.len() <= 4 * 4 && built_now.iter().all(|&ix| ix < 16),
        "only the cards in view are built: {built_now:?}"
    );
    assert!(
        built_now.contains(&5) && built_now.contains(&11),
        "the first frame's column change redraws with four cards per row: {built_now:?}"
    );
    keys(window, cx, "tab tab");
    assert_eq!(state.cursor(), Some(0));
    keys(window, cx, "down right right right");
    assert_eq!(state.cursor(), Some(7));
    keys(window, cx, "right");
    assert_eq!(
        state.cursor(),
        Some(7),
        "Right at a row end leaves the grid's cursor"
    );
    keys(window, cx, "end");
    assert_eq!(state.cursor(), Some(499));
    assert!(built(&view, cx).contains(&499));
    assert!(state.visible_range().contains(&499));
}

#[gpui::test]
fn measured_rows_build_only_what_is_in_view(cx: &mut TestAppContext) {
    let state = VirtualListState::new(Layout::Measured, 10_000);
    let (window, view, _) = open(cx, Widget::List(state.clone()));
    redraw(window, cx);
    let built_now = built(&view, cx);
    assert!(
        !built_now.is_empty() && built_now.len() < 40,
        "measured rows plus overdraw: {built_now:?}"
    );
    keys(window, cx, "tab tab end");
    assert_eq!(state.cursor(), Some(9_999));
    for _ in 0..3 {
        redraw(window, cx);
    }
    let built_now = built(&view, cx);
    assert!(built_now.contains(&9_999), "{built_now:?}");
}

fn lines(range: Range<usize>) -> LogChunk {
    LogChunk::Lines(range.map(|i| format!("line {i}")).collect())
}

#[gpui::test]
fn the_log_follows_the_tail_pauses_on_scroll_up_and_resumes(cx: &mut TestAppContext) {
    let log = LogViewState::default();
    let (window, _, mut visual) = open(cx, Widget::Log(log.clone()));
    log.push(lines(0..1000));
    redraw(window, cx);
    redraw(window, cx);
    assert!(log.is_following());
    assert_eq!(
        log.list().visible_range().end,
        1000,
        "the newest line is in view"
    );

    wheel(&mut visual, 200.);
    redraw(window, cx);
    assert!(!log.is_following(), "scrolling up pauses follow-tail");
    let paused_at = log.list().visible_range();
    assert!(paused_at.end < 1000);

    log.push(lines(1000..1100));
    redraw(window, cx);
    redraw(window, cx);
    assert_eq!(
        log.list().visible_range(),
        paused_at,
        "a paused view stays put"
    );
    assert_eq!(log.new_while_paused(), 100);

    log.jump_to_latest();
    redraw(window, cx);
    redraw(window, cx);
    assert!(log.is_following());
    assert_eq!(log.list().visible_range().end, 1100);
    assert_eq!(log.new_while_paused(), 0);

    wheel(&mut visual, 200.);
    redraw(window, cx);
    assert!(!log.is_following());
    wheel(&mut visual, -100_000.);
    redraw(window, cx);
    assert!(
        log.is_following(),
        "scrolling back to the bottom resumes follow-tail"
    );
}

#[gpui::test]
fn a_scroll_up_sticks_while_lines_stream_in(cx: &mut TestAppContext) {
    let log = LogViewState::default();
    let (window, _, mut visual) = open(cx, Widget::Log(log.clone()));
    log.push(lines(0..1000));
    redraw(window, cx);
    redraw(window, cx);
    assert!(log.is_following());
    wheel(&mut visual, 200.);
    // Output arrives in the same frame as the scroll-up.
    log.push(lines(1000..1010));
    redraw(window, cx);
    redraw(window, cx);
    assert!(!log.is_following(), "the scroll-up pauses follow-tail");
    assert!(
        log.list().visible_range().end < 1000,
        "the view stays where the user scrolled: {:?}",
        log.list().visible_range()
    );
}

#[gpui::test]
fn the_log_ring_evicts_and_a_paused_view_keeps_its_lines(cx: &mut TestAppContext) {
    let log = LogViewState::new(LogRing::new(100, usize::MAX));
    let (window, _, mut visual) = open(cx, Widget::Log(log.clone()));
    log.push(lines(0..250));
    redraw(window, cx);
    redraw(window, cx);
    assert_eq!(log.read(LogRing::len), 100, "the ring keeps its cap");
    assert_eq!(
        log.read(|r| r.shown(0).unwrap().text.to_string()),
        "line 150"
    );

    wheel(&mut visual, 300.);
    redraw(window, cx);
    assert!(!log.is_following());
    let top = log.list().visible_range().start;
    let top_seq = log.read(|r| r.shown(top).unwrap().seq);

    log.push(lines(250..260));
    redraw(window, cx);
    redraw(window, cx);
    assert_eq!(log.read(LogRing::len), 100);
    let top = log.list().visible_range().start;
    assert_eq!(
        log.read(|r| r.shown(top).unwrap().seq),
        top_seq,
        "evicting from the front keeps the same lines in view"
    );
}

#[gpui::test]
fn log_lines_are_selectable_and_copyable(cx: &mut TestAppContext) {
    let log = LogViewState::default();
    let (window, view, mut visual) = open(cx, Widget::Log(log.clone()));
    log.push(lines(0..5));
    redraw(window, cx);
    let line_height = log.list().layout();
    let Layout::Rows { height } = line_height else {
        panic!("log rows are fixed")
    };
    let top = first_line_y(&view, window, cx);
    let at = |line: usize| point(px(300.), top + height * (line as f32 + 0.5));
    visual.simulate_click(at(1), Modifiers::default());
    visual.simulate_click(
        at(3),
        Modifiers {
            shift: true,
            ..Modifiers::default()
        },
    );
    assert_eq!(
        log.selection_text().as_deref(),
        Some("line 1\nline 2\nline 3")
    );
    keys(window, cx, "ctrl-c");
    assert_eq!(
        cx.read_from_clipboard().and_then(|c| c.text()).as_deref(),
        Some("line 1\nline 2\nline 3")
    );
    keys(window, cx, "ctrl-a ctrl-c");
    assert_eq!(
        cx.read_from_clipboard().and_then(|c| c.text()).as_deref(),
        Some("line 0\nline 1\nline 2\nline 3\nline 4")
    );
}

#[gpui::test]
fn the_log_copy_button_keeps_earlier_lines_after_an_append(cx: &mut TestAppContext) {
    let log = LogViewState::default();
    let (window, view, _) = open(cx, Widget::Log(log.clone()));
    let copy_all = |cx: &mut TestAppContext| {
        for _ in 0..10 {
            if focused(&view, cx).as_deref() == Some("log.copy") {
                break;
            }
            keys(window, cx, "tab");
        }
        keys(window, cx, "enter");
        cx.read_from_clipboard().and_then(|c| c.text())
    };
    log.push(lines(0..3));
    redraw(window, cx);
    assert_eq!(copy_all(cx).as_deref(), Some("line 0\nline 1\nline 2"));
    log.push(lines(3..4));
    redraw(window, cx);
    assert_eq!(
        copy_all(cx).as_deref(),
        Some("line 0\nline 1\nline 2\nline 3")
    );
}

/// The window y of the log's first line: Tabs to the lines and reads their registered bounds.
fn first_line_y(
    view: &Entity<Harness>,
    window: WindowHandle<Harness>,
    cx: &mut TestAppContext,
) -> Pixels {
    for _ in 0..10 {
        if focused(view, cx).as_deref() == Some("log.lines") {
            break;
        }
        keys(window, cx, "tab");
    }
    let rect = view
        .read_with(cx, |h, _| h.focus.focused_rect())
        .expect("the log lines are focused");
    px(rect.y + 2.)
}

fn games() -> Vec<Game> {
    vec![
        Game {
            name: "Cyberpunk",
            size: 70,
        },
        Game {
            name: "Alan Wake",
            size: 90,
        },
        Game {
            name: "Balatro",
            size: 1,
        },
    ]
}

#[gpui::test]
fn table_headers_sort_and_the_cursor_keeps_its_row(cx: &mut TestAppContext) {
    let columns = vec![
        Column::new("Name", |g: &Game| g.name.into()).sortable(),
        Column::new("Size", |g: &Game| format!("{} GB", g.size).into())
            .sortable_by(|a: &Game, b: &Game| a.size.cmp(&b.size)),
    ];
    let state = VirtualTableState::new(columns, games(), px(ROW));
    let (window, view, _) = open(cx, Widget::Table(state.clone()));
    assert_eq!(
        &*state.order(),
        &[0, 1, 2],
        "unsorted rows keep source order"
    );

    keys(window, cx, "tab tab");
    assert_eq!(focused(&view, cx).as_deref(), Some("table.sort.0"));
    keys(window, cx, "enter");
    assert_eq!(&*state.order(), &[1, 2, 0], "Name ascending");
    keys(window, cx, "enter");
    assert_eq!(&*state.order(), &[0, 2, 1], "Name descending");

    keys(window, cx, "tab tab");
    assert_eq!(focused(&view, cx).as_deref(), Some("table.rows"));
    keys(window, cx, "down");
    assert_eq!(state.focused_row(), Some(2), "the cursor is on Balatro");
    state.toggle_sort(1);
    assert_eq!(&*state.order(), &[2, 0, 1], "Size ascending");
    assert_eq!(
        state.focused_row(),
        Some(2),
        "the cursor stays on Balatro after a sort"
    );
    keys(window, cx, "enter");
    let activated = view.read_with(cx, |h, _| h.activated.borrow().clone());
    assert_eq!(activated, vec![2], "activation reports the source row");

    keys(window, cx, "shift-tab");
    assert_eq!(
        focused(&view, cx).as_deref(),
        Some("table.sort.1"),
        "the header stays in place above the rows"
    );
}

/// A view that sorts its own rows gets the header activation and sets the arrow; the
/// table keeps the rows in the order given.
#[gpui::test]
fn external_sort_headers_report_the_column_and_keep_the_order(cx: &mut TestAppContext) {
    let columns = vec![
        Column::new("Name", |g: &Game| g.name.into()).sortable_externally(),
        Column::new("Size", |g: &Game| format!("{} GB", g.size).into()),
    ];
    let state = VirtualTableState::new(columns, games(), px(ROW));
    let (window, view, _) = open(cx, Widget::ExternalTable(state.clone()));
    keys(window, cx, "tab tab");
    assert_eq!(focused(&view, cx).as_deref(), Some("table.sort.0"));
    keys(window, cx, "enter");
    let sorted = view.read_with(cx, |h, _| h.activated.borrow().clone());
    assert_eq!(sorted, vec![0], "the view hears the sorted column");
    assert_eq!(&*state.order(), &[0, 1, 2], "the table does not reorder");
    state.show_sort(Some(SortState {
        column: 0,
        direction: SortDirection::Descending,
    }));
    assert_eq!(state.sort().map(|s| s.column), Some(0));
    assert_eq!(&*state.order(), &[0, 1, 2]);
    keys(window, cx, "tab");
    assert_eq!(
        focused(&view, cx).as_deref(),
        Some("table.rows"),
        "a column without a sort is a plain header"
    );
}

/// The focused log reads its cursor line (M2-14, YAN-2803): the drawn lines are items of the
/// named list, placed in the whole log, and the cursor line is the active descendant, so each
/// arrow move gives a screen reader the line it lands on.
#[gpui::test]
fn the_focused_log_reads_the_line_its_cursor_moves_to(cx: &mut TestAppContext) {
    use accesskit_consumer::Tree;
    use gpui::accesskit::{Role as AkRole, Toggled};

    use crate::a11y::snapshot::{self, Recorder};

    cx.update(|cx| cx.set_global(Recorder::default()));
    let log = LogViewState::default();
    let (window, view, mut visual) = open(cx, Widget::Log(log.clone()));
    log.push(lines(0..1000));
    redraw(window, cx);
    redraw(window, cx);
    for _ in 0..10 {
        if focused(&view, cx).as_deref() == Some("log.lines") {
            break;
        }
        keys(window, cx, "tab");
    }
    assert_eq!(focused(&view, cx).as_deref(), Some("log.lines"));

    let spoken = |visual: &mut VisualTestContext| {
        visual.update(|_, cx| snapshot::clear(cx));
        visual.update(|window, _| window.refresh());
        visual.run_until_parked();
        let (update, _) = visual.update(|_, cx| snapshot::tree(cx));
        let tree = Tree::new(update, true);
        let state = tree.state();
        let list = state
            .root()
            .children()
            .find(|node| node.role() == AkRole::List)
            .expect("the log's list");
        assert_eq!(list.label().as_deref(), Some("Launch log"));
        assert_eq!(
            list.size_of_set(),
            Some(1000),
            "the list reports the log's line count, not the drawn rows (YAN-2808)"
        );
        let items: Vec<_> = list
            .children()
            .filter(|node| node.role() == AkRole::ListItem)
            .collect();
        assert!(!items.is_empty(), "the drawn lines are the list's items");
        for item in &items {
            let position = item.position_in_set().expect("a position");
            assert_eq!(item.label(), Some(format!("line {}", position - 1)));
            assert_eq!(item.size_of_set(), Some(1000));
        }
        let radios: Vec<_> = state
            .root()
            .children()
            .filter(|node| node.role() == AkRole::RadioButton)
            .map(|node| (node.label().unwrap_or_default(), node.toggled()))
            .collect();
        assert_eq!(
            radios,
            [
                ("Show All".to_owned(), Some(Toggled::True)),
                ("Show Info".to_owned(), Some(Toggled::False)),
                ("Show Warnings".to_owned(), Some(Toggled::False)),
                ("Show Errors".to_owned(), Some(Toggled::False)),
            ],
            "the level filter reports the active level (YAN-2807)"
        );
        assert!(
            state
                .root()
                .children()
                .all(|node| node.role() != AkRole::RadioGroup),
            "the level filter is not an AT-SPI panel (YAN-2808)"
        );
        let groups: Vec<_> = state
            .root()
            .children()
            .filter(|node| node.label().as_deref() == Some("Log level"))
            .collect();
        assert_eq!(groups.len(), 1, "the filter name is carried once");
        assert_eq!(groups[0].role(), AkRole::Section);
        let focus = state.focus().expect("a focused node");
        assert_eq!(focus.role(), AkRole::ListItem);
        assert_ne!(
            focus.is_selected(),
            Some(false),
            "the focused line is not read as not selected (YAN-2808)"
        );
        focus.label().expect("the focused line is named")
    };

    let first = spoken(&mut visual);
    keys(window, cx, "up");
    let up = spoken(&mut visual);
    assert_ne!(up, first, "Up moves to and reads another line");
    keys(window, cx, "end");
    assert_eq!(spoken(&mut visual), "line 999");
    keys(window, cx, "home");
    assert_eq!(spoken(&mut visual), "line 0");
}

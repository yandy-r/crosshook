//! [`VirtualTable::min_width`]: a table wider than its box scrolls sideways (YAN-3244). A
//! horizontal scroll over it moves only the table (never its rows or the page around it, which
//! gpui would turn into a vertical scroll), and a header the keyboard moves to is revealed.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    div, point, px, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    Pixels, Render, ScrollDelta, ScrollEvent, ScrollHandle, StatefulInteractiveElement as _,
    Styled as _, TestAppContext, VisualTestContext, Window,
};

use super::{Column, ColumnWidth, VirtualTable, VirtualTableState};
use crate::focus::{A11y, FocusLayer, Focusable, Role, Zone};
use crate::form::tests::{focused, keys, open};

/// The table's columns: a fill Name and six fixed 150 px columns (900 px fixed).
const FIXED: f32 = 150.0;
const MIN_WIDTH: f32 = 1000.0;
/// The table's box: narrower than [`MIN_WIDTH`], so it scrolls sideways.
const BOX_WIDTH: f32 = 400.0;
const BOX_HEIGHT: f32 = 200.0;
const ROWS: usize = 50;
/// The headers' debug selectors (`<id>.sort.<index>`).
const HEADERS: [&str; 7] = [
    "t.sort.0", "t.sort.1", "t.sort.2", "t.sort.3", "t.sort.4", "t.sort.5", "t.sort.6",
];

/// A vertical page (as the shell's) with a Before button and the table in a box (400 px wide
/// unless a test resizes it). The
/// page counts the wheel events that reach it.
struct View {
    focus: FocusLayer,
    table: VirtualTableState<usize>,
    page: ScrollHandle,
    page_wheels: Rc<Cell<usize>>,
    min_width: f32,
    box_width: f32,
}

impl Render for View {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        let before = Focusable::new(
            "before",
            Zone::Content,
            A11y::new(Role::Button, "Before"),
            div().w(px(80.)).h(px(30.)).child("Before"),
        )
        .build(&mut self.focus, window, cx);
        let table = VirtualTable::new("t", "Rows", &self.table)
            .min_width(px(self.min_width))
            .build(&mut self.focus, window, cx);
        let page_wheels = self.page_wheels.clone();
        let page = div()
            .id("page")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.page)
            .on_scroll(move |_, _, _| page_wheels.set(page_wheels.get() + 1))
            .flex()
            .flex_col()
            .child(before)
            .child(
                div()
                    .flex_none()
                    .w(px(self.box_width))
                    .h(px(BOX_HEIGHT))
                    .child(table),
            )
            .child(div().h(px(3000.)).flex_none());
        self.focus.install(
            div().size_full().child(page),
            |v: &mut View| &mut v.focus,
            cx,
        )
    }
}

fn columns() -> Vec<Column<usize>> {
    let mut columns =
        vec![Column::new("Name", |row: &usize| format!("row {row}").into()).sortable_externally()];
    for index in 0..6 {
        columns.push(
            Column::new(format!("C{index}"), |row: &usize| row.to_string().into())
                .width(ColumnWidth::Fixed(px(FIXED)))
                .sortable_externally(),
        );
    }
    columns
}

fn open_table(cx: &mut TestAppContext) -> (Entity<View>, &mut VisualTestContext) {
    open_table_at(cx, MIN_WIDTH)
}

fn open_table_at(
    cx: &mut TestAppContext,
    min_width: f32,
) -> (Entity<View>, &mut VisualTestContext) {
    open(cx, move |_, cx| View {
        min_width,
        box_width: BOX_WIDTH,
        focus: FocusLayer::new("t", cx),
        table: VirtualTableState::new(columns(), (0..ROWS).collect(), px(20.)),
        page: ScrollHandle::new(),
        page_wheels: Rc::default(),
    })
}

/// The table's sideways offset and its furthest offset.
fn side(view: &Entity<View>, cx: &mut VisualTestContext) -> (f32, f32) {
    view.read_with(cx, |v, _| {
        let handle = v.table.side_scroll();
        (
            f32::from(handle.offset().x),
            f32::from(handle.max_offset().x),
        )
    })
}

fn rows_offset(view: &Entity<View>, cx: &mut VisualTestContext) -> Pixels {
    view.read_with(cx, |v, _| {
        v.table.list().fixed_scroll_offset().unwrap_or_default()
    })
}

fn page_offset(view: &Entity<View>, cx: &mut VisualTestContext) -> Pixels {
    view.read_with(cx, |v, _| v.page.offset().y)
}

/// Scrolls by `(dx, dy)` over the rows: shift+wheel arrives as `dx`.
fn wheel(cx: &mut VisualTestContext, (dx, dy): (f32, f32)) {
    let table = cx.debug_bounds("t.side").expect("table drawn");
    cx.simulate_event(ScrollEvent {
        position: table.origin + point(px(40.), px(120.)),
        delta: ScrollDelta::Pixels(point(px(dx), px(dy))),
        ..Default::default()
    });
    cx.run_until_parked();
}

fn assert_header_visible(cx: &mut VisualTestContext, index: usize) {
    let header = cx.debug_bounds(HEADERS[index]).expect("header drawn");
    let table = cx.debug_bounds("t.side").expect("table drawn");
    assert!(
        header.left() >= table.left() - px(0.5) && header.right() <= table.right() + px(0.5),
        "header {index} {:?}..{:?} must be visible in {:?}..{:?}",
        header.left(),
        header.right(),
        table.left(),
        table.right()
    );
}

#[gpui::test]
fn a_horizontal_wheel_scrolls_only_the_table_sideways(cx: &mut TestAppContext) {
    let (view, cx) = open_table(cx);
    let (offset, max) = side(&view, cx);
    assert_eq!(offset, 0.0);
    assert!(max > 0.0, "the table is wider than its box");
    let page_wheels = view.read_with(cx, |v, _| v.page_wheels.clone());
    wheel(cx, (-60.0, 0.0));
    assert!(side(&view, cx).0 < 0.0, "the table scrolled sideways");
    assert_eq!(
        rows_offset(&view, cx),
        px(0.),
        "the rows did not scroll down"
    );
    assert_eq!(
        page_offset(&view, cx),
        px(0.),
        "the page did not scroll down"
    );
    assert_eq!(
        page_wheels.get(),
        0,
        "the page never saw the horizontal scroll"
    );
}

#[gpui::test]
fn a_horizontal_wheel_at_either_end_does_not_reach_the_rows_or_the_page(cx: &mut TestAppContext) {
    let (view, cx) = open_table(cx);
    let page_wheels = view.read_with(cx, |v, _| v.page_wheels.clone());
    wheel(cx, (60.0, 0.0));
    assert_eq!(side(&view, cx).0, 0.0, "nothing to the left of the start");
    wheel(cx, (-5000.0, 0.0));
    let end = side(&view, cx).0;
    assert!(end < 0.0, "the table reached its end");
    for _ in 0..3 {
        wheel(cx, (-60.0, 0.0));
    }
    assert_eq!(side(&view, cx).0, end, "the table stays at its end");
    assert_eq!(rows_offset(&view, cx), px(0.));
    assert_eq!(page_offset(&view, cx), px(0.));
    assert_eq!(page_wheels.get(), 0, "the page never saw it at either end");
}

#[gpui::test]
fn a_vertical_wheel_scrolls_the_rows_not_the_table_sideways(cx: &mut TestAppContext) {
    let (view, cx) = open_table(cx);
    wheel(cx, (0.0, -60.0));
    assert_eq!(
        side(&view, cx).0,
        0.0,
        "a vertical wheel leaves the table's offset"
    );
    assert!(rows_offset(&view, cx) < px(0.), "the rows scrolled down");
}

#[gpui::test]
fn tab_to_an_off_screen_header_scrolls_it_into_view(cx: &mut TestAppContext) {
    let (view, cx) = open_table(cx);
    keys(cx, "tab tab");
    assert_eq!(
        focused(&view, cx, |v| &v.focus).as_deref(),
        Some("t.sort.0")
    );
    assert_header_visible(cx, 0);
    for index in 1..7 {
        keys(cx, "tab");
        assert_eq!(
            focused(&view, cx, |v| &v.focus).as_deref(),
            Some(format!("t.sort.{index}").as_str())
        );
        assert_header_visible(cx, index);
    }
    assert!(
        side(&view, cx).0 < 0.0,
        "the table scrolled to the last header"
    );
    // Shift+Tab back to the first header scrolls back to the start.
    keys(
        cx,
        "shift-tab shift-tab shift-tab shift-tab shift-tab shift-tab",
    );
    assert_eq!(
        focused(&view, cx, |v| &v.focus).as_deref(),
        Some("t.sort.0")
    );
    assert_header_visible(cx, 0);
    assert_eq!(side(&view, cx).0, 0.0);
}

#[gpui::test]
fn a_repaint_keeps_the_user_s_sideways_offset(cx: &mut TestAppContext) {
    let (view, cx) = open_table(cx);
    keys(cx, "tab tab");
    wheel(cx, (-120.0, 0.0));
    let scrolled = side(&view, cx).0;
    assert!(scrolled < 0.0);
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    assert_eq!(
        side(&view, cx).0,
        scrolled,
        "a repaint does not snap back to the header"
    );
}

#[gpui::test]
fn the_last_header_is_revealed_when_the_fixed_columns_exceed_the_min_width(
    cx: &mut TestAppContext,
) {
    // A min width under the fixed columns' 900 px (a small UI scale): they overflow it.
    let (view, cx) = open_table_at(cx, 700.0);
    keys(cx, "tab tab tab tab tab tab tab tab");
    assert_eq!(
        focused(&view, cx, |v| &v.focus).as_deref(),
        Some("t.sort.6")
    );
    assert_header_visible(cx, 6);
}

#[gpui::test]
fn shrinking_the_box_keeps_the_focused_header_in_view(cx: &mut TestAppContext) {
    let (view, cx) = open_table(cx);
    view.update(cx, |view, cx| {
        view.box_width = 600.0;
        cx.notify();
    });
    cx.run_until_parked();
    keys(cx, "tab tab tab tab tab tab tab tab");
    assert_eq!(
        focused(&view, cx, |v| &v.focus).as_deref(),
        Some("t.sort.6")
    );
    assert_header_visible(cx, 6);
    // One render with the narrower box (as a window resize): the reveal must not use the
    // box's old width.
    view.update(cx, |view, cx| {
        view.box_width = BOX_WIDTH;
        cx.notify();
    });
    cx.run_until_parked();
    assert_header_visible(cx, 6);
}

//! [`VirtualTable`]: sortable columns and a sticky header over a culled [`VirtualList`].

use std::cell::RefCell;
use std::cmp::Ordering;
use std::rc::Rc;

use gpui::{
    div, prelude::FluentBuilder as _, AnyElement, App, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
};

use super::list::{Layout, VirtualList, VirtualListState};
use super::side::TableSide;
use super::sort::{self, SortDirection, SortState};
use crate::focus::{A11y, FocusId, FocusLayer, Focusable, Role, Zone};
use crate::theme::styles::{text, TextRole};
use crate::theme::{ColorToken, Theme};

type CellFn<T> = Rc<dyn Fn(&T) -> SharedString>;
type CompareFn<T> = Rc<dyn Fn(&T, &T) -> Ordering>;

/// How wide a column is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ColumnWidth {
    Fixed(Pixels),
    /// Shares the width left over by fixed columns.
    Fill,
}

/// One table column: a title, the text of each cell, and optionally how rows compare.
pub struct Column<T> {
    title: SharedString,
    width: ColumnWidth,
    cell: CellFn<T>,
    compare: Option<CompareFn<T>>,
    /// The view sorts the rows itself (see [`VirtualTable::on_sort`]).
    external_sort: bool,
}

impl<T> Clone for Column<T> {
    fn clone(&self) -> Self {
        Self {
            title: self.title.clone(),
            width: self.width,
            cell: self.cell.clone(),
            compare: self.compare.clone(),
            external_sort: self.external_sort,
        }
    }
}

impl<T: 'static> Column<T> {
    /// A fill-width column that is not sortable.
    pub fn new(
        title: impl Into<SharedString>,
        cell: impl Fn(&T) -> SharedString + 'static,
    ) -> Self {
        Self {
            title: title.into(),
            width: ColumnWidth::Fill,
            cell: Rc::new(cell),
            compare: None,
            external_sort: false,
        }
    }

    pub fn width(mut self, width: ColumnWidth) -> Self {
        self.width = width;
        self
    }

    /// Makes the column sortable with `compare`.
    pub fn sortable_by(mut self, compare: impl Fn(&T, &T) -> Ordering + 'static) -> Self {
        self.compare = Some(Rc::new(compare));
        self
    }

    /// Makes the column sortable by its cell text.
    pub fn sortable(self) -> Self {
        let cell = self.cell.clone();
        self.sortable_by(move |a, b| cell(a).cmp(&cell(b)))
    }

    /// Makes the header a sort button while the view orders the rows itself: activating
    /// it runs [`VirtualTable::on_sort`], and [`VirtualTableState::show_sort`] sets its
    /// arrow. The table keeps the rows in the order given.
    pub fn sortable_externally(mut self) -> Self {
        self.external_sort = true;
        self
    }

    pub fn is_sortable(&self) -> bool {
        self.compare.is_some() || self.external_sort
    }
}

struct TableInner<T> {
    columns: Rc<[Column<T>]>,
    rows: Rc<[T]>,
    /// Source row of each displayed row.
    order: Rc<[usize]>,
    sort: Option<SortState>,
}

/// Source row indices in display order. Runs the user's comparator, so it is called with no
/// borrow of the table state held.
fn sorted_order<T>(columns: &[Column<T>], rows: &[T], sort: Option<SortState>) -> Rc<[usize]> {
    let compare = sort.and_then(|s| {
        columns
            .get(s.column)
            .and_then(|c| c.compare.clone())
            .map(|cmp| (s, cmp))
    });
    let order: Vec<usize> = match compare {
        Some((s, cmp)) => sort::order(rows, s.direction, |a, b| cmp(a, b)),
        None => (0..rows.len()).collect(),
    };
    order.into()
}

/// The rows, columns and sort of one [`VirtualTable`], kept by the view. Cloning shares it.
pub struct VirtualTableState<T> {
    inner: Rc<RefCell<TableInner<T>>>,
    list: VirtualListState,
    /// The sideways scroll of a table given [`VirtualTable::min_width`].
    side: TableSide,
}

impl<T> Clone for VirtualTableState<T> {
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
            list: self.list.clone(),
            side: self.side.clone(),
        }
    }
}

impl<T: 'static> VirtualTableState<T> {
    pub fn new(columns: Vec<Column<T>>, rows: Vec<T>, row_height: Pixels) -> Self {
        let count = rows.len();
        let columns: Rc<[Column<T>]> = columns.into();
        let rows: Rc<[T]> = rows.into();
        let order = sorted_order(&columns, &rows, None);
        let inner = TableInner {
            columns,
            rows,
            order,
            sort: None,
        };
        Self {
            inner: Rc::new(RefCell::new(inner)),
            list: VirtualListState::new(Layout::Rows { height: row_height }, count),
            side: TableSide::default(),
        }
    }

    /// Replaces the rows, keeping the sort.
    pub fn set_rows(&self, rows: Vec<T>) {
        let count = rows.len();
        let rows: Rc<[T]> = rows.into();
        let (columns, sort) = {
            let inner = self.inner.borrow();
            (inner.columns.clone(), inner.sort)
        };
        let order = sorted_order(&columns, &rows, sort);
        {
            let mut inner = self.inner.borrow_mut();
            inner.rows = rows;
            inner.order = order;
        }
        self.list.set_count(count);
    }

    pub fn sort(&self) -> Option<SortState> {
        self.inner.borrow().sort
    }

    /// Sorts by `column` (see [`sort::toggle`]). The cursor stays on the same row. Does nothing
    /// for a column that is not sortable.
    pub fn toggle_sort(&self, column: usize) {
        let (columns, rows, old_order, sort) = {
            let inner = self.inner.borrow();
            (
                inner.columns.clone(),
                inner.rows.clone(),
                inner.order.clone(),
                inner.sort,
            )
        };
        if !columns.get(column).is_some_and(Column::is_sortable) {
            return;
        }
        let focused_row = self.list.cursor().and_then(|c| old_order.get(c).copied());
        let sort = Some(sort::toggle(sort, column));
        let order = sorted_order(&columns, &rows, sort);
        let cursor = focused_row.and_then(|row| order.iter().position(|&r| r == row));
        {
            let mut inner = self.inner.borrow_mut();
            inner.sort = sort;
            inner.order = order;
        }
        if cursor.is_some() {
            self.list.set_cursor(cursor);
        }
    }

    /// Shows `sort` as the header arrow without reordering: for a view that passes rows
    /// already sorted by [`Column::sortable_externally`] columns.
    pub fn show_sort(&self, sort: Option<SortState>) {
        self.inner.borrow_mut().sort = sort;
    }

    /// Source row indices in display order.
    pub fn order(&self) -> Rc<[usize]> {
        self.inner.borrow().order.clone()
    }

    /// The source row under the cursor.
    pub fn focused_row(&self) -> Option<usize> {
        let cursor = self.list.cursor()?;
        self.inner.borrow().order.get(cursor).copied()
    }

    /// The list under the header (cursor, visible range, scrolling).
    pub fn list(&self) -> &VirtualListState {
        &self.list
    }

    /// The sideways scroll of a table given [`VirtualTable::min_width`] (its offset and
    /// extent).
    pub fn side_scroll(&self) -> &gpui::ScrollHandle {
        self.side.handle()
    }
}

type RowFn = Rc<dyn Fn(usize, &mut Window, &mut App)>;
type SortFn = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// A table with a sticky header: the header sits outside the scrolled rows, so it stays put.
/// Sortable column headers are buttons; activating one sorts by that column, then flips the
/// direction. The rows are a [`VirtualList`]: one focus stop with a row cursor.
///
/// Header `i` has focus id and debug selector `<id>.sort.<i>` when sortable.
pub struct VirtualTable<T> {
    id: FocusId,
    label: SharedString,
    zone: Zone,
    state: VirtualTableState<T>,
    on_activate: Option<RowFn>,
    on_sort: Option<SortFn>,
    min_width: Option<Pixels>,
}

impl<T: 'static> VirtualTable<T> {
    pub fn new(
        id: impl Into<FocusId>,
        label: impl Into<SharedString>,
        state: &VirtualTableState<T>,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            zone: Zone::Content,
            state: state.clone(),
            on_activate: None,
            on_sort: None,
            min_width: None,
        }
    }

    pub fn zone(mut self, zone: Zone) -> Self {
        self.zone = zone;
        self
    }

    /// Runs with the source row index on Enter, Space or a click on a row.
    pub fn on_activate(mut self, f: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_activate = Some(Rc::new(f));
        self
    }

    /// Runs with the column index when a sortable header is activated, in place of the
    /// table's own sort: the view reorders the rows and calls
    /// [`VirtualTableState::show_sort`].
    pub fn on_sort(mut self, f: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_sort = Some(Rc::new(f));
        self
    }

    /// Keeps the table at least `width` wide: in a narrower box, header and rows scroll
    /// sideways together. A horizontal scroll over the table then moves only the table (never
    /// its rows or the page around it), and a header the keyboard or D-pad moves to is scrolled
    /// into view. The box has debug selector `<id>.side`.
    pub fn min_width(mut self, width: Pixels) -> Self {
        self.min_width = Some(width);
        self
    }

    pub fn build(self, focus: &mut FocusLayer, window: &mut Window, cx: &mut App) -> AnyElement {
        let theme = cx.try_global::<Theme>().cloned().unwrap_or_default();
        let (columns, sort_state) = {
            let inner = self.state.inner.borrow();
            (inner.columns.clone(), inner.sort)
        };
        let caption = text(&theme, TextRole::Caption);
        let body_text = text(&theme, TextRole::Body);
        let border = theme.color(ColorToken::BorderMuted);
        let cell_padding = theme.spacing(8.0);

        let mut focused_header = None;
        let mut header = div()
            .flex()
            .flex_none()
            .w_full()
            .border_b_1()
            .border_color(border)
            .id(gpui::ElementId::Name(
                format!("{}.header", self.id.as_str()).into(),
            ))
            .role(gpui::Role::Row);
        for (index, column) in columns.iter().enumerate() {
            let arrow = match sort_state {
                Some(s) if s.column == index => match s.direction {
                    SortDirection::Ascending => " ▲",
                    SortDirection::Descending => " ▼",
                },
                _ => "",
            };
            let title = format!("{}{arrow}", column.title);
            let cell = caption
                .apply(div().w_full())
                .px(cell_padding)
                .py(theme.spacing(6.0))
                .child(title.clone());
            let cell = if column.is_sortable() {
                let state = self.state.clone();
                let on_sort = self.on_sort.clone();
                let id = format!("{}.sort.{index}", self.id.as_str());
                if focus
                    .handle(&FocusId::from(id.clone()), cx)
                    .is_focused(window)
                {
                    focused_header = Some(index);
                }
                let cell = cell.debug_selector(|| id.clone());
                Focusable::new(
                    id,
                    self.zone,
                    A11y::new(Role::Button, format!("Sort by {}", column.title)),
                    cell,
                )
                .on_activate(move |window, cx| {
                    match &on_sort {
                        Some(on_sort) => on_sort(index, window, cx),
                        None => state.toggle_sort(index),
                    }
                    window.refresh();
                })
                .build(focus, window, cx)
            } else {
                cell.into_any_element()
            };
            header = header.child(sized(div(), column.width).child(cell));
        }

        let state = self.state.clone();
        let rows = {
            let columns = columns.clone();
            move |ctx: super::ItemContext, _: &mut Window, _: &mut App| {
                // Cell callbacks run with no borrow of the table state held.
                let (rows, order) = {
                    let inner = state.inner.borrow();
                    (inner.rows.clone(), inner.order.clone())
                };
                let mut row = div()
                    .flex()
                    .size_full()
                    .items_center()
                    .id(gpui::ElementId::NamedInteger(
                        "crosshook-table-row".into(),
                        ctx.index as u64,
                    ))
                    .role(gpui::Role::Row)
                    .when(ctx.cursor, |el| el.bg(theme.color(ColorToken::AccentSoft)));
                if let Some(source) = order.get(ctx.index).copied() {
                    let data = &rows[source];
                    for column in columns.iter() {
                        row = row.child(
                            body_text
                                .apply(sized(div(), column.width))
                                .px(cell_padding)
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .child((column.cell)(data)),
                        );
                    }
                }
                row.into_any_element()
            }
        };
        let mut list = VirtualList::new(
            format!("{}.rows", self.id.as_str()),
            self.label.clone(),
            &self.state.list,
            rows,
        )
        .zone(self.zone);
        if let Some(f) = self.on_activate {
            let state = self.state.clone();
            list = list.on_activate(move |index, window, cx| {
                let source = state.inner.borrow().order.get(index).copied();
                if let Some(source) = source {
                    f(source, window, cx);
                }
            });
        }
        let body = list.build(focus, window, cx);
        let table = div()
            .id(gpui::ElementId::Name(
                format!("{}.table", self.id.as_str()).into(),
            ))
            .role(gpui::Role::Table)
            .aria_label(self.label)
            .flex()
            .flex_col()
            .size_full()
            .child(header)
            .child(div().flex_1().min_h_0().child(body));
        let Some(min_width) = self.min_width else {
            return table.into_any_element();
        };
        let side = &self.state.side;
        let widths: Vec<ColumnWidth> = columns.iter().map(|column| column.width).collect();
        // Fixed columns never shrink: a smaller min width (a small UI scale) would let them
        // overflow a box gpui cannot scroll past.
        let min_width = min_width.max(gpui::px(super::side::fixed_width(&widths)));
        side.follow(focused_header, &widths, min_width);
        let id = format!("{}.side", self.id.as_str());
        side.scroll
            .install(div().id(gpui::ElementId::Name(id.clone().into())))
            .debug_selector(|| id)
            .size_full()
            .child(div().w_full().min_w(min_width).h_full().child(table))
            .child(side.probe())
            .into_any_element()
    }
}

fn sized(el: gpui::Div, width: ColumnWidth) -> gpui::Div {
    match width {
        ColumnWidth::Fixed(w) => el.w(w).flex_none(),
        ColumnWidth::Fill => el.flex_1().min_w_0(),
    }
}

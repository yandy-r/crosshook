//! The toolkit-free cursor and layout math behind [`super::VirtualList`]: which item a key moves
//! the cursor to (also into rows that were never built), grid columns, and the item range a row
//! range covers.

use std::ops::Range;

/// A cursor move inside a list or grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Left: the previous item in a grid row.
    Prev,
    /// Right: the next item in a grid row.
    Next,
    Up,
    Down,
    PageUp,
    PageDown,
    /// Home: the first item.
    First,
    /// End: the last item.
    Last,
}

/// Where `step` moves a cursor at `cursor` in `count` items laid out in `columns` columns
/// (1 for a plain list). `page_rows` is how many rows one page moves.
///
/// Returns `None` when the move leaves the list (Up on the first row, Left at a row start, Left or
/// Right in a plain list): the caller hands the key to the focus layer, so focus moves on to the
/// next control.
pub fn step(
    cursor: usize,
    count: usize,
    columns: usize,
    page_rows: usize,
    step: Step,
) -> Option<usize> {
    if count == 0 {
        return None;
    }
    let columns = columns.max(1);
    let cursor = cursor.min(count - 1);
    let last = count - 1;
    let page = page_rows.max(1) * columns;
    match step {
        Step::Prev => (columns > 1 && !cursor.is_multiple_of(columns)).then(|| cursor - 1),
        Step::Next => {
            (columns > 1 && cursor % columns != columns - 1 && cursor < last).then(|| cursor + 1)
        }
        Step::Up => cursor.checked_sub(columns),
        Step::Down => {
            let row = cursor / columns;
            let last_row = last / columns;
            // Down from the row above a short last row lands on that row's last item.
            (row < last_row).then(|| (cursor + columns).min(last))
        }
        Step::PageUp => Some(cursor.saturating_sub(page)),
        Step::PageDown => Some((cursor + page).min(last)),
        Step::First => Some(0),
        Step::Last => Some(last),
    }
}

/// How many grid columns of at least `min_cell` fit in `width`, with `gap` between cells.
/// Always at least one.
pub fn grid_columns(width: f32, min_cell: f32, gap: f32) -> usize {
    if !(width.is_finite() && min_cell > 0.0) {
        return 1;
    }
    let gap = gap.max(0.0);
    (((width + gap) / (min_cell + gap)).floor() as usize).max(1)
}

/// Rows needed for `count` items in `columns` columns.
pub fn row_count(count: usize, columns: usize) -> usize {
    count.div_ceil(columns.max(1))
}

/// The items that rows `rows` cover, clamped to `count`.
pub fn items_in_rows(rows: Range<usize>, columns: usize, count: usize) -> Range<usize> {
    let columns = columns.max(1);
    let start = (rows.start * columns).min(count);
    let end = (rows.end.saturating_mul(columns)).min(count);
    start..end.max(start)
}

/// The cursor after `removed` items were taken off the front: it follows its item, or becomes
/// `None` when that item was removed.
pub fn shift_front(cursor: Option<usize>, removed: usize) -> Option<usize> {
    cursor.and_then(|c| c.checked_sub(removed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_moves_by_one_and_hands_off_at_the_edges() {
        assert_eq!(step(0, 10, 1, 5, Step::Down), Some(1));
        assert_eq!(
            step(0, 10, 1, 5, Step::Up),
            None,
            "Up on the first row leaves"
        );
        assert_eq!(
            step(9, 10, 1, 5, Step::Down),
            None,
            "Down on the last row leaves"
        );
        assert_eq!(
            step(4, 10, 1, 5, Step::Prev),
            None,
            "Left leaves a plain list"
        );
        assert_eq!(
            step(4, 10, 1, 5, Step::Next),
            None,
            "Right leaves a plain list"
        );
    }

    #[test]
    fn pages_and_ends_clamp() {
        assert_eq!(step(2, 100, 1, 10, Step::PageDown), Some(12));
        assert_eq!(step(95, 100, 1, 10, Step::PageDown), Some(99));
        assert_eq!(step(5, 100, 1, 10, Step::PageUp), Some(0));
        assert_eq!(step(50, 100, 1, 10, Step::First), Some(0));
        assert_eq!(step(50, 100, 1, 10, Step::Last), Some(99));
        assert_eq!(
            step(3, 0, 1, 10, Step::Last),
            None,
            "an empty list has no cursor"
        );
    }

    #[test]
    fn grid_moves_by_row_and_within_rows() {
        // 12 items in 5 columns: rows [0..5) [5..10) [10..12).
        assert_eq!(step(2, 12, 5, 2, Step::Down), Some(7));
        assert_eq!(
            step(8, 12, 5, 2, Step::Down),
            Some(11),
            "Down onto a short last row lands on its last item"
        );
        assert_eq!(step(11, 12, 5, 2, Step::Down), None);
        assert_eq!(step(7, 12, 5, 2, Step::Up), Some(2));
        assert_eq!(
            step(5, 12, 5, 2, Step::Prev),
            None,
            "Left at a row start leaves"
        );
        assert_eq!(step(6, 12, 5, 2, Step::Prev), Some(5));
        assert_eq!(
            step(9, 12, 5, 2, Step::Next),
            None,
            "Right at a row end leaves"
        );
        assert_eq!(
            step(11, 12, 5, 2, Step::Next),
            None,
            "Right on the last item leaves"
        );
        assert_eq!(step(1, 12, 5, 2, Step::PageDown), Some(11));
    }

    #[test]
    fn grid_columns_fit_the_width() {
        assert_eq!(grid_columns(1000.0, 200.0, 0.0), 5);
        assert_eq!(grid_columns(1000.0, 200.0, 16.0), 4);
        assert_eq!(grid_columns(100.0, 200.0, 16.0), 1, "never fewer than one");
        assert_eq!(grid_columns(f32::NAN, 200.0, 16.0), 1);
        assert_eq!(grid_columns(1000.0, 0.0, 16.0), 1);
    }

    #[test]
    fn row_ranges_map_to_item_ranges() {
        assert_eq!(row_count(12, 5), 3);
        assert_eq!(row_count(0, 5), 0);
        assert_eq!(items_in_rows(1..3, 5, 12), 5..12);
        assert_eq!(items_in_rows(0..1, 5, 3), 0..3);
        assert_eq!(items_in_rows(4..6, 5, 12), 12..12);
    }

    #[test]
    fn shifting_the_front_keeps_the_cursor_on_its_item() {
        assert_eq!(shift_front(Some(10), 3), Some(7));
        assert_eq!(shift_front(Some(2), 3), None);
        assert_eq!(shift_front(None, 3), None);
    }
}

//! The toolkit-free sort model behind [`super::VirtualTable`]: which column sorts, in which
//! direction, and the row order that gives.

use std::cmp::Ordering;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortDirection {
    Ascending,
    Descending,
}

impl SortDirection {
    pub fn flipped(self) -> Self {
        match self {
            SortDirection::Ascending => SortDirection::Descending,
            SortDirection::Descending => SortDirection::Ascending,
        }
    }
}

/// The column a table is sorted by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SortState {
    pub column: usize,
    pub direction: SortDirection,
}

/// The sort after a click on `column`'s header: a new column sorts ascending, the same column
/// flips direction.
pub fn toggle(current: Option<SortState>, column: usize) -> SortState {
    match current {
        Some(sort) if sort.column == column => SortState {
            column,
            direction: sort.direction.flipped(),
        },
        _ => SortState {
            column,
            direction: SortDirection::Ascending,
        },
    }
}

/// Row indices of `rows` in sorted order. The sort is stable, so equal rows keep their source
/// order in both directions.
pub fn order<T>(
    rows: &[T],
    direction: SortDirection,
    compare: impl Fn(&T, &T) -> Ordering,
) -> Vec<usize> {
    let mut order: Vec<usize> = (0..rows.len()).collect();
    order.sort_by(|&a, &b| {
        let ord = compare(&rows[a], &rows[b]);
        match direction {
            SortDirection::Ascending => ord,
            SortDirection::Descending => ord.reverse(),
        }
    });
    order
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_header_click_sorts_ascending_then_flips() {
        let first = toggle(None, 2);
        assert_eq!(first.direction, SortDirection::Ascending);
        let second = toggle(Some(first), 2);
        assert_eq!(second.direction, SortDirection::Descending);
        let third = toggle(Some(second), 2);
        assert_eq!(third.direction, SortDirection::Ascending);
        let other = toggle(Some(second), 0);
        assert_eq!(
            other,
            SortState {
                column: 0,
                direction: SortDirection::Ascending
            }
        );
    }

    #[test]
    fn order_is_stable_in_both_directions() {
        let rows = [("b", 1), ("a", 2), ("b", 3), ("a", 4)];
        let by_name = |x: &(&str, i32), y: &(&str, i32)| x.0.cmp(y.0);
        assert_eq!(
            order(&rows, SortDirection::Ascending, by_name),
            [1, 3, 0, 2]
        );
        assert_eq!(
            order(&rows, SortDirection::Descending, by_name),
            [0, 2, 1, 3],
            "equal rows keep source order when descending too"
        );
    }
}

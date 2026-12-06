//! The sideways scroll of a [`VirtualTable`](super::VirtualTable) given a
//! [`min_width`](super::VirtualTable::min_width): the shared [`SideScroll`] box plus revealing
//! the header column the keyboard or D-pad moves to.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{canvas, point, px, App, IntoElement, Pixels, ScrollHandle, Styled as _, Window};

use super::table::ColumnWidth;
use crate::side_scroll::SideScroll;

/// The inputs of a reveal: a change in any of them reveals the focused header again.
#[derive(Clone, Copy, PartialEq)]
struct RevealKey {
    header: Option<usize>,
    viewport: Pixels,
    content: Pixels,
}

/// A table's sideways scroll box. Cloning shares it.
#[derive(Clone, Default)]
pub(super) struct TableSide {
    pub(super) scroll: SideScroll,
    /// What the last frame revealed for.
    revealed: Rc<Cell<Option<RevealKey>>>,
}

impl TableSide {
    pub(super) fn handle(&self) -> &ScrollHandle {
        self.scroll.handle()
    }

    /// An invisible element for the box that, once the box is laid out, asks for one more frame
    /// when its width differs from what [`TableSide::follow`] revealed for (a window resize),
    /// so the reveal runs again with the new width.
    pub(super) fn probe(&self) -> impl IntoElement {
        let side = self.clone();
        canvas(
            move |_, window: &mut Window, cx: &mut App| {
                let width = side.handle().bounds().size.width;
                let revealed = side.revealed.get().map(|key| key.viewport);
                if width > Pixels::ZERO && revealed.is_some_and(|seen| seen != width) {
                    // `refresh` is a no-op during prepaint; ask for the next frame.
                    window.defer(cx, |window, _| window.refresh());
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_0()
    }

    /// Scrolls the focused `header` column into view when it, the box's width or the table's
    /// width changed since the last frame. A frame where none changed leaves the offset alone,
    /// so a scroll the user made sticks. Runs before layout, so the new offset applies to this
    /// frame; the box's width is the last frame's (none yet on the first, which then waits).
    pub(super) fn follow(&self, header: Option<usize>, widths: &[ColumnWidth], min_width: Pixels) {
        let viewport = self.handle().bounds().size.width;
        if viewport <= Pixels::ZERO {
            self.scroll.settle();
            return;
        }
        let content = viewport.max(min_width);
        let key = RevealKey {
            header,
            viewport,
            content,
        };
        let changed = self.revealed.replace(Some(key)) != Some(key);
        if let (true, Some(index)) = (changed, header) {
            let offset = self.handle().offset();
            let span = column_span(widths, f32::from(content), index);
            let x = reveal_offset(
                span,
                f32::from(viewport),
                f32::from(offset.x),
                f32::from(content),
            );
            if px(x) != offset.x {
                self.handle().set_offset(point(px(x), offset.y));
            }
        }
        self.scroll.settle();
    }
}

/// Left and right edge of column `index` in a row `content` wide: fixed columns keep their
/// width and fill columns share what is left.
pub(super) fn column_span(widths: &[ColumnWidth], content: f32, index: usize) -> (f32, f32) {
    let fixed = fixed_width(widths);
    let fills = widths
        .iter()
        .filter(|width| **width == ColumnWidth::Fill)
        .count();
    let fill = if fills == 0 {
        0.0
    } else {
        ((content - fixed) / fills as f32).max(0.0)
    };
    let width = |w: &ColumnWidth| match w {
        ColumnWidth::Fixed(w) => f32::from(*w),
        ColumnWidth::Fill => fill,
    };
    let left: f32 = widths.iter().take(index).map(width).sum();
    let right = left + widths.get(index).map_or(0.0, width);
    (left, right)
}

/// The total width of the fixed columns.
pub(super) fn fixed_width(widths: &[ColumnWidth]) -> f32 {
    widths
        .iter()
        .map(|width| match width {
            ColumnWidth::Fixed(w) => f32::from(*w),
            ColumnWidth::Fill => 0.0,
        })
        .sum()
}

/// The offset (zero or negative) that shows `span` in a box `viewport` wide over a row
/// `content` wide, moving as little as possible from `offset`. A span wider than the box shows
/// its left edge.
pub(super) fn reveal_offset(
    (left, right): (f32, f32),
    viewport: f32,
    offset: f32,
    content: f32,
) -> f32 {
    let min = -(content - viewport).max(0.0);
    let visible_left = -offset;
    let target = if left < visible_left || right - left > viewport {
        -left
    } else if right > visible_left + viewport {
        viewport - right
    } else {
        offset
    };
    target.clamp(min, 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn widths() -> Vec<ColumnWidth> {
        vec![
            ColumnWidth::Fixed(px(100.)),
            ColumnWidth::Fill,
            ColumnWidth::Fixed(px(200.)),
            ColumnWidth::Fixed(px(150.)),
        ]
    }

    #[test]
    fn fill_columns_share_what_the_fixed_ones_leave() {
        assert_eq!(column_span(&widths(), 1000.0, 0), (0.0, 100.0));
        assert_eq!(column_span(&widths(), 1000.0, 1), (100.0, 650.0));
        assert_eq!(column_span(&widths(), 1000.0, 3), (850.0, 1000.0));
        let two_fills = [
            ColumnWidth::Fill,
            ColumnWidth::Fixed(px(100.)),
            ColumnWidth::Fill,
        ];
        assert_eq!(column_span(&two_fills, 500.0, 2), (300.0, 500.0));
    }

    #[test]
    fn a_fill_column_never_goes_negative() {
        assert_eq!(column_span(&widths(), 300.0, 2), (100.0, 300.0));
    }

    #[test]
    fn a_visible_column_does_not_move_the_box() {
        assert_eq!(reveal_offset((100.0, 300.0), 400.0, 0.0, 1000.0), 0.0);
        assert_eq!(reveal_offset((500.0, 600.0), 400.0, -300.0, 1000.0), -300.0);
    }

    #[test]
    fn a_column_off_to_the_right_is_brought_to_the_right_edge() {
        assert_eq!(reveal_offset((850.0, 1000.0), 400.0, 0.0, 1000.0), -600.0);
        assert_eq!(reveal_offset((500.0, 650.0), 400.0, 0.0, 1000.0), -250.0);
    }

    #[test]
    fn a_column_off_to_the_left_is_brought_to_the_left_edge() {
        assert_eq!(reveal_offset((100.0, 200.0), 400.0, -500.0, 1000.0), -100.0);
        assert_eq!(reveal_offset((0.0, 100.0), 400.0, -600.0, 1000.0), 0.0);
    }

    #[test]
    fn a_column_wider_than_the_box_shows_its_left_edge() {
        assert_eq!(reveal_offset((100.0, 650.0), 400.0, 0.0, 1000.0), -100.0);
    }

    #[test]
    fn the_offset_stays_within_the_row() {
        assert_eq!(reveal_offset((900.0, 1000.0), 400.0, 0.0, 950.0), -550.0);
        assert_eq!(reveal_offset((0.0, 100.0), 1200.0, 0.0, 1000.0), 0.0);
    }
}

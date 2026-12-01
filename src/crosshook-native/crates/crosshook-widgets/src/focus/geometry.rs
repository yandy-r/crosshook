//! Toolkit-free geometry for spatial (arrow / D-pad) navigation.
//!
//! Rectangles are window coordinates in logical pixels, as the gpui layer reads them from each
//! focusable's prepaint bounds. Nothing here knows about gpui.

/// An arrow-key or D-pad direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Dir {
    Up,
    Down,
    Left,
    Right,
}

/// An axis-aligned rectangle in window coordinates (logical pixels).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn center(&self) -> (f32, f32) {
        (self.x + self.width / 2.0, self.y + self.height / 2.0)
    }

    pub fn right(&self) -> f32 {
        self.x + self.width
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.height
    }

    /// The smallest rectangle containing both.
    pub fn union(&self, other: &Rect) -> Rect {
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        Rect::new(
            x,
            y,
            self.right().max(other.right()) - x,
            self.bottom().max(other.bottom()) - y,
        )
    }
}

/// Weight of the offset across the pressed direction, against the distance along it. With 2, a
/// target in the same row or column beats a closer one that is off to the side.
pub const ORTHOGONAL_WEIGHT: f32 = 2.0;

/// Weight of the centre offset across the pressed direction for a candidate whose span overlaps
/// the current control's across it: it only orders such in-line candidates.
pub const CENTRE_TIEBREAK: f32 = 0.25;

/// Whether the intervals `a0..a1` and `b0..b1` overlap.
fn spans_overlap(a0: f32, a1: f32, b0: f32, b1: f32) -> bool {
    a0 < b1 && b0 < a1
}

/// The score of moving from `from` to `to` in `dir` (lower is better), or `None` when `to` does not
/// lie in that direction.
///
/// The score is the distance between centres along `dir`, plus the offset between centres across
/// it times [`ORTHOGONAL_WEIGHT`], or only times [`CENTRE_TIEBREAK`] when the two spans overlap
/// across `dir`. The overlap rule keeps a full-width field "straight below" a small button above
/// it, whose centres are far apart. A candidate counts as "in that direction" when its centre is more than 1 px
/// further along `dir` and it does not overlap `from` by more than half of `from`'s smaller side
/// (so a wide neighbour that starts slightly to the left still counts as "below").
pub fn score(from: Rect, to: Rect, dir: Dir) -> Option<f32> {
    let (ax, ay) = from.center();
    let (bx, by) = to.center();
    let (along, across) = match dir {
        Dir::Right => (bx - ax, by - ay),
        Dir::Left => (ax - bx, by - ay),
        Dir::Down => (by - ay, bx - ax),
        Dir::Up => (ay - by, bx - ax),
    };
    let edge_gap = match dir {
        Dir::Right => to.x - from.right(),
        Dir::Left => from.x - to.right(),
        Dir::Down => to.y - from.bottom(),
        Dir::Up => from.y - to.bottom(),
    };
    if along <= 1.0 || edge_gap < -from.width.min(from.height) / 2.0 {
        return None;
    }
    let in_line = match dir {
        Dir::Left | Dir::Right => spans_overlap(from.y, from.bottom(), to.y, to.bottom()),
        Dir::Up | Dir::Down => spans_overlap(from.x, from.right(), to.x, to.right()),
    };
    let weight = if in_line {
        CENTRE_TIEBREAK
    } else {
        ORTHOGONAL_WEIGHT
    };
    Some(along + across.abs() * weight)
}

/// Whether `other` lies wholly past `from`'s edge in `dir` (1 px tolerance), for zone hand-off:
/// the sidebar lies left of the content, nothing lies below a full-height content column.
pub fn lies_beyond(from: Rect, other: Rect, dir: Dir) -> bool {
    const TOLERANCE: f32 = 1.0;
    match dir {
        Dir::Left => other.right() <= from.x + TOLERANCE,
        Dir::Right => other.x >= from.right() - TOLERANCE,
        Dir::Up => other.bottom() <= from.y + TOLERANCE,
        Dir::Down => other.y >= from.bottom() - TOLERANCE,
    }
}

/// Whether `to` shares a row (for Left/Right) or a column (for Up/Down) with `from`: their spans
/// across `dir` overlap. Wrap-around only lands on such an item, so Left in a vertical list does
/// nothing instead of jumping to another row.
pub fn overlaps_across(from: Rect, to: Rect, dir: Dir) -> bool {
    match dir {
        Dir::Left | Dir::Right => to.y < from.bottom() && from.y < to.bottom(),
        Dir::Up | Dir::Down => to.x < from.right() && from.x < to.right(),
    }
}

/// `from` moved just past the far side of `bounds`, against `dir`, keeping its other coordinate.
///
/// Scoring from this virtual rectangle in `dir` picks the target nearest the opposite edge in
/// the same row or column: that is the wrap-around target when nothing lies in `dir`.
pub fn wrap_origin(from: Rect, bounds: Rect, dir: Dir) -> Rect {
    let mut origin = from;
    match dir {
        Dir::Down => origin.y = bounds.y - from.height - 2.0,
        Dir::Up => origin.y = bounds.bottom() + 2.0,
        Dir::Right => origin.x = bounds.x - from.width - 2.0,
        Dir::Left => origin.x = bounds.right() + 2.0,
    }
    origin
}

/// The change to a scroll offset that makes `target` fully visible in `viewport`, moving as little
/// as possible. A target larger than the viewport aligns its top or left edge, matching gpui's
/// `ScrollStrategy::FirstVisible` behavior.
pub(crate) fn reveal_delta(target: Rect, viewport: Rect) -> (f32, f32) {
    fn axis(target_start: f32, target_size: f32, view_start: f32, view_size: f32) -> f32 {
        if target_size > view_size || target_start < view_start {
            view_start - target_start
        } else if target_start + target_size > view_start + view_size {
            view_start + view_size - target_start - target_size
        } else {
            0.0
        }
    }

    (
        axis(target.x, target.width, viewport.x, viewport.width),
        axis(target.y, target.height, viewport.y, viewport.height),
    )
}

/// Whether `target` lies in the content addressed by a scroll handle. The handle's viewport and
/// the target are window coordinates; `offset` is the current (zero or negative) scroll offset and
/// `max_offset` is gpui's positive scrollable overflow.
pub(crate) fn contains_in_content(
    target: Rect,
    viewport: Rect,
    offset: (f32, f32),
    max_offset: (f32, f32),
) -> bool {
    const TOLERANCE: f32 = 1.0;

    if viewport.width <= 0.0 || viewport.height <= 0.0 {
        return false;
    }
    let x = target.x - viewport.x - offset.0;
    let y = target.y - viewport.y - offset.1;
    x >= -TOLERANCE
        && y >= -TOLERANCE
        && x + target.width <= viewport.width + max_offset.0 + TOLERANCE
        && y + target.height <= viewport.height + max_offset.1 + TOLERANCE
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(x: f32, y: f32) -> Rect {
        Rect::new(x, y, 100.0, 40.0)
    }

    #[test]
    fn score_is_primary_distance_plus_the_weighted_offset_across() {
        assert_eq!(score(r(0.0, 0.0), r(200.0, 0.0), Dir::Right), Some(200.0));
        // Spans overlap across (0..40 vs 30..70): the 30 px offset only breaks ties.
        assert_eq!(score(r(0.0, 0.0), r(200.0, 30.0), Dir::Right), Some(207.5));
        // No overlap (0..40 vs 100..140): the 100 px offset counts twice.
        assert_eq!(score(r(0.0, 0.0), r(200.0, 100.0), Dir::Right), Some(400.0));
        assert_eq!(score(r(0.0, 0.0), r(0.0, 100.0), Dir::Down), Some(100.0));
    }

    #[test]
    fn a_full_width_field_below_beats_a_small_control_further_down() {
        let tab = Rect::new(26.0, 26.0, 77.0, 37.5);
        let wide_field = Rect::new(26.0, 109.0, 1868.0, 48.0);
        let small_button = Rect::new(26.0, 445.0, 128.0, 44.0);
        let field = score(tab, wide_field, Dir::Down).unwrap();
        let button = score(tab, small_button, Dir::Down).unwrap();
        assert!(field < button, "{field} vs {button}");
    }

    #[test]
    fn candidates_behind_or_overlapping_are_not_in_that_direction() {
        assert_eq!(score(r(200.0, 0.0), r(0.0, 0.0), Dir::Right), None);
        assert_eq!(score(r(0.0, 0.0), r(0.0, 0.0), Dir::Down), None);
        // Overlaps by 30 px vertically: more than half of the 40 px height is not "below".
        assert_eq!(score(r(0.0, 0.0), r(0.0, 10.0), Dir::Down), None);
    }

    #[test]
    fn a_row_neighbour_beats_a_closer_diagonal_one() {
        let from = r(0.0, 0.0);
        let same_row = score(from, r(300.0, 0.0), Dir::Right).unwrap();
        let diagonal = score(from, r(150.0, 120.0), Dir::Right).unwrap();
        assert!(same_row < diagonal, "{same_row} vs {diagonal}");
    }

    #[test]
    fn wrap_origin_sits_beyond_the_opposite_edge() {
        let bounds = Rect::new(0.0, 100.0, 500.0, 300.0);
        let from = r(50.0, 300.0);
        let below = wrap_origin(from, bounds, Dir::Down);
        assert!(below.bottom() < bounds.y && below.x == from.x);
        let right = wrap_origin(from, bounds, Dir::Right);
        assert!(right.right() < bounds.x && right.y == from.y);
        assert!(wrap_origin(from, bounds, Dir::Up).y > bounds.bottom());
        assert!(wrap_origin(from, bounds, Dir::Left).x > bounds.right());
    }

    #[test]
    fn lies_beyond_needs_the_whole_rect_past_the_edge() {
        let content = Rect::new(200.0, 0.0, 400.0, 300.0);
        let sidebar = Rect::new(0.0, 0.0, 150.0, 300.0);
        assert!(lies_beyond(content, sidebar, Dir::Left));
        assert!(
            !lies_beyond(content, sidebar, Dir::Down),
            "beside, not below"
        );
        assert!(lies_beyond(sidebar, content, Dir::Right));
        assert!(
            lies_beyond(content, Rect::new(200.0, 300.0, 400.0, 50.0), Dir::Down),
            "touching edges count"
        );
        assert!(
            !lies_beyond(content, Rect::new(500.0, 0.0, 300.0, 300.0), Dir::Right),
            "overlapping is not beyond"
        );
    }

    #[test]
    fn overlaps_across_compares_the_span_across_the_direction() {
        let from = r(0.0, 0.0);
        assert!(
            overlaps_across(from, r(300.0, 20.0), Dir::Right),
            "same row"
        );
        assert!(
            !overlaps_across(from, r(300.0, 40.0), Dir::Left),
            "touching rows do not overlap"
        );
        assert!(
            overlaps_across(from, r(50.0, 300.0), Dir::Down),
            "same column"
        );
        assert!(!overlaps_across(from, r(100.0, 300.0), Dir::Up));
    }

    #[test]
    fn reveal_leaves_a_visible_rect_alone() {
        let viewport = Rect::new(10.0, 20.0, 200.0, 200.0);
        let visible = Rect::new(30.0, 60.0, 100.0, 40.0);
        assert_eq!(reveal_delta(visible, viewport), (0.0, 0.0));
    }

    #[test]
    fn reveal_uses_the_smallest_delta_on_both_axes() {
        let viewport = Rect::new(0.0, 0.0, 200.0, 200.0);
        assert_eq!(
            reveal_delta(Rect::new(-20.0, 220.0, 100.0, 40.0), viewport),
            (20.0, -60.0)
        );
        assert_eq!(
            reveal_delta(Rect::new(180.0, -30.0, 100.0, 40.0), viewport),
            (-80.0, 30.0)
        );
    }

    #[test]
    fn reveal_top_left_aligns_an_oversized_rect() {
        let viewport = Rect::new(10.0, 20.0, 200.0, 200.0);
        let oversized = Rect::new(80.0, 300.0, 300.0, 400.0);
        assert_eq!(reveal_delta(oversized, viewport), (-70.0, -280.0));
    }

    #[test]
    fn content_containment_uses_the_current_offset_and_overflow() {
        let viewport = Rect::new(0.0, 0.0, 200.0, 200.0);
        let first = Rect::new(0.0, -280.0, 100.0, 40.0);
        assert!(contains_in_content(
            first,
            viewport,
            (0.0, -280.0),
            (0.0, 280.0)
        ));
        assert!(contains_in_content(
            Rect::new(0.0, 440.0, 100.0, 40.0),
            viewport,
            (0.0, 0.0),
            (0.0, 280.0)
        ));
        assert!(!contains_in_content(
            Rect::new(0.0, 481.0, 100.0, 40.0),
            viewport,
            (0.0, 0.0),
            (0.0, 280.0)
        ));
        assert!(!contains_in_content(
            Rect::new(300.0, 0.0, 100.0, 40.0),
            viewport,
            (0.0, 0.0),
            (0.0, 280.0)
        ));
    }

    #[test]
    fn union_covers_both() {
        let u = r(0.0, 0.0).union(&r(200.0, 100.0));
        assert_eq!(u, Rect::new(0.0, 0.0, 300.0, 140.0));
    }
}

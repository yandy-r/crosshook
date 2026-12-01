//! Toolkit-free edge-collision placement for popovers, tooltips and menus.
//!
//! [`place`] positions a box of a given [`Size`] next to an [`AnchorTarget`] inside a viewport.
//! It tries the preferred [`Side`], flips to the opposite side when that overflows less, keeps the
//! box inside the viewport inset by a margin, and rounds the origin to whole pixels. Everything is
//! window coordinates in logical pixels ([`Rect`]); nothing here knows about gpui.
//!
//! A point anchor (a context-menu click, say) also flips its cross-axis alignment when that
//! overflows less, so a popover opened at the bottom-right corner lands above and to the left of
//! the point. A rectangle anchor keeps its alignment and is shifted back into view instead.

use crate::focus::geometry::Rect;

/// The default distance kept from the viewport edges, in logical pixels.
pub const MARGIN: f32 = 8.0;

/// The default distance between the anchor and the placed box, in logical pixels.
pub const GAP: f32 = 4.0;

/// The side of the anchor the box is placed on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// Above the anchor.
    Top,
    /// Below the anchor.
    Bottom,
    /// To the left of the anchor.
    Left,
    /// To the right of the anchor.
    Right,
}

impl Side {
    /// Every side.
    pub const ALL: [Side; 4] = [Side::Top, Side::Bottom, Side::Left, Side::Right];

    /// The side across the anchor.
    pub const fn opposite(self) -> Side {
        match self {
            Side::Top => Side::Bottom,
            Side::Bottom => Side::Top,
            Side::Left => Side::Right,
            Side::Right => Side::Left,
        }
    }
}

/// How the box lines up with the anchor along the edge it sits against.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    /// Flush with the anchor's left edge (Top/Bottom) or top edge (Left/Right).
    Start,
    /// Centred on the anchor.
    Center,
    /// Flush with the anchor's right edge (Top/Bottom) or bottom edge (Left/Right).
    End,
}

impl Align {
    /// Every alignment.
    pub const ALL: [Align; 3] = [Align::Start, Align::Center, Align::End];

    /// The mirrored alignment; `Center` has none and stays.
    const fn flipped(self) -> Align {
        match self {
            Align::Start => Align::End,
            Align::Center => Align::Center,
            Align::End => Align::Start,
        }
    }
}

/// The preferred side and alignment of a placed box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placement {
    pub side: Side,
    pub align: Align,
}

impl Placement {
    /// Below the anchor, flush with its start: the default for dropdowns and menus.
    pub const BELOW_START: Placement = Placement {
        side: Side::Bottom,
        align: Align::Start,
    };

    /// Above the anchor, centred: the default for tooltips.
    pub const ABOVE_CENTER: Placement = Placement {
        side: Side::Top,
        align: Align::Center,
    };
}

/// The size of the box to place, in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Size {
    pub width: f32,
    pub height: f32,
}

impl Size {
    pub const fn new(width: f32, height: f32) -> Self {
        Self { width, height }
    }
}

/// What the box is anchored to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AnchorTarget {
    /// A zero-size point, such as the position of a context-menu click.
    Point { x: f32, y: f32 },
    /// A widget's bounds.
    Rect(Rect),
}

impl AnchorTarget {
    fn bounds(self) -> Rect {
        match self {
            AnchorTarget::Point { x, y } => Rect::new(x, y, 0.0, 0.0),
            AnchorTarget::Rect(rect) => rect,
        }
    }

    fn is_point(self) -> bool {
        matches!(self, AnchorTarget::Point { .. })
    }
}

/// The outcome of [`place`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placed {
    /// Where the box goes, in window coordinates. Its size is the requested size, cut down to the
    /// viewport when that was larger.
    pub rect: Rect,
    /// The side of the anchor the box ended up on; differs from the preferred side after a flip.
    pub side: Side,
    /// Whether the requested size exceeded the viewport (inset by the margin) on either axis, so
    /// the box was cut down and pinned to the margin.
    pub clamped: bool,
}

/// Places a box of `size` next to `anchor` inside `viewport`.
///
/// 1. The box goes on the `preferred` side, `gap` away from the anchor, aligned as asked.
/// 2. When it overflows the viewport inset by `margin`, the opposite side is tried and kept if it
///    overflows less. A point anchor also tries the mirrored alignment.
/// 3. The box is shifted into the inset viewport on both axes.
/// 4. A box larger than the inset viewport on an axis is cut down to it and pinned to its start,
///    and [`Placed::clamped`] is set.
/// 5. The origin is rounded to whole pixels, without leaving the inset viewport.
///
/// A size, gap or margin that is NaN, infinite or negative counts as 0.
pub fn place(
    anchor: AnchorTarget,
    size: Size,
    viewport: Rect,
    preferred: Placement,
    gap: f32,
    margin: f32,
) -> Placed {
    let gap = non_negative(gap);
    let inner = inset(viewport, non_negative(margin));
    let wanted = Size::new(non_negative(size.width), non_negative(size.height));
    let size = Size::new(
        wanted.width.min(inner.width),
        wanted.height.min(inner.height),
    );
    let clamped = size != wanted;

    let bounds = anchor.bounds();
    let at = |side: Side, align: Align| candidate(bounds, size, side, align, gap);

    let mut side = preferred.side;
    let align = preferred.align;
    let mut rect = at(side, align);
    let flipped = at(side.opposite(), align);
    if overflow(flipped, inner) < overflow(rect, inner) {
        side = side.opposite();
        rect = flipped;
    }
    if anchor.is_point() {
        let mirrored = at(side, align.flipped());
        if overflow(mirrored, inner) < overflow(rect, inner) {
            rect = mirrored;
        }
    }

    Placed {
        rect: Rect::new(
            snap(rect.x, size.width, inner.x, inner.right()),
            snap(rect.y, size.height, inner.y, inner.bottom()),
            size.width,
            size.height,
        ),
        side,
        clamped,
    }
}

/// `value` when it is a finite, positive number; 0 otherwise.
fn non_negative(value: f32) -> f32 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        0.0
    }
}

/// `viewport` shrunk by `margin` on every side; empty (but never negative) when the margin eats it.
fn inset(viewport: Rect, margin: f32) -> Rect {
    Rect::new(
        viewport.x + margin,
        viewport.y + margin,
        (viewport.width - 2.0 * margin).max(0.0),
        (viewport.height - 2.0 * margin).max(0.0),
    )
}

/// Where a box of `size` sits on `side` of `anchor`, `gap` away, lined up as `align` says.
fn candidate(anchor: Rect, size: Size, side: Side, align: Align, gap: f32) -> Rect {
    let along_x = |anchor_start: f32, anchor_len: f32, len: f32| match align {
        Align::Start => anchor_start,
        Align::Center => anchor_start + (anchor_len - len) / 2.0,
        Align::End => anchor_start + anchor_len - len,
    };
    let (x, y) = match side {
        Side::Bottom => (
            along_x(anchor.x, anchor.width, size.width),
            anchor.bottom() + gap,
        ),
        Side::Top => (
            along_x(anchor.x, anchor.width, size.width),
            anchor.y - gap - size.height,
        ),
        Side::Right => (
            anchor.right() + gap,
            along_x(anchor.y, anchor.height, size.height),
        ),
        Side::Left => (
            anchor.x - gap - size.width,
            along_x(anchor.y, anchor.height, size.height),
        ),
    };
    Rect::new(x, y, size.width, size.height)
}

/// How far `rect` sticks out of `bounds`, summed over the four edges.
fn overflow(rect: Rect, bounds: Rect) -> f32 {
    (bounds.x - rect.x).max(0.0)
        + (rect.right() - bounds.right()).max(0.0)
        + (bounds.y - rect.y).max(0.0)
        + (rect.bottom() - bounds.bottom()).max(0.0)
}

/// The whole-pixel origin along one axis for a span of `len` starting near `pos`, inside
/// `lo..hi`. A span that does not fit is pinned to `lo`.
fn snap(pos: f32, len: f32, lo: f32, hi: f32) -> f32 {
    let latest = hi - len;
    if latest <= lo {
        return lo;
    }
    let rounded = pos.clamp(lo, latest).round();
    let rounded = if rounded > latest {
        latest.floor()
    } else {
        rounded
    };
    rounded.max(lo)
}

#[cfg(test)]
mod tests;

use super::*;

const VIEWPORT: Rect = Rect::new(0.0, 0.0, 1000.0, 800.0);

fn below(anchor: Rect, size: Size) -> Placed {
    place(
        AnchorTarget::Rect(anchor),
        size,
        VIEWPORT,
        Placement::BELOW_START,
        GAP,
        MARGIN,
    )
}

#[test]
fn defaults_are_whole_pixels() {
    assert_eq!(MARGIN, 8.0);
    assert_eq!(GAP, 4.0);
    assert_eq!(MARGIN.fract(), 0.0);
    assert_eq!(GAP.fract(), 0.0);
}

#[test]
fn opposite_sides_pair_up() {
    for side in Side::ALL {
        assert_ne!(side, side.opposite());
        assert_eq!(side, side.opposite().opposite(), "{side:?} round-trips");
    }
}

#[test]
fn no_overflow_keeps_the_preferred_side() {
    let placed = below(Rect::new(100.0, 100.0, 80.0, 24.0), Size::new(200.0, 100.0));
    assert_eq!(placed.rect, Rect::new(100.0, 128.0, 200.0, 100.0));
    assert_eq!(placed.side, Side::Bottom);
    assert!(!placed.clamped);
}

#[test]
fn bottom_overflow_flips_to_top() {
    let placed = below(Rect::new(100.0, 740.0, 80.0, 24.0), Size::new(200.0, 100.0));
    assert_eq!(placed.rect, Rect::new(100.0, 636.0, 200.0, 100.0));
    assert_eq!(placed.side, Side::Top);
    assert!(!placed.clamped);
}

#[test]
fn right_overflow_with_start_is_shifted_back_in() {
    let placed = below(Rect::new(900.0, 100.0, 80.0, 24.0), Size::new(200.0, 100.0));
    assert_eq!(
        placed.rect,
        Rect::new(792.0, 128.0, 200.0, 100.0),
        "right edge sits on the margin"
    );
    assert_eq!(placed.side, Side::Bottom);
    assert!(!placed.clamped);
}

#[test]
fn left_overflow_with_end_is_shifted_back_in() {
    let placed = place(
        AnchorTarget::Rect(Rect::new(10.0, 100.0, 40.0, 24.0)),
        Size::new(200.0, 100.0),
        VIEWPORT,
        Placement {
            side: Side::Bottom,
            align: Align::End,
        },
        GAP,
        MARGIN,
    );
    assert_eq!(placed.rect.x, 8.0, "left edge sits on the margin");
}

#[test]
fn corner_point_flips_both_axes() {
    let placed = place(
        AnchorTarget::Point { x: 990.0, y: 790.0 },
        Size::new(200.0, 100.0),
        VIEWPORT,
        Placement::BELOW_START,
        GAP,
        MARGIN,
    );
    assert_eq!(placed.side, Side::Top, "flipped above the point");
    assert_eq!(
        placed.rect,
        Rect::new(790.0, 686.0, 200.0, 100.0),
        "flipped to the left of the point, not merely shifted"
    );
    assert!(!placed.clamped);
}

#[test]
fn point_without_overflow_does_not_flip() {
    let placed = place(
        AnchorTarget::Point { x: 500.0, y: 400.0 },
        Size::new(100.0, 50.0),
        VIEWPORT,
        Placement::ABOVE_CENTER,
        GAP,
        MARGIN,
    );
    assert_eq!(placed.side, Side::Top);
    assert_eq!(placed.rect, Rect::new(450.0, 346.0, 100.0, 50.0));
}

#[test]
fn opposite_side_that_overflows_more_is_not_taken() {
    let viewport = Rect::new(0.0, 0.0, 400.0, 300.0);
    let placed = place(
        AnchorTarget::Rect(Rect::new(100.0, 120.0, 80.0, 40.0)),
        Size::new(200.0, 150.0),
        viewport,
        Placement::BELOW_START,
        GAP,
        MARGIN,
    );
    assert_eq!(
        placed.side,
        Side::Bottom,
        "below overflows by 22, above by 42"
    );
    assert_eq!(
        placed.rect,
        Rect::new(100.0, 142.0, 200.0, 150.0),
        "pushed up to the bottom margin"
    );
    assert!(!placed.clamped);
}

#[test]
fn horizontal_sides_flip_too() {
    let placed = place(
        AnchorTarget::Rect(Rect::new(900.0, 300.0, 80.0, 40.0)),
        Size::new(100.0, 50.0),
        VIEWPORT,
        Placement {
            side: Side::Right,
            align: Align::Start,
        },
        GAP,
        MARGIN,
    );
    assert_eq!(placed.side, Side::Left);
    assert_eq!(placed.rect, Rect::new(796.0, 300.0, 100.0, 50.0));
}

#[test]
fn oversize_is_cut_down_to_the_margin_and_clamped() {
    let placed = below(
        Rect::new(100.0, 100.0, 80.0, 24.0),
        Size::new(2000.0, 900.0),
    );
    assert_eq!(placed.rect, Rect::new(8.0, 8.0, 984.0, 784.0));
    assert!(placed.clamped);
}

#[test]
fn oversize_on_one_axis_clamps_only_that_axis() {
    let placed = below(Rect::new(100.0, 100.0, 80.0, 24.0), Size::new(200.0, 900.0));
    assert_eq!(placed.rect.width, 200.0);
    assert_eq!(placed.rect.height, 784.0);
    assert_eq!(placed.rect.y, 8.0, "pinned to the top margin");
    assert!(placed.clamped);
}

#[test]
fn exactly_the_inset_viewport_is_not_clamped() {
    let placed = below(Rect::new(100.0, 100.0, 80.0, 24.0), Size::new(984.0, 784.0));
    assert_eq!(placed.rect, Rect::new(8.0, 8.0, 984.0, 784.0));
    assert!(!placed.clamped);
}

#[test]
fn each_align_lines_up_along_the_horizontal_edge() {
    let anchor = Rect::new(300.0, 100.0, 100.0, 20.0);
    let cases = [
        (Align::Start, 300.0),
        (Align::Center, 330.0),
        (Align::End, 360.0),
    ];
    for (align, x) in cases {
        let placed = place(
            AnchorTarget::Rect(anchor),
            Size::new(40.0, 10.0),
            VIEWPORT,
            Placement {
                side: Side::Bottom,
                align,
            },
            GAP,
            MARGIN,
        );
        assert_eq!(placed.rect, Rect::new(x, 124.0, 40.0, 10.0), "{align:?}");
    }
    assert_eq!(Align::ALL.len(), cases.len());
}

#[test]
fn each_align_lines_up_along_the_vertical_edge() {
    let anchor = Rect::new(300.0, 300.0, 100.0, 60.0);
    let cases = [
        (Side::Right, Align::Start, 404.0, 300.0),
        (Side::Right, Align::Center, 404.0, 320.0),
        (Side::Right, Align::End, 404.0, 340.0),
        (Side::Left, Align::Start, 256.0, 300.0),
        (Side::Left, Align::Center, 256.0, 320.0),
        (Side::Left, Align::End, 256.0, 340.0),
    ];
    for (side, align, x, y) in cases {
        let placed = place(
            AnchorTarget::Rect(anchor),
            Size::new(40.0, 20.0),
            VIEWPORT,
            Placement { side, align },
            GAP,
            MARGIN,
        );
        assert_eq!(
            placed.rect,
            Rect::new(x, y, 40.0, 20.0),
            "{side:?} {align:?}"
        );
        assert_eq!(placed.side, side);
    }
}

#[test]
fn top_side_sits_a_gap_above_the_anchor() {
    let placed = place(
        AnchorTarget::Rect(Rect::new(300.0, 300.0, 100.0, 20.0)),
        Size::new(40.0, 10.0),
        VIEWPORT,
        Placement::ABOVE_CENTER,
        GAP,
        MARGIN,
    );
    assert_eq!(placed.rect, Rect::new(330.0, 286.0, 40.0, 10.0));
    assert_eq!(placed.side, Side::Top);
}

#[test]
fn origin_is_rounded_to_whole_pixels() {
    let cases = [
        (
            Rect::new(100.5, 100.25, 80.0, 24.0),
            Align::Start,
            101.0,
            128.0,
        ),
        (
            Rect::new(100.0, 100.75, 51.0, 24.0),
            Align::Center,
            101.0,
            129.0,
        ),
        (
            Rect::new(100.25, 100.0, 80.0, 24.0),
            Align::Start,
            100.0,
            128.0,
        ),
    ];
    for (anchor, align, x, y) in cases {
        let placed = place(
            AnchorTarget::Rect(anchor),
            Size::new(50.0, 20.0),
            VIEWPORT,
            Placement {
                side: Side::Bottom,
                align,
            },
            GAP,
            MARGIN,
        );
        assert_eq!((placed.rect.x, placed.rect.y), (x, y), "{anchor:?}");
        assert_eq!(placed.rect.width, 50.0, "size is not rounded");
    }
}

#[test]
fn rounding_up_never_pushes_past_the_margin() {
    let viewport = Rect::new(0.0, 0.0, 1000.5, 800.0);
    let placed = place(
        AnchorTarget::Rect(Rect::new(950.0, 100.0, 10.0, 24.0)),
        Size::new(50.0, 20.0),
        viewport,
        Placement::BELOW_START,
        GAP,
        MARGIN,
    );
    assert_eq!(placed.rect.x, 942.0, "943 would end past 992.5");
    assert!(placed.rect.right() <= 992.5);
}

#[test]
fn nan_negative_and_infinite_sizes_count_as_zero() {
    let cases = [
        Size::new(f32::NAN, -5.0),
        Size::new(-1.0, f32::NAN),
        Size::new(f32::INFINITY, f32::NEG_INFINITY),
        Size::new(0.0, 0.0),
    ];
    for size in cases {
        let placed = below(Rect::new(100.0, 100.0, 80.0, 24.0), size);
        assert_eq!(placed.rect, Rect::new(100.0, 128.0, 0.0, 0.0), "{size:?}");
        assert!(!placed.clamped, "{size:?}");
    }
}

#[test]
fn negative_and_nan_gap_and_margin_count_as_zero() {
    let placed = place(
        AnchorTarget::Rect(Rect::new(100.0, 100.0, 80.0, 24.0)),
        Size::new(40.0, 10.0),
        VIEWPORT,
        Placement::BELOW_START,
        -3.0,
        f32::NAN,
    );
    assert_eq!(placed.rect, Rect::new(100.0, 124.0, 40.0, 10.0));
}

#[test]
fn a_margin_larger_than_the_viewport_leaves_an_empty_box_at_its_origin() {
    let placed = place(
        AnchorTarget::Rect(Rect::new(100.0, 100.0, 80.0, 24.0)),
        Size::new(40.0, 10.0),
        Rect::new(0.0, 0.0, 10.0, 10.0),
        Placement::BELOW_START,
        GAP,
        20.0,
    );
    assert_eq!(placed.rect, Rect::new(20.0, 20.0, 0.0, 0.0));
    assert!(placed.clamped);
}

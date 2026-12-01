use super::*;

const LIMITS: SplitLimits = SplitLimits {
    min: 200,
    max: 600,
    default: 320,
    collapse_threshold: 120,
    step: 16,
};

fn state(model: &SplitModel) -> (u32, bool) {
    (model.size(), model.collapsed())
}

#[test]
fn a_new_split_starts_at_its_default_expanded() {
    let model = SplitModel::new(LIMITS);
    assert_eq!(state(&model), (320, false));
    assert_eq!(model.drawn_size(), 320);
    assert_eq!(model.limits(), LIMITS);
}

#[test]
fn invalid_limits_are_normalized() {
    let model = SplitModel::new(SplitLimits {
        min: 300,
        max: 100,
        default: 50,
        collapse_threshold: 900,
        step: 0,
    });
    assert_eq!(
        model.limits(),
        SplitLimits {
            min: 300,
            max: 300,
            default: 300,
            collapse_threshold: 300,
            step: 1,
        }
    );
    assert_eq!(model.size(), 300);
    let high_default = SplitLimits {
        default: 9_000,
        ..LIMITS
    };
    assert_eq!(SplitModel::new(high_default).size(), 600);
}

#[test]
fn restore_clamps_the_saved_size_and_falls_back_to_the_default() {
    assert_eq!(
        state(&SplitModel::restore(LIMITS, Some(10), false)),
        (200, false)
    );
    assert_eq!(
        state(&SplitModel::restore(LIMITS, Some(9_999), true)),
        (600, true)
    );
    assert_eq!(
        state(&SplitModel::restore(LIMITS, None, false)),
        (320, false)
    );
    assert_eq!(
        state(&SplitModel::restore(LIMITS, Some(450), true)),
        (450, true)
    );
    assert_eq!(SplitModel::restore(LIMITS, Some(450), true).drawn_size(), 0);
}

#[test]
fn restore_never_collapses_a_non_collapsible_pane() {
    let fixed = SplitLimits {
        collapse_threshold: 0,
        ..LIMITS
    };
    assert_eq!(
        state(&SplitModel::restore(fixed, Some(400), true)),
        (400, false)
    );
}

#[test]
fn steps_move_by_the_step_and_stop_at_min_and_max() {
    let mut model = SplitModel::restore(LIMITS, Some(210), false);
    let change = model.step(-1);
    assert_eq!(
        change,
        SplitChange {
            size: 200,
            collapsed: false,
            committed: true
        }
    );
    assert_eq!(model.step(-1).size, 200, "min holds");
    assert_eq!(model.step(1).size, 216);
    let mut model = SplitModel::restore(LIMITS, Some(590), false);
    assert_eq!(model.step(5).size, 600, "a larger direction is one step");
    assert_eq!(model.step(1).size, 600, "max holds");
}

#[test]
fn growing_a_collapsed_pane_expands_it_to_its_remembered_size() {
    let mut model = SplitModel::restore(LIMITS, Some(400), true);
    let shrink = model.step(-1);
    assert_eq!((shrink.size, shrink.collapsed), (400, true));
    let grow = model.step(1);
    assert_eq!(
        (grow.size, grow.collapsed, grow.committed),
        (400, false, true)
    );
    assert_eq!(model.drawn_size(), 400);
}

#[test]
fn min_and_max_expand_the_pane() {
    let mut model = SplitModel::restore(LIMITS, Some(400), true);
    assert_eq!(state(&model), (400, true));
    let min = model.set_to_min();
    assert_eq!((min.size, min.collapsed, min.committed), (200, false, true));
    model.toggle_collapse();
    let max = model.set_to_max();
    assert_eq!((max.size, max.collapsed, max.committed), (600, false, true));
}

#[test]
fn toggle_collapse_keeps_the_size_and_is_a_no_op_when_not_collapsible() {
    let mut model = SplitModel::restore(LIMITS, Some(400), false);
    let collapsed = model.toggle_collapse();
    assert_eq!((collapsed.size, collapsed.collapsed), (400, true));
    assert_eq!(model.drawn_size(), 0);
    let expanded = model.toggle_collapse();
    assert_eq!((expanded.size, expanded.collapsed), (400, false));

    let mut fixed = SplitModel::new(SplitLimits {
        collapse_threshold: 0,
        ..LIMITS
    });
    assert!(!fixed.toggle_collapse().collapsed);
}

#[test]
fn reset_restores_the_default_expanded() {
    let mut model = SplitModel::restore(LIMITS, Some(555), true);
    let change = model.reset();
    assert_eq!(
        change,
        SplitChange {
            size: 320,
            collapsed: false,
            committed: true
        }
    );
}

#[test]
fn a_drag_grows_and_shrinks_from_its_start_and_rounds() {
    let mut model = SplitModel::new(LIMITS);
    let grown = model.drag_to(60.4, 320);
    assert_eq!(
        grown,
        SplitChange {
            size: 380,
            collapsed: false,
            committed: false
        }
    );
    let shrunk = model.drag_to(-40.6, 320);
    assert_eq!(shrunk.size, 279, "relative to the start, not the last move");
    assert_eq!(model.drag_to(9_000.0, 320).size, 600, "clamped to max");
    assert_eq!(
        model.drag_to(-150.0, 320).size,
        200,
        "clamped to min above the threshold"
    );
    assert!(!model.collapsed());
}

#[test]
fn a_drag_below_the_threshold_collapses_and_keeps_the_last_size() {
    let mut model = SplitModel::new(LIMITS);
    model.drag_to(-100.0, 320);
    assert_eq!(state(&model), (220, false));
    let collapsed = model.drag_to(-201.0, 320);
    assert_eq!((collapsed.size, collapsed.collapsed), (220, true));
    assert_eq!(model.drawn_size(), 0);
    // Back above the threshold: expanded again, clamped to min.
    let back = model.drag_to(-199.0, 320);
    assert_eq!((back.size, back.collapsed), (200, false));
}

#[test]
fn a_drag_from_collapsed_starts_at_zero_and_expands_past_the_threshold() {
    let mut model = SplitModel::restore(LIMITS, Some(450), true);
    assert!(model.drag_to(50.0, 0).collapsed);
    assert_eq!(model.size(), 450, "the remembered size survives");
    let open = model.drag_to(130.0, 0);
    assert_eq!((open.size, open.collapsed), (200, false));
    assert_eq!(model.drag_to(300.0, 0).size, 300);
}

#[test]
fn a_non_collapsible_drag_stops_at_min_and_ignores_non_finite_deltas() {
    let mut model = SplitModel::new(SplitLimits {
        collapse_threshold: 0,
        ..LIMITS
    });
    assert_eq!(state(&model), (320, false));
    assert_eq!(model.drag_to(-10_000.0, 320).size, 200);
    assert!(!model.collapsed());
    let before = model;
    model.drag_to(f32::NAN, 320);
    model.drag_to(f32::INFINITY, 320);
    assert_eq!(model, before);
}

#[test]
fn a_room_smaller_than_max_clamps_what_is_drawn_but_keeps_the_size() {
    let mut model = SplitModel::restore(LIMITS, Some(600), false);
    assert_eq!(model.effective_max(), 600, "unmeasured: max");
    assert!(model.set_room(Some(392)));
    assert!(!model.set_room(Some(392)), "unchanged room");
    assert_eq!((model.size(), model.drawn_size()), (600, 392));
    assert_eq!(model.effective_max(), 392);
    // A room below min: gestures keep min, the pane is drawn within the room.
    model.set_room(Some(150));
    assert_eq!((model.effective_max(), model.drawn_size()), (200, 150));
    model.set_room(Some(5_000));
    assert_eq!((model.effective_max(), model.drawn_size()), (600, 600));
}

#[test]
fn gestures_never_set_a_size_larger_than_the_room() {
    let mut model = SplitModel::restore(LIMITS, Some(600), false);
    model.set_room(Some(392));
    assert_eq!(model.step(-1).size, 376, "from the drawn size");
    assert_eq!(model.step(1).size, 392);
    assert_eq!(model.step(1).size, 392, "the room holds");
    assert_eq!(model.set_to_max().size, 392);
    assert_eq!(model.drag_to(9_000.0, 392).size, 392);
    let small = SplitLimits {
        default: 500,
        ..LIMITS
    };
    let mut model = SplitModel::new(small);
    model.set_room(Some(392));
    assert_eq!(
        model.reset().size,
        392,
        "the default is lowered to the room"
    );
}

#[test]
fn collapse_and_expand_are_explicit_and_keep_the_size() {
    let mut model = SplitModel::restore(LIMITS, Some(400), false);
    model.collapse();
    assert_eq!(state(&model), (400, true));
    assert!(model.collapse().collapsed, "collapse is idempotent");
    let expanded = model.expand();
    assert_eq!(
        (expanded.size, expanded.collapsed, expanded.committed),
        (400, false, true)
    );
    let mut fixed = SplitModel::new(SplitLimits {
        collapse_threshold: 0,
        ..LIMITS
    });
    assert!(!fixed.collapse().collapsed, "a fixed pane never collapses");
}

#[test]
fn a_no_op_grow_or_a_still_pointer_keeps_an_oversized_stored_size() {
    let mut model = SplitModel::restore(LIMITS, Some(600), false);
    model.set_room(Some(392));
    model.step(1);
    assert_eq!(state(&model), (600, false), "grow at the room's edge");
    model.drag_to(0.3, model.drawn_size());
    assert_eq!(state(&model), (600, false), "sub-pixel jiggle");
    model.drag_to(-8.0, 392);
    assert_eq!(state(&model), (384, false), "a real move rewrites it");
}

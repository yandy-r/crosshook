//! Pure tests of [`OverlayStack`].

use super::super::stack::{
    Closed, DismissPolicy, DismissReason, OverlayId, OverlayKind, OverlayStack, MAX_DEPTH,
};

fn push(stack: &mut OverlayStack, kind: OverlayKind) -> OverlayId {
    stack
        .push(kind, DismissPolicy::MODAL)
        .expect("the stack has room")
        .id
}

fn ids(closed: &[Closed]) -> Vec<OverlayId> {
    closed.iter().map(|c| c.id).collect()
}

#[test]
fn layers_start_at_one_and_increase_with_depth() {
    let mut stack = OverlayStack::new();
    let layers: Vec<u32> = (0..3)
        .map(|_| {
            stack
                .push(OverlayKind::Modal, DismissPolicy::MODAL)
                .unwrap()
                .layer
        })
        .collect();
    assert_eq!(layers, [1, 2, 3], "a push lands one layer above the last");
    assert_eq!(stack.depth(), 3);
}

#[test]
fn iter_runs_bottom_to_top_and_top_is_the_last_push() {
    let mut stack = OverlayStack::new();
    assert!(stack.top().is_none(), "an empty stack has no top");
    let a = push(&mut stack, OverlayKind::Modal);
    let b = push(&mut stack, OverlayKind::Menu);
    let c = push(&mut stack, OverlayKind::Popover);
    let order: Vec<OverlayId> = stack.iter().map(|e| e.id).collect();
    assert_eq!(order, [a, b, c], "iteration is draw order");
    assert_eq!(stack.top().map(|e| e.id), Some(c));
}

#[test]
fn close_of_a_middle_entry_returns_the_entries_above_it_top_first() {
    let mut stack = OverlayStack::new();
    let a = push(&mut stack, OverlayKind::Modal);
    let b = push(&mut stack, OverlayKind::Modal);
    let c = push(&mut stack, OverlayKind::Menu);
    let d = push(&mut stack, OverlayKind::Popover);

    let closed = stack.close(b, DismissReason::Action);

    assert_eq!(ids(&closed), [d, c, b], "top first, the target last");
    assert_eq!(
        closed.iter().map(|c| c.reason).collect::<Vec<_>>(),
        [
            DismissReason::Programmatic,
            DismissReason::Programmatic,
            DismissReason::Action
        ],
        "the target keeps its reason and the entries above it close programmatically"
    );
    assert_eq!(stack.iter().map(|e| e.id).collect::<Vec<_>>(), [a]);
}

#[test]
fn close_of_an_unknown_or_closed_id_returns_nothing() {
    let mut stack = OverlayStack::new();
    let a = push(&mut stack, OverlayKind::Modal);
    let b = push(&mut stack, OverlayKind::Modal);
    assert!(stack.close(a, DismissReason::Programmatic).len() == 2);
    assert!(
        stack.close(b, DismissReason::Programmatic).is_empty(),
        "an id that already closed with its parent is a no-op"
    );
    assert!(stack.close(a, DismissReason::Programmatic).is_empty());
    assert_eq!(stack.depth(), 0);
}

#[test]
fn dismiss_top_closes_only_the_topmost_entry() {
    let mut stack = OverlayStack::new();
    let a = push(&mut stack, OverlayKind::Modal);
    let b = push(&mut stack, OverlayKind::Modal);

    let closed = stack.dismiss_top(DismissReason::Escape);

    assert_eq!(
        closed,
        Some(Closed {
            id: b,
            reason: DismissReason::Escape
        })
    );
    assert_eq!(
        stack.top().map(|e| e.id),
        Some(a),
        "the lower modal stays open"
    );
}

#[test]
fn dismiss_top_is_inert_when_the_policy_forbids_it_and_never_reaches_lower_entries() {
    let mut stack = OverlayStack::new();
    let lower = push(&mut stack, OverlayKind::Modal);
    let dialog = stack
        .push(OverlayKind::Modal, DismissPolicy::DIALOG)
        .unwrap()
        .id;

    assert_eq!(
        stack.dismiss_top(DismissReason::OutsideClick),
        None,
        "a dialog ignores an outside click"
    );
    assert_eq!(stack.depth(), 2, "nothing closed");
    assert_eq!(stack.top().map(|e| e.id), Some(dialog));

    let sealed = DismissPolicy {
        escape: false,
        outside_click: false,
    };
    let sealed_id = stack.push(OverlayKind::Modal, sealed).unwrap().id;
    for reason in [
        DismissReason::Escape,
        DismissReason::Back,
        DismissReason::OutsideClick,
    ] {
        assert_eq!(
            stack.dismiss_top(reason),
            None,
            "{reason:?} cannot close a sealed overlay"
        );
    }
    assert_eq!(stack.depth(), 3, "the lower entries are left alone");

    let closed = stack.dismiss_top(DismissReason::Programmatic);
    assert_eq!(
        closed,
        Some(Closed {
            id: sealed_id,
            reason: DismissReason::Programmatic
        }),
        "a programmatic close ignores the policy"
    );
    assert!(stack.contains(lower));
}

#[test]
fn dismiss_top_on_an_empty_stack_is_inert() {
    let mut stack = OverlayStack::new();
    assert_eq!(stack.dismiss_top(DismissReason::Escape), None);
}

#[test]
fn back_follows_the_escape_policy() {
    let mut stack = OverlayStack::new();
    let id = push(&mut stack, OverlayKind::Modal);
    assert_eq!(
        stack.dismiss_top(DismissReason::Back),
        Some(Closed {
            id,
            reason: DismissReason::Back
        })
    );
}

#[test]
fn action_always_closes_regardless_of_policy() {
    let mut stack = OverlayStack::new();
    let sealed = DismissPolicy {
        escape: false,
        outside_click: false,
    };
    let id = stack.push(OverlayKind::Modal, sealed).unwrap().id;
    assert_eq!(
        stack.dismiss_top(DismissReason::Action),
        Some(Closed {
            id,
            reason: DismissReason::Action
        })
    );
}

#[test]
fn the_depth_cap_refuses_a_push_and_changes_nothing() {
    let mut stack = OverlayStack::new();
    for _ in 0..MAX_DEPTH {
        assert!(stack
            .push(OverlayKind::Modal, DismissPolicy::MODAL)
            .is_some());
    }
    let before: Vec<_> = stack.iter().copied().collect();
    assert!(
        stack
            .push(OverlayKind::Modal, DismissPolicy::MODAL)
            .is_none(),
        "the stack refuses a push beyond MAX_DEPTH"
    );
    assert_eq!(stack.depth(), MAX_DEPTH);
    assert_eq!(stack.iter().copied().collect::<Vec<_>>(), before);

    stack.dismiss_top(DismissReason::Escape);
    assert!(
        stack
            .push(OverlayKind::Modal, DismissPolicy::MODAL)
            .is_some(),
        "room frees up again once one closes"
    );
}

#[test]
fn ids_are_never_reused_after_close() {
    let mut stack = OverlayStack::new();
    let first = push(&mut stack, OverlayKind::Modal);
    stack.close(first, DismissReason::Programmatic);
    let second = push(&mut stack, OverlayKind::Modal);
    assert_ne!(first, second, "a closed id is not handed out again");
    assert!(second > first, "ids only grow");
    assert!(
        stack.close(first, DismissReason::Programmatic).is_empty(),
        "a stale id never closes the newer overlay"
    );
    assert!(stack.contains(second));
}

#[test]
fn a_refused_push_leaves_the_top_untouched() {
    let mut stack = OverlayStack::new();
    for _ in 0..MAX_DEPTH {
        push(&mut stack, OverlayKind::Modal);
    }
    let top = stack.top().copied().unwrap();
    assert_eq!(top.layer as usize, MAX_DEPTH);
    assert!(stack
        .push(OverlayKind::Menu, DismissPolicy::MODAL)
        .is_none());
    assert_eq!(stack.top().copied(), Some(top));
}

#[test]
fn close_kind_above_closes_the_light_run_on_top_and_stops_at_the_base() {
    let mut stack = OverlayStack::new();
    let base = push(&mut stack, OverlayKind::Modal);
    let popover = push(&mut stack, OverlayKind::Popover);
    let menu = push(&mut stack, OverlayKind::Menu);

    let closed = stack.close_kind_above(&[OverlayKind::Menu, OverlayKind::Popover]);

    assert_eq!(ids(&closed), [menu, popover], "top first");
    assert!(closed
        .iter()
        .all(|c| c.reason == DismissReason::Programmatic));
    assert_eq!(
        stack.top().map(|e| e.id),
        Some(base),
        "the base surface stays open"
    );
}

#[test]
fn close_kind_above_leaves_a_light_overlay_beneath_a_modal_alone() {
    let mut stack = OverlayStack::new();
    let menu = push(&mut stack, OverlayKind::Menu);
    let modal = push(&mut stack, OverlayKind::Modal);

    let closed = stack.close_kind_above(&[OverlayKind::Menu, OverlayKind::Popover]);

    assert!(closed.is_empty(), "the modal on top ends the run");
    assert_eq!(
        stack.iter().map(|e| e.id).collect::<Vec<_>>(),
        [menu, modal]
    );
}

#[test]
fn close_kind_above_with_nothing_to_close_is_a_no_op() {
    let mut stack = OverlayStack::new();
    assert!(stack.close_kind_above(&[OverlayKind::Menu]).is_empty());
    push(&mut stack, OverlayKind::Modal);
    assert!(stack.close_kind_above(&[OverlayKind::Menu]).is_empty());
    assert_eq!(stack.depth(), 1);
}

#[test]
fn the_policy_constants_carry_their_documented_dismissals() {
    assert_eq!(
        DismissPolicy::MODAL,
        DismissPolicy {
            escape: true,
            outside_click: true
        }
    );
    assert_eq!(
        DismissPolicy::DIALOG,
        DismissPolicy {
            escape: true,
            outside_click: false
        }
    );
    assert_eq!(
        DismissPolicy::MODAL,
        DismissPolicy {
            escape: true,
            outside_click: true
        }
    );
}

#[test]
fn only_escape_back_and_outside_click_are_user_dismissals() {
    for (reason, user) in [
        (DismissReason::Escape, true),
        (DismissReason::Back, true),
        (DismissReason::OutsideClick, true),
        (DismissReason::Cancel, false),
        (DismissReason::Programmatic, false),
        (DismissReason::Action, false),
    ] {
        assert_eq!(reason.is_user_dismissal(), user, "{reason:?}");
    }
}

#[test]
fn a_policy_always_allows_what_is_not_a_user_dismissal() {
    let sealed = DismissPolicy {
        escape: false,
        outside_click: false,
    };
    for reason in [
        DismissReason::Cancel,
        DismissReason::Programmatic,
        DismissReason::Action,
    ] {
        assert!(sealed.allows(reason), "{reason:?}");
    }
    assert!(!sealed.allows(DismissReason::Escape));
    assert!(!sealed.allows(DismissReason::Back));
    assert!(!sealed.allows(DismissReason::OutsideClick));
    assert!(DismissPolicy::DIALOG.allows(DismissReason::Back));
    assert!(!DismissPolicy::DIALOG.allows(DismissReason::OutsideClick));
}

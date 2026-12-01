use std::time::{Duration, Instant};

use crate::focus::FocusId;
use crate::overlay::model::tooltip::{
    TooltipModel, TooltipTrigger, TOOLTIP_DELAY, TOOLTIP_FOCUS_DELAY,
};

fn id(raw: &'static str) -> FocusId {
    FocusId::new_static(raw)
}

#[test]
fn delays_are_500_and_300_milliseconds() {
    assert_eq!(TOOLTIP_DELAY, Duration::from_millis(500));
    assert_eq!(TOOLTIP_FOCUS_DELAY, Duration::from_millis(300));
    assert_eq!(TooltipTrigger::Pointer.delay(), TOOLTIP_DELAY);
    assert_eq!(TooltipTrigger::Focus.delay(), TOOLTIP_FOCUS_DELAY);
}

#[test]
fn a_new_model_has_nothing_pending_or_shown() {
    let model = TooltipModel::new();
    assert_eq!(model.due(), None);
    assert_eq!(model.shown(), None);
}

#[test]
fn due_is_now_plus_the_delay_of_each_trigger() {
    let now = Instant::now();
    let mut model = TooltipModel::new();

    model.request(id("a"), TooltipTrigger::Pointer, now, false);
    assert_eq!(
        model.due(),
        Some(now + TOOLTIP_DELAY),
        "pointer waits 500 ms"
    );

    model.request(id("a"), TooltipTrigger::Focus, now, false);
    assert_eq!(
        model.due(),
        Some(now + TOOLTIP_FOCUS_DELAY),
        "focus waits 300 ms"
    );
}

#[test]
fn fire_before_due_shows_nothing_and_keeps_the_request() {
    let now = Instant::now();
    let mut model = TooltipModel::new();
    model.request(id("a"), TooltipTrigger::Pointer, now, false);

    let early = now + TOOLTIP_DELAY - Duration::from_millis(1);
    assert_eq!(model.fire(early), None);
    assert_eq!(model.shown(), None);
    assert_eq!(
        model.due(),
        Some(now + TOOLTIP_DELAY),
        "the request is still pending"
    );
}

#[test]
fn fire_at_due_moves_the_request_to_shown() {
    let now = Instant::now();
    let mut model = TooltipModel::new();
    model.request(id("a"), TooltipTrigger::Pointer, now, false);

    assert_eq!(model.fire(now + TOOLTIP_DELAY), Some(&id("a")));
    assert_eq!(model.shown(), Some(&id("a")));
    assert_eq!(model.due(), None, "nothing is pending once shown");
    assert_eq!(
        model.fire(now + TOOLTIP_DELAY * 2),
        None,
        "a request fires once"
    );
    assert_eq!(
        model.shown(),
        Some(&id("a")),
        "a second fire keeps the tooltip"
    );
}

#[test]
fn fire_with_nothing_pending_is_none() {
    let mut model = TooltipModel::new();
    assert_eq!(model.fire(Instant::now()), None);
}

#[test]
fn cancel_before_due_shows_nothing() {
    let now = Instant::now();
    let mut model = TooltipModel::new();
    model.request(id("a"), TooltipTrigger::Pointer, now, false);

    model.cancel(&id("a"), TooltipTrigger::Pointer);

    assert_eq!(model.due(), None);
    assert_eq!(model.fire(now + TOOLTIP_DELAY), None);
    assert_eq!(model.shown(), None);
}

#[test]
fn cancelling_a_different_key_keeps_the_pending_request() {
    let now = Instant::now();
    let mut model = TooltipModel::new();
    model.request(id("a"), TooltipTrigger::Pointer, now, false);

    model.cancel(&id("b"), TooltipTrigger::Pointer);

    assert_eq!(model.due(), Some(now + TOOLTIP_DELAY));
    assert_eq!(model.fire(now + TOOLTIP_DELAY), Some(&id("a")));
}

#[test]
fn cancelling_a_different_trigger_keeps_the_pending_request() {
    let now = Instant::now();
    let mut model = TooltipModel::new();
    model.request(id("a"), TooltipTrigger::Focus, now, false);

    model.cancel(&id("a"), TooltipTrigger::Pointer);

    assert_eq!(model.due(), Some(now + TOOLTIP_FOCUS_DELAY));
}

#[test]
fn a_new_request_replaces_the_pending_one() {
    let now = Instant::now();
    let later = now + Duration::from_millis(200);
    let mut model = TooltipModel::new();
    model.request(id("a"), TooltipTrigger::Pointer, now, false);
    model.request(id("b"), TooltipTrigger::Pointer, later, false);

    assert_eq!(
        model.due(),
        Some(later + TOOLTIP_DELAY),
        "the delay restarts"
    );
    assert_eq!(model.fire(later + TOOLTIP_DELAY), Some(&id("b")));
}

#[test]
fn a_suppressed_request_is_a_no_op() {
    let now = Instant::now();
    let mut model = TooltipModel::new();

    model.request(id("a"), TooltipTrigger::Pointer, now, true);
    assert_eq!(model.due(), None);
    assert_eq!(model.fire(now + TOOLTIP_DELAY), None);

    model.request(id("a"), TooltipTrigger::Pointer, now, false);
    model.request(id("b"), TooltipTrigger::Pointer, now, true);
    assert_eq!(
        model.fire(now + TOOLTIP_DELAY),
        Some(&id("a")),
        "a suppressed request does not replace the pending one"
    );
}

#[test]
fn hide_clears_the_shown_tooltip_and_the_pending_request() {
    let now = Instant::now();
    let mut model = TooltipModel::new();
    model.request(id("a"), TooltipTrigger::Pointer, now, false);
    model.fire(now + TOOLTIP_DELAY);
    model.request(id("b"), TooltipTrigger::Focus, now, false);

    model.hide();

    assert_eq!(model.shown(), None);
    assert_eq!(model.due(), None);
    assert_eq!(model.fire(now + TOOLTIP_DELAY), None);
}

#[test]
fn the_shown_tooltip_remembers_the_trigger_that_showed_it() {
    let now = Instant::now();
    let mut model = TooltipModel::new();
    model.request(id("k"), TooltipTrigger::Focus, now, false);
    assert!(model.fire(now + TOOLTIP_FOCUS_DELAY).is_some());
    assert!(model.shown_by(&id("k"), TooltipTrigger::Focus));
    assert!(
        !model.shown_by(&id("k"), TooltipTrigger::Pointer),
        "a pointer leave must not hide a tooltip keyboard focus showed"
    );
    assert!(!model.shown_by(&id("other"), TooltipTrigger::Focus));
}

#[test]
fn hiding_the_shown_tooltip_keeps_a_pending_request() {
    let now = Instant::now();
    let mut model = TooltipModel::new();
    model.request(id("a"), TooltipTrigger::Focus, now, false);
    assert!(model.fire(now + TOOLTIP_FOCUS_DELAY).is_some());
    model.request(id("b"), TooltipTrigger::Pointer, now, false);
    model.hide_shown();
    assert_eq!(model.shown(), None);
    assert!(model.due().is_some(), "b's pointer request survives");
}

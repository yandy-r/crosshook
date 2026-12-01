use std::time::{Duration, Instant};

use crate::overlay::model::toasts::{
    PauseReasons, Severity, Timer, ToastQueue, ToastSpec, ACTION_MIN_DURATION, DEFAULT_DURATIONS,
    DEFAULT_MAX_VISIBLE, MAX_ACTION_LABEL_CHARS, MAX_BODY_CHARS, MAX_QUEUED,
};
use crate::overlay::MAX_TITLE_CHARS;

#[test]
fn default_durations_follow_the_table() {
    assert_eq!(
        Severity::Info.default_duration(),
        Some(Duration::from_secs(5))
    );
    assert_eq!(
        Severity::Success.default_duration(),
        Some(Duration::from_secs(5))
    );
    assert_eq!(
        Severity::Warning.default_duration(),
        Some(Duration::from_secs(8))
    );
    assert_eq!(
        Severity::Error.default_duration(),
        None,
        "errors are sticky"
    );
    for severity in Severity::ALL {
        assert_eq!(
            DEFAULT_DURATIONS
                .iter()
                .filter(|(s, _)| *s == severity)
                .count(),
            1,
            "{severity:?} has exactly one row in the table"
        );
    }
}

#[test]
fn builders_pick_the_severity_and_its_default_duration() {
    let s = Duration::from_secs;
    assert_eq!(ToastSpec::info("a").duration, Some(s(5)));
    assert_eq!(ToastSpec::success("a").severity, Severity::Success);
    assert_eq!(ToastSpec::warning("a").duration, Some(s(8)));
    assert_eq!(ToastSpec::error("a").duration, None);
    assert_eq!(ToastSpec::info("a").duration(s(2)).duration, Some(s(2)));
    assert_eq!(ToastSpec::info("a").sticky().duration, None);
}

#[test]
fn an_action_raises_the_duration_to_at_least_ten_seconds() {
    let s = Duration::from_secs;
    let info = ToastSpec::info("a").action("undo", "Undo");
    assert_eq!(info.effective_duration(), Some(ACTION_MIN_DURATION));
    let short = ToastSpec::info("a").action("undo", "Undo").duration(s(2));
    assert_eq!(
        short.effective_duration(),
        Some(s(10)),
        "order of builders does not matter"
    );
    let long = ToastSpec::info("a").duration(s(30)).action("undo", "Undo");
    assert_eq!(
        long.effective_duration(),
        Some(s(30)),
        "a longer duration is kept"
    );
    let sticky = ToastSpec::error("a").action("retry", "Retry");
    assert_eq!(
        sticky.effective_duration(),
        None,
        "an action never makes a sticky toast expire"
    );
    assert_eq!(ToastSpec::info("a").effective_duration(), Some(s(5)));
}

#[test]
fn text_is_flattened_and_bounded() {
    let spec = ToastSpec::info("Saved\n\u{202E}profile\t now")
        .body("line one\r\nline two\u{200B}")
        .action("open", "Open\nfolder");
    assert_eq!(spec.title, "Saved profile now");
    assert_eq!(spec.body.as_deref(), Some("line one line two"));
    assert_eq!(
        spec.action.as_ref().map(|a| a.label.as_str()),
        Some("Open folder")
    );

    let long = "x".repeat(2000);
    let spec = ToastSpec::info(long.clone())
        .body(long.clone())
        .action("a", long);
    assert_eq!(
        spec.title.chars().count(),
        MAX_TITLE_CHARS + 1,
        "bound plus the ellipsis"
    );
    assert_eq!(
        spec.body.as_deref().map(|b| b.chars().count()),
        Some(MAX_BODY_CHARS + 1)
    );
    assert_eq!(
        spec.action.as_ref().map(|a| a.label.chars().count()),
        Some(MAX_ACTION_LABEL_CHARS + 1)
    );
    assert!(spec.title.ends_with('…'));
}

#[test]
fn an_empty_body_is_dropped() {
    assert_eq!(ToastSpec::info("a").body(" \n\u{200B} ").body, None);
}

#[test]
fn the_action_id_is_kept_as_given() {
    let spec = ToastSpec::info("a").action("retry.sync", "Retry");
    assert_eq!(
        spec.action.as_ref().map(|a| a.id.as_ref()),
        Some("retry.sync")
    );
}

#[test]
fn a_toast_expires_at_its_deadline_and_not_before() {
    let t0 = Instant::now();
    let mut queue = ToastQueue::default();
    let id = queue.push(ToastSpec::info("a"), t0);
    assert_eq!(queue.next_deadline(), Some(t0 + Duration::from_secs(5)));
    assert!(
        queue.expire(t0 + Duration::from_millis(4900)).is_empty(),
        "alive at 4.9 s"
    );
    assert_eq!(queue.visible().len(), 1);
    assert_eq!(
        queue.expire(t0 + Duration::from_secs(5)),
        vec![id],
        "gone at 5 s"
    );
    assert!(queue.visible().is_empty());
    assert_eq!(queue.next_deadline(), None, "no toast, no timer");
}

#[test]
fn sticky_toasts_have_no_deadline_and_never_expire() {
    let t0 = Instant::now();
    let mut queue = ToastQueue::default();
    queue.push(ToastSpec::error("boom"), t0);
    queue.push(ToastSpec::info("a").sticky(), t0);
    assert_eq!(queue.next_deadline(), None);
    assert!(queue.expire(t0 + Duration::from_secs(3600)).is_empty());
    assert_eq!(queue.visible().len(), 2);
    assert!(queue.visible().iter().all(|e| e.timer == Timer::Sticky));
}

#[test]
fn next_deadline_is_the_soonest_running_one() {
    let t0 = Instant::now();
    let mut queue = ToastQueue::default();
    queue.push(ToastSpec::warning("a"), t0);
    queue.push(ToastSpec::info("b"), t0 + Duration::from_secs(1));
    assert_eq!(queue.next_deadline(), Some(t0 + Duration::from_secs(6)));
}

#[test]
fn five_pushes_show_three_and_queue_two() {
    let t0 = Instant::now();
    let mut queue = ToastQueue::default();
    for n in 0..5 {
        queue.push(ToastSpec::info(format!("toast {n}")), t0);
    }
    assert_eq!(queue.visible().len(), DEFAULT_MAX_VISIBLE);
    assert_eq!(queue.queued_len(), 2);
    let titles: Vec<&str> = queue
        .visible()
        .iter()
        .map(|e| e.spec.title.as_str())
        .collect();
    assert_eq!(titles, ["toast 0", "toast 1", "toast 2"], "oldest first");
}

#[test]
fn a_custom_visible_bound_is_honoured_and_never_zero() {
    let t0 = Instant::now();
    let mut queue = ToastQueue::new(1);
    queue.push(ToastSpec::info("a"), t0);
    queue.push(ToastSpec::info("b"), t0);
    assert_eq!((queue.visible().len(), queue.queued_len()), (1, 1));
    let mut zero = ToastQueue::new(0);
    zero.push(ToastSpec::info("a"), t0);
    assert_eq!(zero.visible().len(), 1, "a bound of zero is raised to one");
}

#[test]
fn queued_toasts_have_no_deadline() {
    let t0 = Instant::now();
    let mut queue = ToastQueue::new(1);
    queue.push(ToastSpec::info("a"), t0);
    queue.push(ToastSpec::info("b"), t0);
    assert_eq!(
        queue.next_deadline(),
        Some(t0 + Duration::from_secs(5)),
        "only the visible one"
    );
    assert!(queue.expire(t0 + Duration::from_secs(4)).is_empty());
}

#[test]
fn a_promoted_toast_gets_its_full_duration() {
    let t0 = Instant::now();
    let mut queue = ToastQueue::new(1);
    let first = queue.push(ToastSpec::info("a"), t0);
    let second = queue.push(ToastSpec::info("b"), t0);
    let t3 = t0 + Duration::from_secs(3);
    assert!(queue.dismiss(first, t3));
    assert_eq!(queue.visible().len(), 1);
    assert_eq!(queue.visible()[0].id, second);
    assert_eq!(
        queue.next_deadline(),
        Some(t3 + Duration::from_secs(5)),
        "full 5 s from promotion"
    );
    assert_eq!(queue.queued_len(), 0);
}

#[test]
fn expiry_promotes_the_queue_from_the_expiry_time() {
    let t0 = Instant::now();
    let mut queue = ToastQueue::new(1);
    let first = queue.push(ToastSpec::info("a"), t0);
    let second = queue.push(ToastSpec::warning("b"), t0);
    let t6 = t0 + Duration::from_secs(6);
    assert_eq!(queue.expire(t6), vec![first]);
    assert_eq!(queue.visible()[0].id, second);
    assert_eq!(queue.next_deadline(), Some(t6 + Duration::from_secs(8)));
}

#[test]
fn a_promoted_sticky_toast_has_no_deadline() {
    let t0 = Instant::now();
    let mut queue = ToastQueue::new(1);
    let first = queue.push(ToastSpec::info("a"), t0);
    queue.push(ToastSpec::error("b"), t0);
    queue.dismiss(first, t0);
    assert_eq!(queue.visible()[0].timer, Timer::Sticky);
    assert_eq!(queue.next_deadline(), None);
}

#[test]
fn dismissing_a_queued_toast_removes_it_without_promotion() {
    let t0 = Instant::now();
    let mut queue = ToastQueue::new(1);
    queue.push(ToastSpec::info("a"), t0);
    let queued = queue.push(ToastSpec::info("b"), t0);
    assert!(queue.dismiss(queued, t0));
    assert_eq!((queue.visible().len(), queue.queued_len()), (1, 0));
}

#[test]
fn dismissing_an_unknown_toast_is_a_no_op() {
    let t0 = Instant::now();
    let mut queue = ToastQueue::default();
    let id = queue.push(ToastSpec::info("a"), t0);
    assert!(queue.dismiss(id, t0));
    assert!(!queue.dismiss(id, t0), "a second dismissal finds nothing");
    assert!(queue.visible().is_empty());
}

#[test]
fn ids_are_never_reused() {
    let t0 = Instant::now();
    let mut queue = ToastQueue::default();
    let a = queue.push(ToastSpec::info("a"), t0);
    queue.dismiss(a, t0);
    let b = queue.push(ToastSpec::info("b"), t0);
    assert_ne!(a, b);
}

#[test]
fn pausing_at_two_seconds_and_resuming_at_ten_ends_at_thirteen() {
    let t0 = Instant::now();
    let s = Duration::from_secs;
    let mut queue = ToastQueue::default();
    let id = queue.push(ToastSpec::info("a"), t0);
    queue.set_hover(id, true, t0 + s(2));
    assert_eq!(queue.visible()[0].timer, Timer::Paused { remaining: s(3) });
    assert_eq!(queue.next_deadline(), None, "a paused toast needs no timer");
    assert!(
        queue.expire(t0 + s(60)).is_empty(),
        "a paused toast never expires"
    );
    queue.set_hover(id, false, t0 + s(10));
    assert_eq!(queue.next_deadline(), Some(t0 + s(13)));
    assert_eq!(queue.expire(t0 + s(13)), vec![id]);
}

#[test]
fn hover_and_focus_both_have_to_clear() {
    let t0 = Instant::now();
    let s = Duration::from_secs;
    let mut queue = ToastQueue::default();
    let id = queue.push(ToastSpec::info("a"), t0);
    queue.set_hover(id, true, t0 + s(1));
    queue.set_focus(Some(id), t0 + s(2));
    assert_eq!(
        queue.visible()[0].paused,
        PauseReasons {
            hover: true,
            focus: true
        }
    );
    queue.set_hover(id, false, t0 + s(4));
    assert_eq!(queue.next_deadline(), None, "focus alone still pauses");
    assert_eq!(
        queue.visible()[0].timer,
        Timer::Paused { remaining: s(4) },
        "kept from the hover pause"
    );
    queue.set_focus(None, t0 + s(6));
    assert_eq!(
        queue.next_deadline(),
        Some(t0 + s(10)),
        "4 s left from t = 6 s"
    );
}

#[test]
fn focus_clearing_first_leaves_hover_pausing() {
    let t0 = Instant::now();
    let s = Duration::from_secs;
    let mut queue = ToastQueue::default();
    let id = queue.push(ToastSpec::info("a"), t0);
    queue.set_focus(Some(id), t0 + s(1));
    queue.set_hover(id, true, t0 + s(2));
    queue.set_focus(None, t0 + s(3));
    assert_eq!(queue.next_deadline(), None, "hover alone still pauses");
    queue.set_hover(id, false, t0 + s(5));
    assert_eq!(queue.next_deadline(), Some(t0 + s(9)));
}

#[test]
fn repeating_a_pause_does_not_restart_or_extend_the_timer() {
    let t0 = Instant::now();
    let s = Duration::from_secs;
    let mut queue = ToastQueue::default();
    let id = queue.push(ToastSpec::info("a"), t0);
    queue.set_hover(id, true, t0 + s(2));
    queue.set_hover(id, true, t0 + s(4));
    queue.set_hover(id, false, t0 + s(5));
    queue.set_hover(id, false, t0 + s(6));
    assert_eq!(
        queue.next_deadline(),
        Some(t0 + s(8)),
        "3 s left from t = 5 s"
    );
}

#[test]
fn moving_focus_to_another_toast_resumes_the_first() {
    let t0 = Instant::now();
    let s = Duration::from_secs;
    let mut queue = ToastQueue::default();
    let a = queue.push(ToastSpec::info("a"), t0);
    let b = queue.push(ToastSpec::info("b"), t0);
    queue.set_focus(Some(a), t0 + s(1));
    queue.set_focus(Some(b), t0 + s(2));
    let timers: Vec<Timer> = queue.visible().iter().map(|e| e.timer).collect();
    assert_eq!(
        timers,
        [
            Timer::Running {
                deadline: t0 + s(6)
            },
            Timer::Paused { remaining: s(3) }
        ],
        "a lost focus after 1 s paused, so it has 4 s left from t = 2 s"
    );
}

#[test]
fn pausing_a_sticky_toast_changes_nothing() {
    let t0 = Instant::now();
    let mut queue = ToastQueue::default();
    let id = queue.push(ToastSpec::error("boom"), t0);
    queue.set_hover(id, true, t0);
    assert_eq!(queue.visible()[0].timer, Timer::Sticky);
    queue.set_hover(id, false, t0);
    assert_eq!(queue.visible()[0].timer, Timer::Sticky);
}

#[test]
fn pausing_unknown_and_queued_toasts_is_ignored() {
    let t0 = Instant::now();
    let mut queue = ToastQueue::new(1);
    let first = queue.push(ToastSpec::info("a"), t0);
    let queued = queue.push(ToastSpec::info("b"), t0);
    queue.set_hover(queued, true, t0);
    queue.dismiss(first, t0 + Duration::from_secs(1));
    assert_eq!(
        queue.visible()[0].timer,
        Timer::Running {
            deadline: t0 + Duration::from_secs(6)
        },
        "hover on a queued toast does not carry into its promotion"
    );
    queue.set_hover(first, true, t0);
    queue.set_focus(Some(first), t0);
    assert_eq!(queue.visible()[0].paused, PauseReasons::default());
}

#[test]
fn a_toast_with_an_action_waits_the_longer_time() {
    let t0 = Instant::now();
    let s = Duration::from_secs;
    let mut queue = ToastQueue::default();
    let id = queue.push(ToastSpec::info("a").action("undo", "Undo"), t0);
    assert!(queue.expire(t0 + s(9)).is_empty());
    assert_eq!(queue.expire(t0 + s(10)), vec![id]);
}

#[test]
fn the_queue_is_capped_and_drops_the_oldest_non_sticky() {
    let t0 = Instant::now();
    let mut queue = ToastQueue::new(1);
    queue.push(ToastSpec::info("visible"), t0);
    let sticky = queue.push(ToastSpec::error("sticky"), t0);
    for n in 0..MAX_QUEUED - 1 {
        queue.push(ToastSpec::info(format!("queued {n}")), t0);
    }
    assert_eq!(queue.queued_len(), MAX_QUEUED, "full but not over");
    queue.push(ToastSpec::info("one too many"), t0);
    assert_eq!(queue.queued_len(), MAX_QUEUED, "still capped");
    assert!(queue.dismiss(sticky, t0), "the sticky toast survived");
    assert_eq!(queue.queued_len(), MAX_QUEUED - 1);
}

#[test]
fn overflow_drops_the_oldest_queued_toast_first() {
    let t0 = Instant::now();
    let mut queue = ToastQueue::new(1);
    queue.push(ToastSpec::info("visible"), t0);
    let oldest = queue.push(ToastSpec::info("oldest"), t0);
    for n in 0..MAX_QUEUED {
        queue.push(ToastSpec::info(format!("queued {n}")), t0);
    }
    assert_eq!(queue.queued_len(), MAX_QUEUED);
    assert!(
        !queue.dismiss(oldest, t0),
        "the oldest queued toast was dropped"
    );
}

#[test]
fn a_full_queue_of_sticky_toasts_drops_the_oldest() {
    let t0 = Instant::now();
    let mut queue = ToastQueue::new(1);
    queue.push(ToastSpec::error("visible"), t0);
    let oldest = queue.push(ToastSpec::error("oldest"), t0);
    for n in 0..MAX_QUEUED {
        queue.push(ToastSpec::error(format!("queued {n}")), t0);
    }
    assert_eq!(
        queue.queued_len(),
        MAX_QUEUED,
        "the cap holds when everything is sticky"
    );
    assert!(!queue.dismiss(oldest, t0));
}

#[test]
fn a_new_toast_is_never_the_overflow_victim() {
    let now = Instant::now();
    let mut queue = ToastQueue::new(1);
    queue.push(ToastSpec::info("visible").sticky(), now);
    for i in 0..MAX_QUEUED {
        queue.push(ToastSpec::error(format!("sticky {i}")), now);
    }
    let newest = queue.push(ToastSpec::info("newest"), now);
    assert!(queue.contains(newest), "the new toast is kept");
    assert_eq!(queue.queued_len(), MAX_QUEUED);
}

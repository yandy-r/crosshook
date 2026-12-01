use std::time::{Duration, Instant};

use super::{LiveConfig, LiveRegions, Outcome, MAX_MESSAGE_CHARS};
use crate::overlay::Politeness::{Assertive, Polite};

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

fn shown(regions: &LiveRegions, politeness: crate::overlay::Politeness) -> Option<(u64, &str)> {
    regions
        .current(politeness)
        .map(|message| (message.seq, message.text.as_str()))
}

#[test]
fn a_message_shows_at_once_with_a_fresh_sequence_number() {
    let t = Instant::now();
    let mut regions = LiveRegions::default();
    assert_eq!(regions.announce("Profile saved", Polite, t), Outcome::Shown);
    assert_eq!(
        regions.announce("Launch failed", Assertive, t),
        Outcome::Shown
    );
    assert_eq!(shown(&regions, Polite), Some((0, "Profile saved")));
    assert_eq!(shown(&regions, Assertive), Some((1, "Launch failed")));
}

#[test]
fn the_same_text_is_not_repeated_within_the_dedup_window() {
    let t = Instant::now();
    let config = LiveConfig::default();
    let mut regions = LiveRegions::new(config);
    regions.announce("Saved", Polite, t);
    assert_eq!(
        regions.announce("Saved", Polite, t + ms(1_000)),
        Outcome::Duplicate
    );
    // The other region is separate.
    assert_eq!(regions.announce("Saved", Assertive, t), Outcome::Shown);
    // After the window, the same text speaks again, as a new node.
    assert_eq!(
        regions.announce("Saved", Polite, t + config.dedup_window),
        Outcome::Shown
    );
    assert_eq!(shown(&regions, Polite).map(|(seq, _)| seq), Some(2));
}

#[test]
fn a_burst_shows_its_first_and_last_message() {
    let t = Instant::now();
    let mut regions = LiveRegions::default();
    assert_eq!(regions.announce("1 of 4", Polite, t), Outcome::Shown);
    assert_eq!(
        regions.announce("2 of 4", Polite, t + ms(10)),
        Outcome::Queued
    );
    assert_eq!(
        regions.announce("3 of 4", Polite, t + ms(20)),
        Outcome::Queued
    );
    assert_eq!(
        regions.announce("4 of 4", Polite, t + ms(30)),
        Outcome::Queued
    );
    assert_eq!(regions.next_deadline(), Some(t + ms(500)));
    assert!(!regions.advance(t + ms(499)));
    assert_eq!(shown(&regions, Polite), Some((0, "1 of 4")));
    assert!(regions.advance(t + ms(500)));
    assert_eq!(shown(&regions, Polite), Some((1, "4 of 4")));
}

#[test]
fn a_waiting_duplicate_is_dropped() {
    let t = Instant::now();
    let mut regions = LiveRegions::default();
    regions.announce("Syncing", Polite, t);
    assert_eq!(
        regions.announce("Synced", Polite, t + ms(10)),
        Outcome::Queued
    );
    assert_eq!(
        regions.announce("Synced", Polite, t + ms(20)),
        Outcome::Duplicate
    );
}

#[test]
fn an_announcement_after_the_interval_shows_at_once() {
    let t = Instant::now();
    let mut regions = LiveRegions::default();
    regions.announce("One", Polite, t);
    assert_eq!(regions.announce("Two", Polite, t + ms(600)), Outcome::Shown);
}

#[test]
fn a_message_expires_and_then_nothing_is_scheduled() {
    let t = Instant::now();
    let config = LiveConfig::default();
    let mut regions = LiveRegions::new(config);
    assert_eq!(regions.next_deadline(), None);
    regions.announce("Done", Polite, t);
    assert_eq!(regions.next_deadline(), Some(t + config.clear_after));
    assert!(regions.advance(t + config.clear_after));
    assert_eq!(regions.current(Polite), None);
    assert_eq!(regions.next_deadline(), None);
    assert!(!regions.advance(t + config.clear_after * 2));
}

#[test]
fn text_is_made_one_line_bounded_and_never_empty() {
    let t = Instant::now();
    let mut regions = LiveRegions::default();
    assert_eq!(regions.announce(" \n\u{202e} ", Polite, t), Outcome::Empty);
    assert_eq!(regions.current(Polite), None);
    regions.announce("Line one\nline\ttwo", Assertive, t);
    assert_eq!(shown(&regions, Assertive), Some((0, "Line one line two")));
    let long = "x".repeat(MAX_MESSAGE_CHARS * 2);
    regions.announce(&long, Polite, t);
    let text = &regions.current(Polite).expect("shown").text;
    assert!(
        text.chars().count() <= MAX_MESSAGE_CHARS + 1,
        "{}",
        text.len()
    );
}

#[test]
fn returning_to_the_shown_text_drops_the_stale_waiting_message() {
    let t = Instant::now();
    let mut regions = LiveRegions::default();
    regions.announce("Connected", Polite, t);
    assert_eq!(
        regions.announce("Disconnected", Polite, t + ms(10)),
        Outcome::Queued
    );
    assert_eq!(
        regions.announce("Connected", Polite, t + ms(20)),
        Outcome::Duplicate
    );
    assert!(!regions.advance(t + ms(500)));
    assert_eq!(shown(&regions, Polite), Some((0, "Connected")));
}

#[test]
fn shown_tracks_both_regions() {
    let t = Instant::now();
    let mut regions = LiveRegions::default();
    assert_eq!(regions.shown(), (None, None));
    regions.announce("A", Polite, t);
    regions.announce("B", Assertive, t);
    assert_eq!(regions.shown(), (Some(0), Some(1)));
}

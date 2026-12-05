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
    let gap = LiveConfig::default().region_gap;
    let mut regions = LiveRegions::default();
    assert_eq!(regions.announce("Profile saved", Polite, t), Outcome::Shown);
    assert_eq!(
        regions.announce("Launch failed", Assertive, t + gap),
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
    assert_eq!(
        regions.announce("Saved", Assertive, t + config.region_gap),
        Outcome::Shown
    );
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
    regions.announce(&long, Polite, t + LiveConfig::default().region_gap);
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
    regions.announce("B", Assertive, t + LiveConfig::default().region_gap);
    assert_eq!(regions.shown(), (Some(0), Some(1)));
}

/// Orca drops a second `object:announcement` from one application that arrives within 100 ms
/// of the first (`event_manager.py`, "multiple instances in short time"), whichever region
/// sent it.
const ORCA_SPAM_WINDOW: Duration = Duration::from_millis(100);

#[test]
fn the_region_gap_clears_orcas_spam_window() {
    assert!(LiveConfig::default().region_gap > ORCA_SPAM_WINDOW);
}

#[test]
fn a_message_in_the_other_region_waits_for_the_region_gap() {
    // The Import from Steam failure path: the polite "Importing" line, then the per-game
    // failures as an alert 20 ms later, then the polite summary.
    let t = Instant::now();
    let config = LiveConfig::default();
    let mut regions = LiveRegions::new(config);
    assert_eq!(
        regions.announce("Importing 9 games…", Polite, t),
        Outcome::Shown
    );
    assert_eq!(
        regions.announce(
            "Crimson Desert: could not save the profile.",
            Assertive,
            t + ms(20)
        ),
        Outcome::Queued
    );
    assert_eq!(regions.next_deadline(), Some(t + config.region_gap));
    assert!(!regions.advance(t + config.region_gap - ms(1)));
    assert_eq!(regions.current(Assertive), None);
    assert!(regions.advance(t + config.region_gap));
    assert_eq!(
        shown(&regions, Assertive),
        Some((1, "Crimson Desert: could not save the profile."))
    );
    // The summary waits for its own region's interval, which is later than the gap.
    assert_eq!(
        regions.announce(
            "Created 0 profiles, skipped 0, failed 9.",
            Polite,
            t + ms(400)
        ),
        Outcome::Queued
    );
    assert_eq!(regions.next_deadline(), Some(t + config.min_interval));
    assert!(regions.advance(t + config.min_interval));
    assert_eq!(
        shown(&regions, Polite),
        Some((2, "Created 0 profiles, skipped 0, failed 9."))
    );
}

#[test]
fn when_both_regions_wait_the_alert_shows_first_and_the_status_after_the_gap() {
    let t = Instant::now();
    let config = LiveConfig::default();
    let mut regions = LiveRegions::new(config);
    regions.announce("Scanning", Polite, t);
    regions.announce("Scan failed", Assertive, t + config.region_gap);
    assert_eq!(
        regions.announce("0 of 0 selected", Polite, t + ms(200)),
        Outcome::Queued
    );
    assert_eq!(
        regions.announce("Steam library unreadable", Assertive, t + ms(210)),
        Outcome::Queued
    );
    let both_free = t + config.region_gap + config.min_interval;
    assert!(regions.advance(both_free));
    assert_eq!(
        shown(&regions, Assertive),
        Some((2, "Steam library unreadable"))
    );
    assert_eq!(shown(&regions, Polite), Some((0, "Scanning")));
    assert_eq!(regions.next_deadline(), Some(both_free + config.region_gap));
    assert!(regions.advance(both_free + config.region_gap));
    assert_eq!(shown(&regions, Polite), Some((3, "0 of 0 selected")));
}

//! A record tab's own write and its `profiles-changed` echo (YAN-3032): two
//! edits a few seconds apart, the first committed, must both be written. The
//! fake refuses a write whose expected revision is not the file's, as the
//! bridge does, and holds the first answer so the echo can land while the
//! write runs (the order the real app shows: the writer publishes the event
//! before the re-read answers the write) or after it commits.

use std::time::Duration;

use crosshook_view_model::launch::options::{GamescopeFlag, GamescopeRecord};
use gpui::{Entity, TestAppContext};

use super::super::{chip, LaunchSubTabs};
use super::optimizations::{fake_with_catalog, ids};
use super::{gamescope, Fake};
use crate::bridge::UiEvent;

/// Past the section debounce: the queued write starts.
const PAST_DEBOUNCE: Duration = Duration::from_secs(1);
/// The user's pause between the two edits, inside the "saved" hold.
const PAUSE: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug)]
enum Echo {
    /// The echo lands while the write is still answering.
    DuringWrite,
    /// The echo lands after the write committed.
    AfterCommit,
}

fn advance(cx: &mut TestAppContext, by: Duration) {
    cx.executor().advance_clock(by);
    cx.run_until_parked();
}

fn echo(tabs: &Entity<LaunchSubTabs>, cx: &mut TestAppContext) {
    let event = UiEvent::ProfilesChanged {
        names: vec!["alpha".into()],
        favorite_only: false,
    };
    tabs.update(cx, |tabs, cx| tabs.on_ui_event(&event, cx));
    cx.run_until_parked();
}

/// Writes the first edit through a held write, delivering its echo `when`.
fn commit_first_edit(
    fake: &Fake,
    tabs: &Entity<LaunchSubTabs>,
    when: Echo,
    cx: &mut TestAppContext,
) {
    advance(cx, PAST_DEBOUNCE);
    let release = fake
        .0
        .borrow_mut()
        .held
        .pop()
        .expect("the first write is held");
    fake.0.borrow_mut().hold = false;
    if matches!(when, Echo::DuringWrite) {
        echo(tabs, cx);
    }
    release.send(()).expect("the write waits");
    cx.run_until_parked();
    if matches!(when, Echo::AfterCommit) {
        echo(tabs, cx);
    }
    advance(cx, PAUSE);
}

fn assert_no_conflict(tabs: &Entity<LaunchSubTabs>, cx: &mut TestAppContext) {
    let merged = tabs.read_with(cx, chip::read);
    assert_ne!(merged.status.label, "External profile change", "{merged:?}");
    assert_eq!(merged.status.label, "Saved automatically");
}

fn optimizations_twice(when: Echo, cx: &mut TestAppContext) {
    let fake = fake_with_catalog();
    let tabs = super::tabs_with(&fake, cx);
    tabs.update(cx, |t, cx| {
        t.sync_profile(
            super::profile(
                "alpha",
                crosshook_view_model::launch::LaunchMethod::ProtonRun,
                "",
            ),
            cx,
        );
    });
    cx.run_until_parked();
    let tab = tabs.read_with(cx, |t, _| t.optimizations().clone());
    fake.0.borrow_mut().hold = true;
    tab.update(cx, |tab, cx| tab.toggle("hud", true, cx));
    commit_first_edit(&fake, &tabs, when, cx);

    tab.update(cx, |tab, cx| tab.toggle("cursor", true, cx));
    advance(cx, PAST_DEBOUNCE);

    assert!(!tab.read_with(cx, |tab, _| tab.conflict()), "{when:?}");
    let saves: Vec<Vec<String>> = fake
        .0
        .borrow()
        .optimization_saves
        .iter()
        .map(|(_, record)| record.enabled_option_ids.clone())
        .collect();
    assert_eq!(saves, [ids(&["hud"]), ids(&["hud", "cursor"])], "{when:?}");
    assert_no_conflict(&tabs, cx);
}

#[gpui::test]
fn a_second_optimization_toggle_saves_when_the_echo_lands_during_the_write(
    cx: &mut TestAppContext,
) {
    optimizations_twice(Echo::DuringWrite, cx);
}

#[gpui::test]
fn a_second_optimization_toggle_saves_when_the_echo_lands_after_the_commit(
    cx: &mut TestAppContext,
) {
    optimizations_twice(Echo::AfterCommit, cx);
}

fn gamescope_twice(when: Echo, cx: &mut TestAppContext) {
    let fake = gamescope::fake_with_gamescope();
    let (tabs, tab) = gamescope::open(&fake, cx);
    fake.0.borrow_mut().hold = true;
    tab.update(cx, |tab, cx| {
        tab.set_flag(GamescopeFlag::Fullscreen, true, cx);
    });
    commit_first_edit(&fake, &tabs, when, cx);

    tab.update(cx, |tab, cx| {
        tab.set_flag(GamescopeFlag::GrabCursor, true, cx);
    });
    advance(cx, PAST_DEBOUNCE);

    assert!(!tab.read_with(cx, |tab, _| tab.conflict()), "{when:?}");
    let saves: Vec<GamescopeRecord> = fake
        .0
        .borrow()
        .gamescope_saves
        .iter()
        .map(|(_, record)| record.clone())
        .collect();
    assert_eq!(saves.len(), 2, "{when:?}");
    // The second write keeps the first edit: it is built on the committed base.
    assert!(saves[1].fullscreen && saves[1].grab_cursor, "{when:?}");
    assert_eq!(fake.0.borrow().gamescope["alpha"], saves[1]);
    assert_no_conflict(&tabs, cx);
}

#[gpui::test]
fn a_second_gamescope_edit_saves_when_the_echo_lands_during_the_write(cx: &mut TestAppContext) {
    gamescope_twice(Echo::DuringWrite, cx);
}

#[gpui::test]
fn a_second_gamescope_edit_saves_when_the_echo_lands_after_the_commit(cx: &mut TestAppContext) {
    gamescope_twice(Echo::AfterCommit, cx);
}

/// The other side of the fix: after the tab's own committed write, a real
/// outside change to the file still refuses the next write and raises the
/// conflict, instead of being overwritten.
#[gpui::test]
fn an_outside_change_after_an_own_write_still_raises_the_conflict(cx: &mut TestAppContext) {
    let fake = gamescope::fake_with_gamescope();
    let (tabs, tab) = gamescope::open(&fake, cx);
    fake.0.borrow_mut().hold = true;
    tab.update(cx, |tab, cx| {
        tab.set_flag(GamescopeFlag::Fullscreen, true, cx);
    });
    commit_first_edit(&fake, &tabs, Echo::AfterCommit, cx);
    assert_no_conflict(&tabs, cx);

    // Another program edits the file; no echo reaches the tab.
    fake.0
        .borrow_mut()
        .gamescope
        .get_mut("alpha")
        .expect("the committed record")
        .hdr_enabled = true;
    tab.update(cx, |tab, cx| {
        tab.set_flag(GamescopeFlag::GrabCursor, true, cx);
    });
    advance(cx, PAST_DEBOUNCE);

    assert!(tab.read_with(cx, |tab, _| tab.conflict()));
    assert_eq!(
        fake.0.borrow().gamescope_saves.len(),
        1,
        "nothing overwrote it"
    );
    assert!(fake.0.borrow().gamescope["alpha"].hdr_enabled);
}

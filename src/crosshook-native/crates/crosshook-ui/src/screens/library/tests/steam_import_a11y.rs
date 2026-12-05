//! Import from Steam for screen readers (YAN-3124): the dialog's status lines carry their text
//! as the accessible name, and every stage is spoken through the shell's announcer (Classic
//! renders them as `role="status"` live regions).

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use crosshook_view_model::library::steam_import::{SteamImportStage, SCANNING_TEXT};
use crosshook_view_model::{ServiceError, ServiceErrorKind};
use crosshook_widgets::overlay::{Announcer, Politeness};
use gpui::{accesskit::Role, Entity, TestAppContext, VisualTestContext};

use super::steam_import::{dialog_prefix, open_with, press, stage, SteamFake, TOOLBAR};
use super::{focus, library_backend, screen};
use crate::screens::a11y_names::{named, recorded};
use crate::screens::library::steam_import::{row_suffix, CLEAR_ALL, CONFIRM};
use crate::shell::Shell;

const SCANNING: &str = "library.steam-import.scanning";
const SELECTED: &str = "library.steam-import.selected";
const IMPORTING: &str = "library.steam-import.importing";
const SUMMARY: &str = "library.steam-import.summary";

/// What the Library said, in order.
#[derive(Clone, Default)]
struct Recording(Rc<RefCell<Vec<(String, Politeness)>>>);

impl Announcer for Recording {
    fn announce(&self, message: &str, politeness: Politeness, _: &mut gpui::App) {
        self.0.borrow_mut().push((message.to_owned(), politeness));
    }
}

impl Recording {
    fn said(&self) -> Vec<(String, Politeness)> {
        self.0.borrow().clone()
    }
}

fn polite(text: &str) -> (String, Politeness) {
    (text.to_owned(), Politeness::Polite)
}

/// Opens the shell with `fake`, swaps the Library's announcer for a recording one, and opens
/// the dialog from the toolbar.
fn open_recorded(
    cx: &mut TestAppContext,
    fake: SteamFake,
) -> (Entity<Shell>, &mut VisualTestContext, Recording) {
    let (view, cx, _) = open_with(cx, library_backend(), fake);
    let recording = Recording::default();
    let announcer: Rc<dyn Announcer> = Rc::new(recording.clone());
    screen(&view, cx).update(cx, |screen, _| screen.set_announcer(announcer));
    focus(&view, cx, TOOLBAR);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    (view, cx, recording)
}

#[gpui::test]
fn the_status_lines_are_named_after_their_text(cx: &mut TestAppContext) {
    cx.update(crate::a11y_support::record);
    let fake = SteamFake::default();
    fake.0.borrow_mut().hold_import = true;
    let (view, cx, _) = open_recorded(cx, fake.clone());

    assert_eq!(
        named(&recorded(cx), SELECTED),
        (Role::Status, "3 of 3 selected".to_owned())
    );
    let prefix = dialog_prefix(&view, cx);
    assert!(press(&view, cx, &prefix, &row_suffix("9999030")));
    assert_eq!(
        named(&recorded(cx), SELECTED),
        (Role::Status, "2 of 3 selected".to_owned()),
        "the name follows a toggle"
    );

    assert!(press(&view, cx, &prefix, CONFIRM));
    assert_eq!(stage(&view, cx), SteamImportStage::Importing);
    assert_eq!(
        named(&recorded(cx), IMPORTING),
        (Role::Status, "Importing 2 games\u{2026}".to_owned())
    );

    let held = fake.0.borrow_mut().held.take().expect("a held import");
    held.send(Ok(
        crosshook_view_model::library::steam_import::SteamImportResult {
            imported: Vec::new(),
            skipped: 2,
            failed: Vec::new(),
        },
    ))
    .unwrap();
    cx.run_until_parked();
    assert_eq!(
        named(&recorded(cx), SUMMARY),
        (
            Role::Status,
            "Created 0 profiles, skipped 2, failed 0.".to_owned()
        )
    );
}

#[gpui::test]
fn the_scanning_line_is_named_after_its_text(cx: &mut TestAppContext) {
    cx.update(crate::a11y_support::record);
    let fake = SteamFake::default();
    fake.0.borrow_mut().hold_scan = true;
    let (view, cx, _) = open_recorded(cx, fake);
    assert_eq!(stage(&view, cx), SteamImportStage::Scanning);
    assert_eq!(
        named(&recorded(cx), SCANNING),
        (Role::Status, SCANNING_TEXT.to_owned())
    );
}

#[gpui::test]
fn every_stage_and_selection_change_is_announced_politely(cx: &mut TestAppContext) {
    let fake = SteamFake::default();
    let (view, cx, recording) = open_recorded(cx, fake);
    let prefix = dialog_prefix(&view, cx);
    assert!(press(&view, cx, &prefix, &row_suffix("9999030")));
    assert!(press(&view, cx, &prefix, CLEAR_ALL));
    assert!(press(&view, cx, &prefix, &row_suffix("9999010")));
    assert!(press(&view, cx, &prefix, CONFIRM));
    assert_eq!(stage(&view, cx), SteamImportStage::Results);

    assert_eq!(
        recording.said(),
        [
            polite(SCANNING_TEXT),
            polite("3 of 3 selected"),
            polite("2 of 3 selected"),
            polite("0 of 3 selected"),
            polite("1 of 3 selected"),
            polite("Importing 1 game\u{2026}"),
            polite("Created 1 profile, skipped 0, failed 0."),
        ]
    );

    // Closing is silent; reopening speaks the scan again.
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(stage(&view, cx), SteamImportStage::Idle);
    assert_eq!(recording.said().len(), 7, "closing says nothing");
    focus(&view, cx, TOOLBAR);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        recording.said()[7..],
        [polite(SCANNING_TEXT), polite("3 of 3 selected")]
    );
}

#[gpui::test]
fn a_failed_scan_is_announced_assertively(cx: &mut TestAppContext) {
    let fake = SteamFake::default();
    fake.0.borrow_mut().scans.push_back(Err(ServiceError::new(
        ServiceErrorKind::Internal,
        "scan task failed",
    )));
    let (_, _, recording) = open_recorded(cx, fake);
    assert_eq!(
        recording.said(),
        [
            polite(SCANNING_TEXT),
            ("scan task failed".to_owned(), Politeness::Assertive),
        ]
    );
}

#[gpui::test]
fn a_failed_import_announces_its_error_and_then_the_count_again(cx: &mut TestAppContext) {
    let fake = SteamFake::default();
    fake.0.borrow_mut().hold_import = true;
    let (view, cx, recording) = open_recorded(cx, fake.clone());
    let prefix = dialog_prefix(&view, cx);
    assert!(press(&view, cx, &prefix, CONFIRM));
    let held = fake.0.borrow_mut().held.take().expect("a held import");
    held.send(Err(ServiceError::new(
        ServiceErrorKind::Unavailable,
        "profile store is unavailable",
    )))
    .unwrap();
    cx.run_until_parked();
    assert!(press(&view, cx, &prefix, &row_suffix("9999030")));

    assert_eq!(
        recording.said()[2..],
        [
            polite("Importing 3 games\u{2026}"),
            (
                "profile store is unavailable".to_owned(),
                Politeness::Assertive
            ),
            polite("3 of 3 selected"),
            polite("2 of 3 selected"),
        ]
    );
}

/// Rapid toggles through the shell's own announcer leave no backlog: the polite region shows
/// one message per interval and keeps only the newest waiting one.
#[gpui::test]
fn rapid_toggles_speak_only_the_latest_count(cx: &mut TestAppContext) {
    let (view, cx, _) = open_with(cx, library_backend(), SteamFake::default());
    focus(&view, cx, TOOLBAR);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let prefix = dialog_prefix(&view, cx);
    for app_id in ["9999020", "9999030", "9999010"] {
        assert!(press(&view, cx, &prefix, &row_suffix(app_id)));
    }
    let shown = |view: &Entity<Shell>, cx: &mut VisualTestContext| {
        view.read_with(cx, Shell::polite_announcement)
    };
    assert_eq!(
        shown(&view, cx).as_deref(),
        Some(SCANNING_TEXT),
        "the burst waits for the interval"
    );
    cx.executor().advance_clock(Duration::from_millis(600));
    cx.run_until_parked();
    assert_eq!(
        shown(&view, cx).as_deref(),
        Some("0 of 3 selected"),
        "only the newest count is spoken"
    );
    cx.executor().advance_clock(Duration::from_millis(600));
    cx.run_until_parked();
    assert_eq!(
        shown(&view, cx).as_deref(),
        Some("0 of 3 selected"),
        "nothing older was left queued"
    );
}

/// The shell wires its own announcer into the Library: the summary reaches the window's polite
/// live region once the region's rate limit lets the queued message through.
#[gpui::test]
fn the_shell_announcer_speaks_the_summary(cx: &mut TestAppContext) {
    let (view, cx, _) = open_with(cx, library_backend(), SteamFake::default());
    focus(&view, cx, TOOLBAR);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let prefix = dialog_prefix(&view, cx);
    assert!(press(&view, cx, &prefix, CONFIRM));
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert_eq!(
        view.read_with(cx, Shell::polite_announcement),
        Some("Created 3 profiles, skipped 0, failed 0.".to_owned())
    );
}

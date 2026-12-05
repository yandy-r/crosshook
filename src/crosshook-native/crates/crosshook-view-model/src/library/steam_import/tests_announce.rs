//! `SteamImportModel::announcement`: the status a screen reader hears at each stage
//! (YAN-3124), the text Classic's `role="status"` line holds. Errors are `error()`.

use crate::testing::Script;
use crate::ServiceErrorKind;

use super::tests::{error, fixture, ids, reviewing};
use super::{
    SteamImportEffect as E, SteamImportFailure, SteamImportIntent as I, SteamImportModel,
    SteamImportResult, SteamImportedProfile, SteamScan, NO_GAMES_FOUND, SCANNING_TEXT,
};

fn said(text: &str) -> Option<String> {
    Some(text.to_owned())
}

fn uncheck(app_id: &str) -> I {
    I::SetChecked {
        app_id: app_id.to_owned(),
        checked: false,
    }
}

#[test]
fn a_closed_dialog_announces_nothing() {
    assert_eq!(SteamImportModel::new().announcement(), None);
    reviewing(fixture())
        .step(I::Close, [])
        .assert_state(|m| assert_eq!(m.announcement(), None))
        .into_inner();
}

#[test]
fn each_stage_announces_its_status() {
    Script::new(SteamImportModel::new())
        .step(I::Open, [E::Scan { request: 1 }])
        .assert_state(|m| assert_eq!(m.announcement(), said(SCANNING_TEXT)))
        .step(
            I::Scanned {
                request: 1,
                result: Ok(fixture()),
            },
            [],
        )
        .assert_state(|m| assert_eq!(m.announcement(), said("3 of 3 selected")))
        .step(uncheck("9999030"), [])
        .assert_state(|m| assert_eq!(m.announcement(), said("2 of 3 selected")))
        .step(
            I::ConfirmImport,
            [E::Import {
                request: 2,
                app_ids: ids(&["9999020", "9999010"]),
            }],
        )
        .assert_state(|m| assert_eq!(m.announcement(), said("Importing 2 games\u{2026}")))
        .step(
            I::Imported {
                request: 2,
                result: Ok(SteamImportResult {
                    imported: vec![SteamImportedProfile {
                        app_id: "9999010".to_owned(),
                        profile_name: "synthetic-odyssey".to_owned(),
                    }],
                    skipped: 1,
                    failed: Vec::new(),
                }),
            },
            [],
        )
        .assert_state(|m| {
            assert_eq!(
                m.announcement(),
                said("Created 1 profile, skipped 1, failed 0.")
            );
        })
        .into_inner();
}

#[test]
fn an_empty_scan_announces_why_there_is_nothing_to_import() {
    reviewing(SteamScan::default())
        .assert_state(|m| assert_eq!(m.announcement(), said(NO_GAMES_FOUND)))
        .into_inner();
}

#[test]
fn a_failed_scan_has_no_status_only_its_error() {
    Script::new(SteamImportModel::new())
        .step(I::Open, [E::Scan { request: 1 }])
        .step(
            I::Scanned {
                request: 1,
                result: Err(error(ServiceErrorKind::Internal, "scan task failed")),
            },
            [],
        )
        .assert_state(|m| {
            assert_eq!(m.announcement(), None);
            assert_eq!(m.error(), Some("scan task failed"));
        })
        .into_inner();
}

#[test]
fn after_a_failed_import_the_count_is_still_announced() {
    reviewing(fixture())
        .step(
            I::ConfirmImport,
            [E::Import {
                request: 2,
                app_ids: ids(&["9999020", "9999030", "9999010"]),
            }],
        )
        .step(
            I::Imported {
                request: 2,
                result: Err(error(ServiceErrorKind::Unavailable, "invalid Steam App ID")),
            },
            [],
        )
        .assert_state(|m| {
            assert_eq!(m.error(), Some("invalid Steam App ID"));
            assert_eq!(m.announcement(), said("3 of 3 selected"));
        })
        .step(uncheck("9999020"), [])
        .assert_state(|m| {
            assert_eq!(
                m.announcement(),
                said("2 of 3 selected"),
                "the kept error does not mask the count"
            );
        })
        .into_inner();
}

#[test]
fn the_alert_is_the_error_or_the_per_game_failures() {
    reviewing(fixture())
        .assert_state(|m| assert_eq!(m.alert(), None))
        .step(
            I::ConfirmImport,
            [E::Import {
                request: 2,
                app_ids: ids(&["9999020", "9999030", "9999010"]),
            }],
        )
        .step(
            I::Imported {
                request: 2,
                result: Ok(SteamImportResult {
                    imported: Vec::new(),
                    skipped: 0,
                    failed: vec![
                        SteamImportFailure {
                            app_id: "9999020".to_owned(),
                            error: "profile already exists".to_owned(),
                        },
                        SteamImportFailure {
                            app_id: "42".to_owned(),
                            error: "invalid Steam App ID".to_owned(),
                        },
                    ],
                }),
            },
            [],
        )
        .assert_state(|m| {
            assert_eq!(m.error(), None);
            assert_eq!(
                m.alert().as_deref(),
                Some("Dev Arena: profile already exists. 42: invalid Steam App ID."),
                "per-game failures are alerts, as Classic's role=\"alert\" rows"
            );
        })
        .into_inner();
    Script::new(SteamImportModel::new())
        .step(I::Open, [E::Scan { request: 1 }])
        .step(
            I::Scanned {
                request: 1,
                result: Err(error(ServiceErrorKind::Internal, "scan task failed")),
            },
            [],
        )
        .assert_state(|m| assert_eq!(m.alert().as_deref(), Some("scan task failed")))
        .into_inner();
}

#[test]
fn a_failure_that_already_ends_a_sentence_is_not_read_with_a_double_period() {
    // The app's save error is a full sentence ("Could not save the profile."); found by
    // Orca on g7 (YAN-3117), which read "profile.." for every failed game.
    reviewing(fixture())
        .step(
            I::ConfirmImport,
            [E::Import {
                request: 2,
                app_ids: ids(&["9999020", "9999030", "9999010"]),
            }],
        )
        .step(
            I::Imported {
                request: 2,
                result: Ok(SteamImportResult {
                    imported: Vec::new(),
                    skipped: 0,
                    failed: vec![
                        SteamImportFailure {
                            app_id: "9999020".to_owned(),
                            error: "Could not save the profile.".to_owned(),
                        },
                        SteamImportFailure {
                            app_id: "42".to_owned(),
                            error: "invalid Steam App ID".to_owned(),
                        },
                    ],
                }),
            },
            [],
        )
        .assert_state(|m| {
            assert_eq!(
                m.alert().as_deref(),
                Some("Dev Arena: Could not save the profile. 42: invalid Steam App ID.")
            );
        })
        .into_inner();
}

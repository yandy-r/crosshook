//! `SteamImportModel::announcement`: what a screen reader hears at each stage (YAN-3124), the
//! text Classic's `role="status"` and `role="alert"` regions hold.

use crate::testing::Script;
use crate::ServiceErrorKind;

use super::tests::{error, fixture, ids, reviewing};
use super::{
    SteamImportAnnouncement as A, SteamImportEffect as E, SteamImportIntent as I, SteamImportModel,
    SteamImportResult, SteamImportedProfile, SteamScan, NO_GAMES_FOUND, SCANNING_TEXT,
};

fn polite(text: &str) -> Option<A> {
    Some(A::polite(text))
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
fn each_stage_announces_its_status_politely() {
    Script::new(SteamImportModel::new())
        .step(I::Open, [E::Scan { request: 1 }])
        .assert_state(|m| assert_eq!(m.announcement(), polite(SCANNING_TEXT)))
        .step(
            I::Scanned {
                request: 1,
                result: Ok(fixture()),
            },
            [],
        )
        .assert_state(|m| assert_eq!(m.announcement(), polite("3 of 3 selected")))
        .step(
            I::SetChecked {
                app_id: "9999030".to_owned(),
                checked: false,
            },
            [],
        )
        .assert_state(|m| assert_eq!(m.announcement(), polite("2 of 3 selected")))
        .step(
            I::ConfirmImport,
            [E::Import {
                request: 2,
                app_ids: ids(&["9999020", "9999010"]),
            }],
        )
        .assert_state(|m| assert_eq!(m.announcement(), polite("Importing 2 games\u{2026}")))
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
                polite("Created 1 profile, skipped 1, failed 0.")
            );
        })
        .into_inner();
}

#[test]
fn an_empty_scan_announces_why_there_is_nothing_to_import() {
    reviewing(SteamScan::default())
        .assert_state(|m| assert_eq!(m.announcement(), polite(NO_GAMES_FOUND)))
        .into_inner();
}

#[test]
fn errors_are_announced_assertively() {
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
            assert_eq!(m.announcement(), Some(A::assertive("scan task failed")));
        })
        .into_inner();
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
            assert_eq!(
                m.announcement(),
                Some(A::assertive("invalid Steam App ID")),
                "a failed import speaks its error, not the kept selection"
            );
        })
        .into_inner();
}

//! `SteamImportModel` against Classic `useSteamImportFlow.ts`,
//! `useSteamLibraryImport.ts` and `SteamImportModal.test.tsx`, on the Classic
//! mock library (`src/lib/mocks/handlers/steam-library.ts`), with the stale
//! answer and close-lock cases made explicit.

use crate::testing::Script;
use crate::{ServiceError, ServiceErrorKind, ViewModel};

use super::{
    SteamGame, SteamImportEffect as E, SteamImportFailure, SteamImportIntent as I,
    SteamImportModel, SteamImportResult, SteamImportStage as S, SteamImportedProfile, SteamScan,
    SteamSkipReason, SteamSkippedApp, NO_GAMES_FOUND, NO_IMPORTABLE_GAMES,
};

pub(super) fn game(app_id: &str, name: &str, exe: bool, proton: bool) -> SteamGame {
    SteamGame {
        app_id: app_id.to_owned(),
        name: name.to_owned(),
        existing_profile: None,
        has_executable: exe,
        has_proton: proton,
    }
}

/// Classic's mock library: three games in scan order and two skipped apps.
pub(super) fn fixture() -> SteamScan {
    SteamScan {
        games: vec![
            game("9999020", "Dev Arena", false, true),
            game("9999030", "Mock Racer", true, false),
            game("9999010", "Synthetic Odyssey", true, true),
        ],
        skipped: vec![
            SteamSkippedApp {
                app_id: "9999040".to_owned(),
                name: "Synthetic Redistributables".to_owned(),
                reason: SteamSkipReason::Tool,
            },
            SteamSkippedApp {
                app_id: "9999050".to_owned(),
                name: "Native Penguin".to_owned(),
                reason: SteamSkipReason::NativeLinux,
            },
        ],
        diagnostics: Vec::new(),
    }
}

/// The fixture with Mock Racer already imported as `mock-racer`.
fn with_one_imported() -> SteamScan {
    let mut scan = fixture();
    scan.games[1].existing_profile = Some("mock-racer".to_owned());
    scan
}

pub(super) fn error(kind: ServiceErrorKind, message: &str) -> ServiceError {
    ServiceError::new(kind, message)
}

/// A model on the review of `scan` (scan request 1).
pub(super) fn reviewing(scan: SteamScan) -> Script<SteamImportModel> {
    Script::new(SteamImportModel::new())
        .step(I::Open, [E::Scan { request: 1 }])
        .step(
            I::Scanned {
                request: 1,
                result: Ok(scan),
            },
            [],
        )
}

pub(super) fn ids(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_owned()).collect()
}

#[test]
fn open_scans_and_a_finished_scan_selects_every_new_game() {
    Script::new(SteamImportModel::new())
        .step(I::Open, [E::Scan { request: 1 }])
        .assert_state(|m| {
            assert_eq!(m.stage(), S::Scanning);
            assert!(m.dialog_open());
            assert!(m.can_close(), "Cancel works while scanning");
            assert!(!m.can_import());
            assert!(!m.shows_review());
        })
        .step(I::Open, [])
        .step(
            I::Scanned {
                request: 1,
                result: Ok(with_one_imported()),
            },
            [],
        )
        .assert_state(|m| {
            assert_eq!(m.stage(), S::Reviewing);
            assert_eq!(m.selected_ids(), ids(&["9999020", "9999010"]));
            assert_eq!(m.selection_text(), "2 of 2 selected");
            assert_eq!(
                m.counts_text().as_deref(),
                Some("3 games found \u{b7} 1 already imported")
            );
            assert!(!m.can_toggle("9999030"), "an imported row is locked");
            assert_eq!(m.import_button_label(), "Import 2 games");
            assert_eq!(m.skipped_label(), "Skipped (2)");
        })
        .into_inner();
}

#[test]
fn rows_select_all_and_clear_all_follow_classic() {
    reviewing(fixture())
        .step(I::ClearAll, [])
        .assert_state(|m| {
            assert_eq!(m.selected_count(), 0);
            assert!(!m.can_import(), "Import is disabled at zero");
            assert!(!m.can_clear_all());
            assert!(m.can_select_all());
            assert_eq!(m.import_button_label(), "Import 0 games");
        })
        .step(
            I::SetChecked {
                app_id: "9999010".to_owned(),
                checked: true,
            },
            [],
        )
        .assert_state(|m| assert_eq!(m.import_button_label(), "Import 1 game"))
        .step(I::SelectAll, [])
        .assert_state(|m| {
            assert_eq!(m.selected_count(), 3);
            assert!(!m.can_select_all());
        })
        .step(
            I::SetChecked {
                app_id: "9999030".to_owned(),
                checked: false,
            },
            [],
        )
        .assert_state(|m| assert_eq!(m.selected_ids(), ids(&["9999020", "9999010"])))
        .into_inner();
}

#[test]
fn imported_or_unknown_rows_never_join_the_selection() {
    reviewing(with_one_imported())
        .step(
            I::SetChecked {
                app_id: "9999030".to_owned(),
                checked: true,
            },
            [],
        )
        .step(
            I::SetChecked {
                app_id: "1".to_owned(),
                checked: true,
            },
            [],
        )
        .step(I::SelectAll, [])
        .assert_state(|m| {
            assert!(!m.is_checked("9999030"));
            assert!(!m.is_checked("1"));
            assert_eq!(m.selected_count(), 2);
        })
        .into_inner();
}

#[test]
fn import_sends_the_selection_in_scan_order_and_shows_the_summary() {
    reviewing(fixture())
        .step(I::ClearAll, [])
        .step(
            I::SetChecked {
                app_id: "9999010".to_owned(),
                checked: true,
            },
            [],
        )
        .step(
            I::SetChecked {
                app_id: "9999020".to_owned(),
                checked: true,
            },
            [],
        )
        .step(
            I::ConfirmImport,
            [E::Import {
                request: 2,
                app_ids: ids(&["9999020", "9999010"]),
            }],
        )
        .assert_state(|m| {
            assert_eq!(m.stage(), S::Importing);
            assert_eq!(m.import_button_label(), "Importing\u{2026}");
            assert_eq!(m.importing_text(), "Importing 2 games\u{2026}");
            assert!(!m.can_close(), "no cancel while importing");
            assert!(!m.can_toggle("9999010"), "the selection is frozen");
        })
        .step(I::ConfirmImport, [])
        .step(I::Close, [])
        .step(
            I::Imported {
                request: 2,
                result: Ok(SteamImportResult {
                    imported: vec![SteamImportedProfile {
                        app_id: "9999010".to_owned(),
                        profile_name: "synthetic-odyssey".to_owned(),
                    }],
                    skipped: 0,
                    failed: vec![SteamImportFailure {
                        app_id: "9999020".to_owned(),
                        error: "profile could not be saved".to_owned(),
                    }],
                }),
            },
            [],
        )
        .assert_state(|m| {
            assert_eq!(m.stage(), S::Results);
            let summary = m.summary().expect("a summary");
            assert_eq!(summary.line, "Created 1 profile, skipped 0, failed 1.");
            assert_eq!(
                summary.imported,
                [(
                    "Synthetic Odyssey".to_owned(),
                    "synthetic-odyssey".to_owned()
                )]
            );
            assert_eq!(
                summary.failed,
                [(
                    "Dev Arena".to_owned(),
                    "profile could not be saved".to_owned()
                )]
            );
            assert!(m.can_close());
        })
        .step(I::Close, [])
        .assert_state(|m| {
            assert_eq!(m.stage(), S::Idle);
            assert!(m.games().is_empty() && m.result().is_none());
        })
        .into_inner();
}

#[test]
fn summary_pluralizes_and_falls_back_to_the_app_id() {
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
                    imported: vec![
                        SteamImportedProfile {
                            app_id: "9999010".to_owned(),
                            profile_name: "synthetic-odyssey".to_owned(),
                        },
                        SteamImportedProfile {
                            app_id: "42".to_owned(),
                            profile_name: "steam-42".to_owned(),
                        },
                    ],
                    skipped: 1,
                    failed: Vec::new(),
                }),
            },
            [],
        )
        .assert_state(|m| {
            let summary = m.summary().expect("a summary");
            assert_eq!(summary.line, "Created 2 profiles, skipped 1, failed 0.");
            assert_eq!(summary.imported[1].0, "42");
        })
        .into_inner();
}

#[test]
fn a_failed_import_returns_to_the_review_with_the_selection_kept() {
    reviewing(fixture())
        .step(
            I::SetChecked {
                app_id: "9999030".to_owned(),
                checked: false,
            },
            [],
        )
        .step(
            I::ConfirmImport,
            [E::Import {
                request: 2,
                app_ids: ids(&["9999020", "9999010"]),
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
            assert_eq!(m.stage(), S::Reviewing);
            assert_eq!(m.error(), Some("invalid Steam App ID"));
            assert_eq!(m.selected_ids(), ids(&["9999020", "9999010"]));
            assert!(m.can_import(), "the user can retry");
        })
        .step(
            I::ConfirmImport,
            [E::Import {
                request: 3,
                app_ids: ids(&["9999020", "9999010"]),
            }],
        )
        .assert_state(|m| assert_eq!(m.error(), None, "a retry clears the error"))
        .into_inner();
}

#[test]
fn a_failed_scan_shows_its_error_and_can_only_close() {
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
            assert_eq!(m.stage(), S::Reviewing);
            assert_eq!(m.error(), Some("scan task failed"));
            assert!(!m.shows_review());
            assert!(!m.can_import());
            assert_eq!(m.empty_text(), None);
            assert!(m.can_close());
        })
        .step(I::Close, [])
        .assert_state(|m| {
            assert_eq!(m.stage(), S::Idle);
            assert_eq!(m.error(), None, "reopening starts clean");
        })
        .into_inner();
}

#[test]
fn a_cancelled_answer_shows_nothing() {
    let model = Script::new(SteamImportModel::new())
        .step(I::Open, [E::Scan { request: 1 }])
        .step(
            I::Scanned {
                request: 1,
                result: Err(error(ServiceErrorKind::Cancelled, "cancelled")),
            },
            [],
        )
        .into_inner();
    assert_eq!(model.error(), None);
}

#[test]
fn empty_scans_say_why_there_is_nothing_to_import() {
    let nothing = SteamScan {
        diagnostics: vec!["Unable to read libraryfolders.vdf".to_owned()],
        ..SteamScan::default()
    };
    reviewing(nothing)
        .assert_state(|m| {
            assert_eq!(m.empty_text(), Some(NO_GAMES_FOUND));
            assert_eq!(m.counts_text(), None);
            assert_eq!(m.diagnostics(), ["Unable to read libraryfolders.vdf"]);
            assert!(!m.can_import());
        })
        .into_inner();
    let only_skipped = SteamScan {
        games: Vec::new(),
        ..fixture()
    };
    reviewing(only_skipped)
        .assert_state(|m| {
            assert_eq!(m.empty_text(), Some(NO_IMPORTABLE_GAMES));
        })
        .into_inner();
}

#[test]
fn answers_from_a_closed_dialog_or_another_request_are_ignored() {
    Script::new(SteamImportModel::new())
        .step(I::Open, [E::Scan { request: 1 }])
        .step(I::Close, [])
        .step(I::Open, [E::Scan { request: 2 }])
        .step(
            I::Scanned {
                request: 1,
                result: Ok(fixture()),
            },
            [],
        )
        .assert_state(|m| {
            assert_eq!(
                m.stage(),
                S::Scanning,
                "the closed dialog's scan is dropped"
            );
        })
        .step(
            I::Scanned {
                request: 2,
                result: Ok(fixture()),
            },
            [],
        )
        .step(
            I::Scanned {
                request: 2,
                result: Ok(SteamScan::default()),
            },
            [],
        )
        .assert_state(|m| assert_eq!(m.games().len(), 3, "a duplicate answer is ignored"))
        .step(
            I::Imported {
                request: 2,
                result: Ok(SteamImportResult::default()),
            },
            [],
        )
        .assert_state(|m| assert_eq!(m.stage(), S::Reviewing))
        .into_inner();
}

#[test]
fn closed_or_scanning_dialogs_ignore_the_review_intents() {
    let mut model = SteamImportModel::new();
    for intent in [
        I::SelectAll,
        I::ClearAll,
        I::ConfirmImport,
        I::Close,
        I::SetChecked {
            app_id: "9999010".to_owned(),
            checked: true,
        },
    ] {
        assert!(model.reduce(intent).is_empty());
    }
    assert_eq!(model.stage(), S::Idle);
    assert_eq!(model.reduce(I::Open), [E::Scan { request: 1 }]);
    assert!(model.reduce(I::ConfirmImport).is_empty());
    assert!(model.reduce(I::SelectAll).is_empty());
    assert_eq!(model.selected_count(), 0);
}

#[test]
fn row_texts_match_classic() {
    let scan = with_one_imported();
    assert_eq!(
        scan.games[0].executable_text(),
        "Executable needs selection"
    );
    assert_eq!(scan.games[0].proton_text(), "Proton found");
    assert_eq!(scan.games[2].executable_text(), "Executable detected");
    assert_eq!(scan.games[1].proton_text(), "Proton not found");
    assert_eq!(
        scan.games[1].existing_text().as_deref(),
        Some("Already imported as mock-racer")
    );
    assert_eq!(
        scan.games[1].description(),
        "App ID 9999030. Already imported as mock-racer"
    );
    assert_eq!(
        scan.games[0].description(),
        "App ID 9999020. Executable needs selection. Proton found"
    );
    let labels: Vec<_> = [
        SteamSkipReason::Tool,
        SteamSkipReason::NativeLinux,
        SteamSkipReason::NotFullyInstalled,
        SteamSkipReason::InvalidManifest,
        SteamSkipReason::Duplicate,
    ]
    .map(SteamSkipReason::label)
    .into();
    assert_eq!(
        labels,
        [
            "Steam tool or runtime",
            "Native Linux game",
            "Not fully installed",
            "Unreadable manifest",
            "Duplicate install",
        ]
    );
}

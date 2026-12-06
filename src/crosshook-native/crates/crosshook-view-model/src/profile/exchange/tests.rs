use std::path::PathBuf;

use super::*;
use crate::{ServiceError, ServiceErrorKind};

fn start(
    vm: &mut ProfileExchange<PathBuf>,
    action: ExchangeAction,
    profile: Option<&str>,
) -> Vec<ExchangeEffect<PathBuf>> {
    vm.reduce(ExchangeIntent::Start {
        action,
        profile: profile.map(str::to_owned),
    })
}

fn review(name_taken: bool) -> LegacyReview {
    LegacyReview {
        path: PathBuf::from("/home/deck/old/elden-ring.profile"),
        name: "elden-ring".into(),
        rows: vec![("Game".into(), "/games/er.exe".into())],
        name_taken,
        fingerprint: 7,
    }
}

fn io(message: &str) -> ServiceError {
    ServiceError::new(ServiceErrorKind::Io, message)
}

#[test]
fn toml_export_picks_a_save_path_then_exports_and_offers_the_folder() {
    let mut vm = ProfileExchange::<PathBuf>::new(true);
    let effects = start(&mut vm, ExchangeAction::ExportToml, Some("Elden Ring"));
    assert_eq!(
        effects,
        [ExchangeEffect::PickFile(PickSpec {
            title: "Export profile as TOML",
            kind: PickKind::Save {
                suggested_name: "elden-ring.toml".into()
            },
            filter_label: "TOML profile",
            extension: "toml",
        })]
    );
    assert_eq!(vm.busy(), Some(ExchangeAction::ExportToml));
    assert_eq!(vm.label(ExchangeAction::ExportToml), "Exporting…");

    let path = PathBuf::from("/var/tmp/elden-ring.toml");
    assert_eq!(
        vm.reduce(ExchangeIntent::Picked(path.clone(), SaveMode::CreateNew)),
        [ExchangeEffect::ExportToml {
            profile: "Elden Ring".into(),
            path: path.clone(),
            mode: SaveMode::CreateNew
        }]
    );
    assert!(
        vm.reduce(ExchangeIntent::Picked(path.clone(), SaveMode::CreateNew))
            .is_empty(),
        "one pick per flow"
    );
    let done = vm.reduce(ExchangeIntent::Finished(Ok(None)));
    assert_eq!(
        done,
        [ExchangeEffect::Notify(ExchangeNotice::Exported {
            action: ExchangeAction::ExportToml,
            path
        })]
    );
    assert_eq!(vm.busy(), None);
}

#[test]
fn community_export_suggests_classics_json_name() {
    let mut vm = ProfileExchange::<PathBuf>::default();
    let effects = start(&mut vm, ExchangeAction::ExportCommunity, Some("  ***  "));
    let ExchangeEffect::PickFile(spec) = &effects[0] else {
        panic!("{effects:?}");
    };
    assert_eq!(
        spec.kind,
        PickKind::Save {
            suggested_name: "community-profile.json".into()
        }
    );
    vm.reduce(ExchangeIntent::Picked(
        PathBuf::from("/tmp/x.json"),
        SaveMode::CreateNew,
    ));
    assert_eq!(
        vm.reduce(ExchangeIntent::Finished(Err(io(
            "could not write the file"
        )))),
        [ExchangeEffect::Notify(ExchangeNotice::Failed {
            action: ExchangeAction::ExportCommunity,
            message: "could not write the file".into()
        })]
    );
    assert_eq!(vm.busy(), None);
}

#[test]
fn suggested_names_match_classic() {
    assert_eq!(
        suggested_file_name("Elden Ring: GOTY!", "json"),
        "elden-ring-goty.json"
    );
    assert_eq!(suggested_file_name("--Ünï 2--", "toml"), "n-2.toml");
    assert_eq!(suggested_file_name("", "json"), "community-profile.json");
}

#[test]
fn a_cancelled_pick_ends_the_flow_quietly() {
    let mut vm = ProfileExchange::<PathBuf>::default();
    start(&mut vm, ExchangeAction::ImportLegacy, None);
    assert!(vm.reduce(ExchangeIntent::PickCancelled).is_empty());
    assert_eq!(vm.busy(), None);
    assert!(!start(&mut vm, ExchangeAction::ImportLegacy, None).is_empty());
}

#[test]
fn only_one_action_runs_at_a_time() {
    let mut vm = ProfileExchange::<PathBuf>::default();
    start(&mut vm, ExchangeAction::ExportToml, Some("a"));
    assert!(start(&mut vm, ExchangeAction::MarkKnownGood, Some("a")).is_empty());
    assert!(start(&mut vm, ExchangeAction::ExportToml, Some("a")).is_empty());
    assert_eq!(vm.busy(), Some(ExchangeAction::ExportToml));
}

#[test]
fn legacy_import_previews_reviews_then_imports() {
    let mut vm = ProfileExchange::<PathBuf>::default();
    let effects = start(&mut vm, ExchangeAction::ImportLegacy, None);
    assert!(matches!(
        &effects[..],
        [ExchangeEffect::PickFile(PickSpec {
            kind: PickKind::Open,
            extension: "profile",
            ..
        })]
    ));
    let path = review(false).path;
    assert_eq!(
        vm.reduce(ExchangeIntent::Picked(path.clone(), SaveMode::CreateNew)),
        [ExchangeEffect::PreviewLegacy(path.clone())]
    );
    assert_eq!(
        vm.reduce(ExchangeIntent::LegacyPreviewed(Ok(review(false)))),
        [ExchangeEffect::ReviewLegacy(review(false))]
    );
    assert_eq!(
        vm.reduce(ExchangeIntent::LegacyReviewed(true)),
        [ExchangeEffect::ImportLegacy {
            path,
            fingerprint: 7
        }]
    );
    assert_eq!(
        vm.reduce(ExchangeIntent::Finished(Ok(Some("elden-ring".into())))),
        [ExchangeEffect::Notify(ExchangeNotice::Imported {
            name: "elden-ring".into()
        })]
    );
}

#[test]
fn legacy_import_stops_on_a_taken_name_a_declined_review_or_a_bad_file() {
    let mut vm = ProfileExchange::<PathBuf>::default();
    start(&mut vm, ExchangeAction::ImportLegacy, None);
    vm.reduce(ExchangeIntent::Picked(
        review(true).path,
        SaveMode::CreateNew,
    ));
    let effects = vm.reduce(ExchangeIntent::LegacyPreviewed(Ok(review(true))));
    assert_eq!(
        effects,
        [ExchangeEffect::Notify(ExchangeNotice::NameTaken {
            name: "elden-ring".into()
        })]
    );
    assert!(matches!(&effects[0], ExchangeEffect::Notify(n) if n.is_error()));
    assert_eq!(vm.busy(), None);

    start(&mut vm, ExchangeAction::ImportLegacy, None);
    vm.reduce(ExchangeIntent::Picked(
        review(false).path,
        SaveMode::CreateNew,
    ));
    vm.reduce(ExchangeIntent::LegacyPreviewed(Ok(review(false))));
    assert!(vm.reduce(ExchangeIntent::LegacyReviewed(false)).is_empty());
    assert_eq!(vm.busy(), None);

    start(&mut vm, ExchangeAction::ImportLegacy, None);
    vm.reduce(ExchangeIntent::Picked(
        review(false).path,
        SaveMode::CreateNew,
    ));
    let error = ServiceError::validation("path", "choose a legacy .profile file");
    assert_eq!(
        vm.reduce(ExchangeIntent::LegacyPreviewed(Err(error))),
        [ExchangeEffect::Notify(ExchangeNotice::Failed {
            action: ExchangeAction::ImportLegacy,
            message: "choose a legacy .profile file".into()
        })]
    );
}

#[test]
fn known_good_runs_at_once_and_is_disabled_without_metadata_with_classic_text() {
    let mut vm = ProfileExchange::<PathBuf>::new(true);
    assert_eq!(
        start(&mut vm, ExchangeAction::MarkKnownGood, Some("game")),
        [ExchangeEffect::MarkKnownGood {
            profile: "game".into()
        }]
    );
    let done = vm.reduce(ExchangeIntent::Finished(Ok(None)));
    let ExchangeEffect::Notify(notice) = &done[0] else {
        panic!("{done:?}");
    };
    assert_eq!(notice.title(), "‘game’ marked known-good");

    let mut vm = ProfileExchange::<PathBuf>::new(false);
    assert_eq!(
        vm.disabled_reason(ExchangeAction::MarkKnownGood, true),
        Some(KNOWN_GOOD_UNAVAILABLE)
    );
    assert!(start(&mut vm, ExchangeAction::MarkKnownGood, Some("game")).is_empty());
    // Import and export keep working without metadata.
    assert_eq!(
        vm.disabled_reason(ExchangeAction::ImportLegacy, false),
        None
    );
    assert_eq!(vm.disabled_reason(ExchangeAction::ExportToml, true), None);
}

#[test]
fn profile_actions_need_a_saved_profile() {
    let mut vm = ProfileExchange::<PathBuf>::default();
    for action in [
        ExchangeAction::ExportToml,
        ExchangeAction::ExportCommunity,
        ExchangeAction::MarkKnownGood,
    ] {
        assert_eq!(vm.disabled_reason(action, false), Some(NEEDS_SAVED_PROFILE));
        assert!(start(&mut vm, action, Some(" ")).is_empty());
    }
}

#[test]
fn stray_results_are_ignored_when_idle() {
    let mut vm = ProfileExchange::<PathBuf>::default();
    assert!(vm
        .reduce(ExchangeIntent::Picked(
            PathBuf::from("/x"),
            SaveMode::CreateNew
        ))
        .is_empty());
    assert!(vm.reduce(ExchangeIntent::Finished(Ok(None))).is_empty());
    assert!(vm.reduce(ExchangeIntent::LegacyReviewed(true)).is_empty());
    assert!(vm
        .reduce(ExchangeIntent::LegacyPreviewed(Ok(review(false))))
        .is_empty());
    assert_eq!(vm, ProfileExchange::<PathBuf>::default());
}

#[test]
fn a_stray_pick_cancel_never_ends_a_known_good_flow() {
    let mut vm = ProfileExchange::<PathBuf>::default();
    start(&mut vm, ExchangeAction::MarkKnownGood, Some("game"));
    assert!(vm.reduce(ExchangeIntent::PickCancelled).is_empty());
    assert_eq!(vm.busy(), Some(ExchangeAction::MarkKnownGood));
    assert_eq!(vm.reduce(ExchangeIntent::Finished(Ok(None))).len(), 1);
}

//! The production version port on fixture stores, and the validation rule
//! the view-model mirrors from the service.

use super::*;
use crate::testing::{fixture_app, fixture_session};
use crosshook_view_model::version::{VersionBadge, VersionStatus};
use crosshook_view_model::ServiceErrorKind;

const PROFILE: &str = "bench-game-0000";

#[test]
fn the_view_model_mirrors_the_service_validation_rule() {
    use crosshook_app::services::version as service;
    use crosshook_view_model::version as vm;

    assert_eq!(
        vm::MAX_TRAINER_VERSION_CHARS,
        service::MAX_TRAINER_VERSION_CHARS
    );
    let long = "x".repeat(vm::MAX_TRAINER_VERSION_CHARS + 1);
    for raw in [
        "",
        "  ",
        " v1.0 ",
        "v1\tv2",
        "v1\u{7f}",
        long.as_str(),
        "2024.01.15",
    ] {
        let ours = vm::validate_trainer_version(raw);
        let theirs = service::validate_trainer_version(raw).map_err(|e| e.message().to_owned());
        assert_eq!(ours, theirs, "{raw:?}");
    }
}

#[test]
#[allow(clippy::disallowed_methods)] // test driver, not UI code
fn set_then_acknowledge_round_trips_through_the_service() {
    let fixture = fixture_app().expect("fixture app");
    let session = fixture_session(&fixture);
    let port = AppVersion::new(&session);
    assert!(port.metadata_available());

    let error =
        gpui::block_on(port.set_version(PROFILE.into(), "   ".into())).expect_err("blank version");
    assert!(matches!(error.kind, ServiceErrorKind::Validation { .. }));

    gpui::block_on(port.set_version(PROFILE.into(), " v1.2 ".into())).expect("set");
    let check = gpui::block_on(port.check(PROFILE.into())).expect("check");
    let snapshot = check.snapshot.as_ref().expect("snapshot");
    assert_eq!(snapshot.trainer_version.as_deref(), Some("v1.2"));
    assert_eq!(snapshot.status, VersionStatus::Untracked);

    // A launch recorded a game update after the manual entry.
    let metadata = &fixture.app().stores().metadata;
    let profile_id = metadata
        .lookup_profile_id(PROFILE)
        .expect("lookup")
        .expect("registered");
    metadata
        .upsert_version_snapshot(
            &profile_id,
            "70",
            Some("2"),
            Some("v1.2"),
            None,
            None,
            "game_updated",
        )
        .expect("snapshot");
    let check = gpui::block_on(port.check(PROFILE.into())).expect("check");
    assert_eq!(check.status().badge(), VersionBadge::Mismatch);

    // YAN-3259: a manual Set keeps the recorded build and pending change.
    gpui::block_on(port.set_version(PROFILE.into(), "v1.3".into())).expect("set");
    let check = gpui::block_on(port.check(PROFILE.into())).expect("check");
    let snapshot = check.snapshot.as_ref().expect("snapshot");
    assert_eq!(snapshot.trainer_version.as_deref(), Some("v1.3"));
    assert_eq!(snapshot.steam_build_id.as_deref(), Some("2"));
    assert_eq!(snapshot.status, VersionStatus::GameUpdated);
    assert_eq!(check.status().badge(), VersionBadge::Mismatch);

    gpui::block_on(port.acknowledge(PROFILE.into())).expect("acknowledge");
    let check = gpui::block_on(port.check(PROFILE.into())).expect("check");
    assert_eq!(check.status(), VersionStatus::Matched);
}

#[test]
#[allow(clippy::disallowed_methods)] // test driver, not UI code
fn an_unknown_profile_is_an_error_not_a_panic() {
    let fixture = fixture_app().expect("fixture app");
    let session = fixture_session(&fixture);
    let port = AppVersion::new(&session);
    let error = gpui::block_on(port.acknowledge("ghost".into())).expect_err("unknown profile");
    assert_eq!(error.kind, ServiceErrorKind::NotFound);
}

#[test]
#[allow(clippy::disallowed_methods)] // test driver, not UI code
fn library_cards_carry_the_stored_status() {
    use crate::bridge::{AppLibrary, LibraryPort};

    let fixture = fixture_app().expect("fixture app");
    let session = fixture_session(&fixture);
    let metadata = &fixture.app().stores().metadata;
    let profile_id = metadata
        .lookup_profile_id(PROFILE)
        .expect("lookup")
        .expect("registered");
    metadata
        .upsert_version_snapshot(
            &profile_id,
            "70",
            Some("2"),
            None,
            None,
            None,
            "both_changed",
        )
        .expect("snapshot");

    let cards = gpui::block_on(AppLibrary::new(session.clone()).load_profiles()).expect("cards");
    let status = |name: &str| {
        cards
            .iter()
            .find(|card| card.name == name)
            .expect("card")
            .version
    };
    assert_eq!(status(PROFILE), Some(VersionStatus::BothChanged));
    assert_eq!(status("bench-game-0001"), None, "no snapshot, no badge");
}

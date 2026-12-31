use super::*;
use crosshook_core::protonup::progress::Phase;
use crosshook_core::protonup::{
    ProtonUpInstallErrorKind, ProtonUpInstallResult, ProtonUpMatchStatus, ProtonUpSuggestion,
};
use serde::Serialize;
use serde_json::json;

fn assert_matches_fixture<T: Serialize>(value: &T, fixture: &str) {
    let actual = serde_json::to_value(value).expect("serialize payload");
    let expected: serde_json::Value = serde_json::from_str(fixture).expect("parse payload fixture");
    assert_eq!(actual, expected);
}

#[test]
fn progress_event_keeps_the_frozen_name_and_snake_case_fields() {
    let event = progress_event(&ProtonInstallProgress {
        op_id: "job-1".into(),
        phase: Phase::Downloading,
        bytes_done: 5,
        bytes_total: None,
        message: None,
    })
    .expect("serializes");
    assert_eq!(event.name, "protonup:install:progress");
    assert_eq!(
        event.value(),
        json!({
            "op_id": "job-1",
            "phase": "downloading",
            "bytes_done": 5,
            "bytes_total": null,
            "message": null
        })
    );
}

/// `protonup_suggest_for_game` for a game no indexed community profile names:
/// `unknown` and nothing else on the wire.
#[test]
fn fixture_suggest_for_game_unknown_wire_shape() {
    assert_matches_fixture(
        &ProtonUpSuggestion::default(),
        include_str!("../fixtures/protonup/suggest_for_game_unknown.json"),
    );
}

/// `protonup_suggest_for_game` when the recommended runtime is not installed.
#[test]
fn fixture_suggest_for_game_missing_wire_shape() {
    assert_matches_fixture(
        &ProtonUpSuggestion {
            status: ProtonUpMatchStatus::Missing,
            community_version: Some("GE-Proton9-21".to_string()),
            matched_install_name: None,
            recommended_version: Some("GE-Proton9-21".to_string()),
        },
        include_str!("../fixtures/protonup/suggest_for_game_missing.json"),
    );
}

/// `protonup_install_recommended` on success and on a refusal: the same
/// result envelope the legacy `install_version` service method returns, optional fields omitted.
#[test]
fn fixture_install_recommended_wire_shapes() {
    assert_matches_fixture(
        &ProtonUpInstallResult {
            success: true,
            installed_path: Some(
                "/home/user/.steam/root/compatibilitytools.d/GE-Proton9-21".to_string(),
            ),
            error_kind: None,
            error_message: None,
        },
        include_str!("../fixtures/protonup/install_recommended_succeeded.json"),
    );
    assert_matches_fixture(
        &ProtonUpInstallResult {
            success: false,
            installed_path: None,
            error_kind: Some(ProtonUpInstallErrorKind::NetworkError),
            error_message: Some("offline mode is enabled".to_string()),
        },
        include_str!("../fixtures/protonup/install_recommended_failed.json"),
    );
}

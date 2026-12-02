//! `get_suggestion`: a community Proton requirement compared with the
//! runtimes discovered under the Steam client root; `suggestion_for_game`
//! finds that requirement in the indexed community profiles first.

use crosshook_core::protonup::{ProtonUpMatchStatus, ProtonUpSuggestion};
use serde_json::Value;

use super::helpers::{Harness, Mode};

const UNKNOWN_FIXTURE: &str =
    include_str!("../../../ipc/fixtures/protonup/suggest_for_game_unknown.json");
const MISSING_FIXTURE: &str =
    include_str!("../../../ipc/fixtures/protonup/suggest_for_game_missing.json");

fn wire(suggestion: &ProtonUpSuggestion) -> Value {
    serde_json::to_value(suggestion).expect("serializes")
}

fn fixture(json: &str) -> Value {
    serde_json::from_str(json).expect("fixture is JSON")
}

fn steam_path(harness: &Harness) -> Option<String> {
    Some(harness.steam_root().to_string_lossy().into_owned())
}

#[tokio::test]
async fn blank_community_version_is_unknown() {
    let harness = Harness::new(Mode::Succeed);
    let steam = harness.steam_root();

    let suggestion = harness
        .service
        .get_suggestion(
            "   ".to_string(),
            Some(steam.to_string_lossy().into_owned()),
        )
        .await
        .unwrap();

    assert_eq!(suggestion.status, ProtonUpMatchStatus::Unknown);
    assert!(suggestion.community_version.is_none());
}

#[tokio::test]
async fn installed_runtime_matches_its_community_version_case_insensitively() {
    let harness = Harness::new(Mode::Succeed);
    harness.make_tool("GE-Proton9-20");
    let steam = harness.steam_root();

    let suggestion = harness
        .service
        .get_suggestion(
            "ge-proton9-20".to_string(),
            Some(steam.to_string_lossy().into_owned()),
        )
        .await
        .unwrap();

    assert_eq!(suggestion.status, ProtonUpMatchStatus::Matched);
    assert_eq!(
        suggestion.matched_install_name.as_deref(),
        Some("GE-Proton9-20")
    );
}

#[tokio::test]
async fn missing_runtime_is_not_matched() {
    let harness = Harness::new(Mode::Succeed);
    let steam = harness.steam_root();

    let suggestion = harness
        .service
        .get_suggestion(
            "GE-Proton9-20".to_string(),
            Some(steam.to_string_lossy().into_owned()),
        )
        .await
        .unwrap();

    assert_ne!(suggestion.status, ProtonUpMatchStatus::Matched);
    assert!(suggestion.matched_install_name.is_none());
}

#[tokio::test]
async fn suggestion_for_game_without_a_community_row_is_unknown_with_no_fields() {
    let harness = Harness::new(Mode::Succeed);

    let suggestion = harness
        .service
        .suggestion_for_game("Synthetic Quest".to_string(), steam_path(&harness))
        .await
        .unwrap();

    assert_eq!(suggestion.status, ProtonUpMatchStatus::Unknown);
    assert_eq!(wire(&suggestion), fixture(UNKNOWN_FIXTURE));
}

#[tokio::test]
async fn suggestion_for_game_with_a_blank_name_is_unknown_even_when_rows_exist() {
    let harness = Harness::new(Mode::Succeed);
    harness.index_community_profiles(&[("Synthetic Quest", "GE-Proton9-21")]);
    harness.make_tool("GE-Proton9-21");

    let suggestion = harness
        .service
        .suggestion_for_game("   ".to_string(), steam_path(&harness))
        .await
        .unwrap();

    assert_eq!(suggestion.status, ProtonUpMatchStatus::Unknown);
    assert_eq!(wire(&suggestion), fixture(UNKNOWN_FIXTURE));
}

#[tokio::test]
async fn suggestion_for_game_reports_the_indexed_runtime_as_matched() {
    let harness = Harness::new(Mode::Succeed);
    harness.index_community_profiles(&[
        ("Other Game", "GE-Proton8-32"),
        ("Synthetic Quest", "GE-Proton9-20"),
    ]);
    harness.make_tool("GE-Proton9-20");

    // The game name is matched trimmed and case-insensitively.
    let suggestion = harness
        .service
        .suggestion_for_game("  synthetic QUEST ".to_string(), steam_path(&harness))
        .await
        .unwrap();

    assert_eq!(suggestion.status, ProtonUpMatchStatus::Matched);
    assert_eq!(
        suggestion.community_version.as_deref(),
        Some("GE-Proton9-20")
    );
    assert_eq!(
        suggestion.matched_install_name.as_deref(),
        Some("GE-Proton9-20")
    );
    assert!(suggestion.recommended_version.is_none());
}

#[tokio::test]
async fn suggestion_for_game_reports_an_uninstalled_indexed_runtime_as_missing() {
    let harness = Harness::new(Mode::Succeed);
    harness.index_community_profiles(&[("Synthetic Quest", "GE-Proton9-21")]);

    let suggestion = harness
        .service
        .suggestion_for_game("Synthetic Quest".to_string(), steam_path(&harness))
        .await
        .unwrap();

    assert_eq!(suggestion.status, ProtonUpMatchStatus::Missing);
    assert_eq!(wire(&suggestion), fixture(MISSING_FIXTURE));
}

//! Replays the launch sub-tab parity fixture
//! (`tests/fixtures/ts_parity/launch_subtabs.json`, written by
//! `src/utils/__tests__/exportLaunchSubTabsParityFixtures.test.ts` through
//! `scripts/export-ts-parity-fixtures.sh`) against the Rust port: the
//! sub-tab strip (`useTabVisibility`), the offline badge (`badgeStyle`),
//! the environment rows (`customEnvVars.ts`) and the Classic constants.

use serde::Deserialize;

use super::environment::{
    EnvDraftEffect, EnvDraftIntent, EnvRowError, EnvVarRecord, EnvironmentDraft,
};
use super::offline::{OfflineBadge, MIN_OFFLINE_READINESS_SCORE};
use super::subtabs::{visible_launch_tabs, LaunchSubTab};
use crate::launch::LaunchMethod;
use crate::profile::autosave::DEFAULT_ENVIRONMENT_DEBOUNCE;
use crate::ViewModel;

const FIXTURE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/ts_parity/launch_subtabs.json"
));

#[derive(Deserialize)]
struct Fixture {
    tabs: Vec<TabsCase>,
    badges: Vec<BadgeCase>,
    env_rows: Vec<EnvRowCase>,
    constants: Constants,
}

#[derive(Deserialize)]
struct TabsCase {
    method: LaunchMethod,
    /// Classic `LaunchSubTabId`s, resolved through [`LaunchSubTab::from_id`]
    /// so every id round-trips exactly as the strip names it.
    tabs: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct BadgeCase {
    score: Option<u8>,
    state: Option<String>,
    loading: bool,
    label: String,
    compact: String,
    a11y: String,
}

#[derive(Deserialize)]
struct EnvRowCase {
    name: String,
    rows: Vec<(String, String)>,
    errors: Vec<Option<String>>,
    record: EnvVarRecord,
}

#[derive(Deserialize)]
struct Constants {
    environment_debounce_ms: u64,
    min_offline_readiness_score: u8,
}

#[test]
fn sub_tab_strip_matches_typescript() {
    let fixture: Fixture = serde_json::from_str(FIXTURE).expect("fixture parses");
    assert_eq!(fixture.tabs.len(), 3, "one case per launch method");
    for case in &fixture.tabs {
        let classic: Vec<LaunchSubTab> = case
            .tabs
            .iter()
            .map(|id| {
                LaunchSubTab::from_id(id)
                    .unwrap_or_else(|| panic!("Classic tab id {id:?} is not a LaunchSubTab"))
            })
            .collect();
        assert_eq!(
            visible_launch_tabs(case.method),
            classic,
            "{:?}",
            case.method
        );
    }
}

#[test]
fn offline_badge_matches_typescript() {
    let fixture: Fixture = serde_json::from_str(FIXTURE).expect("fixture parses");
    assert_eq!(fixture.badges.len(), 64, "8 scores x 4 states x 2 loading");
    for case in &fixture.badges {
        let badge = OfflineBadge::derive(case.score, case.state.as_deref(), case.loading);
        assert_eq!(badge.label(), case.label, "{case:?}");
        assert_eq!(badge.compact_label(), case.compact, "{case:?}");
        assert_eq!(badge.a11y_label(), case.a11y, "{case:?}");
    }
}

#[test]
fn environment_rows_match_typescript() {
    let fixture: Fixture = serde_json::from_str(FIXTURE).expect("fixture parses");
    assert!(fixture.env_rows.len() >= 12, "fixture covers the row cases");
    for case in &fixture.env_rows {
        // Typed the way the component builds its rows: one blank row per
        // pair, then key and value.
        let mut draft = EnvironmentDraft::empty();
        for (key, value) in &case.rows {
            let id = draft.add_row();
            draft.set_key(id, key);
            draft.set_value(id, value);
        }
        let errors: Vec<Option<&str>> = draft
            .row_errors()
            .into_iter()
            .map(|error| error.map(EnvRowError::message))
            .collect();
        let expected: Vec<Option<&str>> =
            case.errors.iter().map(|error| error.as_deref()).collect();
        assert_eq!(errors, expected, "errors of `{}`", case.name);
        assert_eq!(
            draft.to_env_vars(),
            case.record,
            "record of `{}`",
            case.name
        );
        // The pending record is the same record, or nothing while invalid.
        let invalid = case.errors.iter().any(Option::is_some);
        assert_eq!(
            draft.pending_record().is_some(),
            !invalid,
            "pending record of `{}`",
            case.name
        );
        // The reducer writes exactly that record after an edit.
        let effects = draft.reduce(EnvDraftIntent::AddRow);
        assert_eq!(
            effects,
            if invalid {
                Vec::new()
            } else {
                vec![EnvDraftEffect::UpdateRecord(case.record.clone())]
            },
            "reduce of `{}`",
            case.name
        );
    }
}

#[test]
fn classic_constants_match_rust() {
    let fixture: Fixture = serde_json::from_str(FIXTURE).expect("fixture parses");
    assert_eq!(
        u64::try_from(DEFAULT_ENVIRONMENT_DEBOUNCE.as_millis()).unwrap(),
        fixture.constants.environment_debounce_ms
    );
    assert_eq!(
        MIN_OFFLINE_READINESS_SCORE, fixture.constants.min_offline_readiness_score,
        "Classic `MIN_OFFLINE_READINESS_SCORE`"
    );
}

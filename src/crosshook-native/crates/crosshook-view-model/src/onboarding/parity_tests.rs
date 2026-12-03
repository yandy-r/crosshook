//! Replays the onboarding parity fixture
//! (`tests/fixtures/ts_parity/onboarding_wizard.json`, written by
//! `src/utils/__tests__/exportInstallWizardParityFixtures.test.ts` through
//! `scripts/export-ts-parity-fixtures.sh`) against the Rust port: the
//! review step's required fields (`wizardValidation.ts`), the stage titles
//! and step numbers (`wizardSteps.ts`) and the check badges
//! (`checkBadges.ts`).

use serde::Deserialize;

use super::{
    all_satisfied, first_missing, required_fields, severity_badge, BadgeTone, CheckSeverity,
    OnboardingStage,
};
use crate::launch::LaunchMethod;
use crate::profile::editor::state::ProfileDraft;
use crate::profile::editor::ProfileField;

const FIXTURE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/ts_parity/onboarding_wizard.json"
));

#[derive(Deserialize)]
struct Fixture {
    required: Vec<RequiredCase>,
    steps: Vec<StepCase>,
    badges: Vec<BadgeCase>,
}

#[derive(Deserialize)]
struct RequiredCase {
    name: String,
    method: LaunchMethod,
    profile_name: String,
    game_name: String,
    executable_path: String,
    steam_app_id: String,
    steam_compatdata_path: String,
    steam_proton_path: String,
    runtime_prefix_path: String,
    runtime_proton_path: String,
    expected: RequiredOutput,
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
struct RequiredOutput {
    fields: Vec<FieldOutput>,
    is_ready: bool,
    first_missing_id: Option<String>,
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
struct FieldOutput {
    id: String,
    label: String,
    is_satisfied: bool,
}

#[derive(Deserialize)]
struct StepCase {
    stage: String,
    method: LaunchMethod,
    title: String,
    step_number: u8,
    total_steps: u8,
}

#[derive(Deserialize)]
struct BadgeCase {
    severity: String,
    icon: String,
    color: String,
}

fn fixture() -> Fixture {
    serde_json::from_str(FIXTURE).expect("onboarding_wizard.json parses")
}

impl RequiredCase {
    fn draft(&self) -> ProfileDraft {
        let mut draft = ProfileDraft::default();
        for (field, value) in [
            (ProfileField::ProfileName, &self.profile_name),
            (ProfileField::GameName, &self.game_name),
            (ProfileField::ExecutablePath, &self.executable_path),
            (ProfileField::SteamAppId, &self.steam_app_id),
            (
                ProfileField::SteamCompatdataPath,
                &self.steam_compatdata_path,
            ),
            (ProfileField::SteamProtonPath, &self.steam_proton_path),
            (ProfileField::RuntimePrefixPath, &self.runtime_prefix_path),
            (ProfileField::RuntimeProtonPath, &self.runtime_proton_path),
        ] {
            *draft
                .text_mut(field)
                .unwrap_or_else(|| panic!("{field:?} is a text field")) = value.clone();
        }
        draft
    }
}

/// Classic `OnboardingWizardStage` ids (the fixture leaves out `completed`).
fn stage(id: &str) -> OnboardingStage {
    match id {
        "identity_game" => OnboardingStage::IdentityGame,
        "runtime" => OnboardingStage::Runtime,
        "trainer" => OnboardingStage::Trainer,
        "media" => OnboardingStage::Media,
        "review" => OnboardingStage::Review,
        other => panic!("unknown Classic stage {other:?}"),
    }
}

#[test]
fn wizard_required_fields_match_typescript() {
    let fixture = fixture();
    // 3 methods × (3 uniform + 2 per field × 8 fields) cases.
    assert_eq!(
        fixture.required.len(),
        57,
        "every generated case is present"
    );
    for case in &fixture.required {
        let fields = required_fields(&case.draft(), case.method);
        let actual = RequiredOutput {
            fields: fields
                .iter()
                .map(|field| FieldOutput {
                    id: field.id.to_owned(),
                    label: field.label.to_owned(),
                    is_satisfied: field.satisfied,
                })
                .collect(),
            is_ready: all_satisfied(&fields),
            first_missing_id: first_missing(&fields).map(str::to_owned),
        };
        assert_eq!(actual, case.expected, "case {}", case.name);
    }
}

#[test]
fn stage_titles_and_step_numbers_match_typescript() {
    let fixture = fixture();
    assert_eq!(fixture.steps.len(), OnboardingStage::ALL.len() * 3);
    for case in &fixture.steps {
        let stage = stage(&case.stage);
        let context = format!("{} / {:?}", case.stage, case.method);
        assert_eq!(stage.title(), case.title, "{context}");
        assert_eq!(
            stage.step_number(case.method),
            case.step_number,
            "{context}"
        );
        assert_eq!(
            OnboardingStage::step_count(case.method),
            case.total_steps,
            "{context}"
        );
    }
}

#[test]
fn check_badges_match_typescript() {
    let fixture = fixture();
    assert_eq!(fixture.badges.len(), 3, "one case per severity");
    for case in &fixture.badges {
        let severity = match case.severity.as_str() {
            "error" => CheckSeverity::Error,
            "warning" => CheckSeverity::Warning,
            "info" => CheckSeverity::Info,
            other => panic!("unknown Classic severity {other:?}"),
        };
        let token = match severity_badge(severity).1 {
            BadgeTone::Danger => "var(--crosshook-color-danger)",
            BadgeTone::Warning => "var(--crosshook-color-warning)",
            BadgeTone::Info => "var(--crosshook-color-info)",
            BadgeTone::Success => "var(--crosshook-color-success)",
        };
        assert_eq!(severity_badge(severity).0, case.icon, "{}", case.severity);
        assert_eq!(token, case.color, "{}", case.severity);
    }
}

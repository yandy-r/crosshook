//! Replays the install parity fixture
//! (`tests/fixtures/ts_parity/install_validation.json`, written by
//! `src/utils/__tests__/exportInstallWizardParityFixtures.test.ts` through
//! `scripts/export-ts-parity-fixtures.sh`) against the Rust port: the
//! required-field gate (`evaluateInstallRequiredFields`) and the validation
//! message mapping (`mapValidationErrorToField`). The hand-transcribed tables
//! next to this file pin the same rules; this fixture comes from running the
//! TypeScript, so it also catches a transcription that drifted.

use serde::Deserialize;

use super::*;

const FIXTURE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/ts_parity/install_validation.json"
));

#[derive(Deserialize)]
struct Fixture {
    required: Vec<RequiredCase>,
    messages: Vec<MessageCase>,
}

#[derive(Deserialize)]
struct RequiredCase {
    name: String,
    method: LaunchMethod,
    profile_name: String,
    game_name: String,
    proton_path: String,
    prefix_path: String,
    steam_app_id: String,
    installer_path: String,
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
struct MessageCase {
    message: String,
    field: Option<String>,
}

fn fixture() -> Fixture {
    serde_json::from_str(FIXTURE).expect("install_validation.json parses")
}

#[test]
fn required_field_gate_matches_typescript() {
    let fixture = fixture();
    // 3 methods × (3 uniform + 2 per field × 6 fields) cases.
    assert_eq!(
        fixture.required.len(),
        45,
        "every generated case is present"
    );
    for case in &fixture.required {
        let result = evaluate_install_required_fields(InstallRequiredArgs {
            profile_name: &case.profile_name,
            game_name: &case.game_name,
            launch_method: case.method,
            proton_path: &case.proton_path,
            prefix_path: &case.prefix_path,
            steam_app_id: &case.steam_app_id,
            installer_path: &case.installer_path,
        });
        let actual = RequiredOutput {
            fields: result
                .fields()
                .iter()
                .map(|field| FieldOutput {
                    id: field.id.to_owned(),
                    label: field.label.to_owned(),
                    is_satisfied: field.is_satisfied,
                })
                .collect(),
            is_ready: result.is_ready(),
            first_missing_id: result.first_missing_id().map(str::to_owned),
        };
        assert_eq!(actual, case.expected, "case {}", case.name);
    }
}

#[test]
fn validation_message_mapping_matches_typescript() {
    let fixture = fixture();
    assert!(
        fixture.messages.len() > InstallValidationError::ALL.len(),
        "the fixture covers every backend text plus keyword sentences"
    );
    for case in &fixture.messages {
        assert_eq!(
            map_install_validation_message(&case.message).map(InstallField::id),
            case.field.as_deref(),
            "message {:?}",
            case.message
        );
    }
}

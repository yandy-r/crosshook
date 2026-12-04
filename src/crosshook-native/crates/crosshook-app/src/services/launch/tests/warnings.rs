//! Launch warning collector tests.

use crosshook_core::launch::{
    LaunchValidationIssue, ValidationSeverity, MAX_COEXISTENCE_ADVISORY_RECORDS,
};

use crosshook_core::launch::{LaunchRequest, METHOD_PROTON_RUN};
use crosshook_core::metadata::MetadataStore;
use crosshook_core::profile::{GameProfile, ProfileStore};

use super::super::warnings::{coexistence_records_from_warnings, collect_offline_warnings};

fn issue(code: Option<&str>, severity: ValidationSeverity) -> LaunchValidationIssue {
    LaunchValidationIssue {
        message: "test issue".to_string(),
        help: "test help".to_string(),
        severity,
        code: code.map(str::to_string),
        trainer_hash_stored: None,
        trainer_hash_current: None,
        trainer_sha256_community: None,
        hook_id: None,
        hook_name: None,
        hook_stage: None,
        hook_exit_code: None,
        hook_timed_out: None,
    }
}

#[test]
fn coexistence_records_filter_prefix_and_cap_at_16() {
    let mut warnings = vec![
        issue(Some("trainer_hash_mismatch"), ValidationSeverity::Warning),
        issue(None, ValidationSeverity::Info),
    ];
    for index in 0..(MAX_COEXISTENCE_ADVISORY_RECORDS + 4) {
        warnings.push(issue(
            Some(&format!("mod_coexistence_rule_{index}")),
            if index % 2 == 0 {
                ValidationSeverity::Warning
            } else {
                ValidationSeverity::Info
            },
        ));
    }

    let records = coexistence_records_from_warnings(&warnings);

    assert_eq!(records.len(), MAX_COEXISTENCE_ADVISORY_RECORDS);
    assert_eq!(MAX_COEXISTENCE_ADVISORY_RECORDS, 16);
    assert!(records
        .iter()
        .all(|record| record.code.starts_with("mod_coexistence_")));
    assert_eq!(records[0].code, "mod_coexistence_rule_0");
    assert_eq!(records[0].severity, ValidationSeverity::Warning);
    assert_eq!(records[1].severity, ValidationSeverity::Info);
}

#[tokio::test]
async fn offline_advisory_is_scored_uncached_without_the_metadata_store() {
    let root = tempfile::tempdir().unwrap();
    let profiles = ProfileStore::with_base_path(root.path().join("profiles"));
    let trainer = root.path().join("trainer.exe");
    std::fs::write(&trainer, b"trainer-bytes").unwrap();
    // Trainer present, but no game, Proton or prefix: well under the threshold.
    let mut profile = GameProfile::default();
    profile.launch.method = METHOD_PROTON_RUN.to_string();
    profile.trainer.path = trainer.to_string_lossy().into_owned();
    profiles.save("alpha", &profile).unwrap();
    let request = LaunchRequest {
        profile_name: Some("alpha".into()),
        ..LaunchRequest::default()
    };

    let issues = collect_offline_warnings(&request, &profiles, &MetadataStore::disabled()).await;

    assert_eq!(issues.len(), 1, "{issues:?}");
    assert_eq!(
        issues[0].code.as_deref(),
        Some("offline_readiness_insufficient")
    );
}

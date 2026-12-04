//! `set_trainer_version` input validation: checked before anything is written.

use super::helpers::Harness;
use crate::error::AppErrorKind;
use crate::services::version::{validate_trainer_version, MAX_TRAINER_VERSION_CHARS};

#[test]
fn validation_trims_and_bounds_the_version() {
    assert_eq!(validate_trainer_version("  v1.0.2 ").unwrap(), "v1.0.2");
    let at_limit = "é".repeat(MAX_TRAINER_VERSION_CHARS);
    assert_eq!(validate_trainer_version(&at_limit).unwrap(), at_limit);

    for (raw, message) in [
        ("   ", "Enter a trainer version."),
        ("v1\nv2", "Remove line breaks and other control characters."),
        (
            "v1\u{0}",
            "Remove line breaks and other control characters.",
        ),
    ] {
        let error = validate_trainer_version(raw).unwrap_err();
        assert_eq!(error.kind(), AppErrorKind::Validation { field: "version" });
        assert_eq!(error.message(), message);
    }
    let too_long = "x".repeat(MAX_TRAINER_VERSION_CHARS + 1);
    assert_eq!(
        validate_trainer_version(&too_long).unwrap_err().message(),
        "Use 64 characters or fewer."
    );
}

#[tokio::test]
async fn an_invalid_version_writes_nothing() {
    let harness = Harness::new();
    let profile_id = harness.registered_profile("game");

    let error = harness
        .service
        .set_trainer_version("game".into(), " \t ".into())
        .await
        .unwrap_err();
    assert_eq!(error.kind(), AppErrorKind::Validation { field: "version" });
    assert!(harness
        .metadata
        .lookup_latest_version_snapshot(&profile_id)
        .unwrap()
        .is_none());
}

#[tokio::test]
async fn a_valid_version_is_stored_trimmed() {
    let harness = Harness::new();
    let profile_id = harness.registered_profile("game");

    harness
        .service
        .set_trainer_version("game".into(), "  2024.01.15  ".into())
        .await
        .unwrap();
    let row = harness
        .metadata
        .lookup_latest_version_snapshot(&profile_id)
        .unwrap()
        .expect("snapshot");
    assert_eq!(row.trainer_version.as_deref(), Some("2024.01.15"));
    assert_eq!(row.status, "untracked");
}

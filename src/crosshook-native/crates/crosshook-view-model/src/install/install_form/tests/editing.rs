//! The chooser, the confirmation's texts, and the pure error classifiers.

use super::*;

#[test]
fn browse_opens_the_chooser_and_a_picked_path_edits_the_field() {
    let mut model = InstallGameModel::new();
    assert_eq!(
        model.reduce(I::Browse(InstallField::InstallerPath)),
        vec![E::PickPath {
            request: 1,
            field: InstallField::InstallerPath,
        }]
    );
    // A stale or foreign answer is ignored.
    assert!(model
        .reduce(I::PathPicked {
            request: 1,
            field: InstallField::ProtonPath,
            result: Ok(Some("/wrong".to_owned())),
        })
        .is_empty());
    assert!(model
        .reduce(I::PathPicked {
            request: 2,
            field: InstallField::InstallerPath,
            result: Ok(Some("/wrong".to_owned())),
        })
        .is_empty());
    assert_eq!(model.field_text(InstallField::InstallerPath), "");
    assert_eq!(
        model.field_text(InstallField::ProtonPath),
        "",
        "the foreign field is untouched too"
    );
    assert!(model
        .reduce(I::PathPicked {
            request: 1,
            field: InstallField::InstallerPath,
            result: Ok(None),
        })
        .is_empty());
    assert_eq!(model.field_text(InstallField::InstallerPath), "");

    assert_eq!(
        model.reduce(I::Browse(InstallField::PrefixPath)),
        vec![E::PickPath {
            request: 2,
            field: InstallField::PrefixPath,
        }]
    );
    assert!(model
        .reduce(I::PathPicked {
            request: 2,
            field: InstallField::PrefixPath,
            result: Ok(Some("/picked/prefix".to_owned())),
        })
        .is_empty());
    assert_eq!(model.field_text(InstallField::PrefixPath), "/picked/prefix");

    // A failed chooser shows the typed-path fallback; a cancelled one nothing.
    let _ = model.reduce(I::Browse(InstallField::InstallerPath));
    assert!(model
        .reduce(I::PathPicked {
            request: 3,
            field: InstallField::InstallerPath,
            result: Err(error(ServiceErrorKind::Cancelled, "closed")),
        })
        .is_empty());
    assert_eq!(model.general_error(), None);
    let _ = model.reduce(I::Browse(InstallField::InstallerPath));
    assert!(model
        .reduce(I::PathPicked {
            request: 4,
            field: InstallField::InstallerPath,
            result: Err(error(ServiceErrorKind::Unavailable, "no portal")),
        })
        .is_empty());
    assert_eq!(
        model.general_error(),
        Some("no portal Type the path instead.")
    );
    // Fields without a Browse button open nothing.
    assert!(model
        .reduce(I::Browse(InstallField::ProfileName))
        .is_empty());
}

#[test]
fn the_confirmation_names_the_installer_and_the_prefix() {
    let mut model = filled();
    assert_eq!(model.confirm_title(), "Install setup.exe?");
    assert_eq!(
        model.confirm_body(),
        format!("This will run the installer through Proton in {PREFIX} and stream its output below. The generated profile stays editable until the save step.")
    );
    let _ = model.reduce(set(InstallField::PrefixPath, "  "));
    assert!(model
        .confirm_body()
        .contains("the suggested default prefix"));
    let blank = InstallGameModel::new();
    assert_eq!(blank.confirm_title(), "Install installer?");
    assert!(blank
        .confirm_body()
        .contains("the suggested default prefix"));
}

#[test]
fn the_pure_classifiers_name_every_failure() {
    assert_eq!(
        install_validation_failure(ServiceError::new(ServiceErrorKind::Unavailable, "offline")),
        InstallValidationOutcome::Failed(ServiceError::new(
            ServiceErrorKind::Unavailable,
            "offline"
        ))
    );
    assert_eq!(
        install_validation_failure(ServiceError::validation(
            "installer_path",
            "An installer path is required."
        )),
        InstallValidationOutcome::Invalid(InstallValidationError::InstallerPathRequired)
    );
    // The text alone names the variant, whatever the field id says.
    assert_eq!(
        install_validation_failure(ServiceError::validation(
            "something",
            "A Proton path is required."
        )),
        InstallValidationOutcome::Invalid(InstallValidationError::ProtonPathRequired)
    );

    let busy = ServiceError::new(ServiceErrorKind::Conflict, OWNER_BUSY_MESSAGE);
    assert_eq!(install_start_failure(busy), InstallStartError::Busy);
    let prefix_busy = ServiceError::new(
        ServiceErrorKind::Conflict,
        "another operation is already running for this prefix",
    );
    assert_eq!(
        install_start_failure(prefix_busy.clone()),
        InstallStartError::Runtime(prefix_busy)
    );
    assert_eq!(
        install_start_failure(ServiceError::new(ServiceErrorKind::Cancelled, "x")),
        InstallStartError::Cancelled
    );
    let odd = ServiceError::validation("prefix_path", "odd text");
    assert_eq!(
        install_start_failure(odd.clone()),
        InstallStartError::Field(odd)
    );
    assert_eq!(
        install_start_failure(ServiceError::validation(
            "proton_path",
            "A Proton path is required."
        )),
        InstallStartError::Validation(InstallValidationError::ProtonPathRequired)
    );
}

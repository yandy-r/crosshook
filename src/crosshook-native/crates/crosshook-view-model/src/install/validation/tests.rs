//! Table-driven parity tests against Classic's TypeScript tables:
//! `types/install.ts` and `types/update.ts` (`*_VALIDATION_MESSAGES`,
//! `*_VALIDATION_FIELD`), `hooks/install/installValidationMapping.ts` and
//! `useUpdateGame.ts` (`mapValidationErrorToField`),
//! `components/wizard/wizardValidation.ts` and
//! `components/install/installValidation.ts` (the required-field gate).
//!
//! The tables below are transcribed from the TypeScript sources; the
//! `app`-feature tests (`validation/app.rs`) pin them to core as well.

use crate::launch::LaunchMethod;
use crate::{ServiceError, ServiceErrorKind};

use super::*;

mod fields;
mod required;
mod ts_parity;

/// One row of `INSTALL_GAME_VALIDATION_MESSAGES` + `_FIELD`, in the
/// `InstallGameValidationError` union's order: (variant, message, field).
const INSTALL_TABLE: [(&str, &str, &str); 25] = [
    (
        "ProfileNameRequired",
        "An install profile name is required.",
        "profile_name",
    ),
    (
        "ProfileNameInvalid",
        "The install profile name contains invalid characters.",
        "profile_name",
    ),
    (
        "InstallerPathRequired",
        "An installer path is required.",
        "installer_path",
    ),
    (
        "InstallerPathNotAbsolute",
        "The installer path must be an absolute path.",
        "installer_path",
    ),
    (
        "InstallerPathMissing",
        "The installer path does not exist.",
        "installer_path",
    ),
    (
        "InstallerPathNotFile",
        "The installer path must be a file.",
        "installer_path",
    ),
    (
        "InstallerPathNotWindowsExecutable",
        "The installer path must point to a Windows .exe file.",
        "installer_path",
    ),
    (
        "TrainerPathMissing",
        "The trainer path does not exist.",
        "trainer_path",
    ),
    (
        "TrainerPathNotFile",
        "The trainer path must be a file.",
        "trainer_path",
    ),
    (
        "ProtonPathRequired",
        "A Proton path is required.",
        "proton_path",
    ),
    (
        "ProtonPathNotAbsolute",
        "The Proton path must be an absolute path.",
        "proton_path",
    ),
    (
        "ProtonPathMissing",
        "The Proton path does not exist.",
        "proton_path",
    ),
    (
        "ProtonPathNotExecutable",
        "The Proton path must be executable.",
        "proton_path",
    ),
    (
        "PrefixPathRequired",
        "A prefix path is required.",
        "prefix_path",
    ),
    (
        "PrefixPathNotAbsolute",
        "The prefix path must be an absolute path.",
        "prefix_path",
    ),
    (
        "PrefixPathMissing",
        "The prefix path does not exist.",
        "prefix_path",
    ),
    (
        "PrefixPathNotDirectory",
        "The prefix path must be a directory.",
        "prefix_path",
    ),
    (
        "InstalledGameExecutablePathMissing",
        "The final game executable path does not exist.",
        "installed_game_executable_path",
    ),
    (
        "InstalledGameExecutablePathNotFile",
        "The final game executable path must be a file.",
        "installed_game_executable_path",
    ),
    (
        "CustomCoverArtPathMissing",
        "The custom cover art path does not exist.",
        "custom_cover_art_path",
    ),
    (
        "CustomCoverArtPathNotFile",
        "The custom cover art path must be a file.",
        "custom_cover_art_path",
    ),
    (
        "CustomPortraitArtPathMissing",
        "The custom portrait art path does not exist.",
        "custom_portrait_art_path",
    ),
    (
        "CustomPortraitArtPathNotFile",
        "The custom portrait art path must be a file.",
        "custom_portrait_art_path",
    ),
    (
        "CustomBackgroundArtPathMissing",
        "The custom background art path does not exist.",
        "custom_background_art_path",
    ),
    (
        "CustomBackgroundArtPathNotFile",
        "The custom background art path must be a file.",
        "custom_background_art_path",
    ),
];

/// One row of `UPDATE_GAME_VALIDATION_MESSAGES` + `_FIELD`, in the
/// `UpdateGameValidationError` union's order.
const UPDATE_TABLE: [(&str, &str, &str); 13] = [
    (
        "UpdaterPathRequired",
        "The updater executable path is required.",
        "updater_path",
    ),
    (
        "UpdaterPathNotAbsolute",
        "The updater executable path must be an absolute path.",
        "updater_path",
    ),
    (
        "UpdaterPathMissing",
        "The updater executable path does not exist.",
        "updater_path",
    ),
    (
        "UpdaterPathNotFile",
        "The updater executable path must be a file.",
        "updater_path",
    ),
    (
        "UpdaterPathNotWindowsExecutable",
        "The updater executable path must point to a Windows .exe file.",
        "updater_path",
    ),
    (
        "ProtonPathRequired",
        "A Proton path is required.",
        "proton_path",
    ),
    (
        "ProtonPathNotAbsolute",
        "The Proton path must be an absolute path.",
        "proton_path",
    ),
    (
        "ProtonPathMissing",
        "The Proton path does not exist.",
        "proton_path",
    ),
    (
        "ProtonPathNotExecutable",
        "The Proton path does not point to an executable file.",
        "proton_path",
    ),
    (
        "PrefixPathRequired",
        "A prefix path is required.",
        "prefix_path",
    ),
    (
        "PrefixPathNotAbsolute",
        "The prefix path must be an absolute path.",
        "prefix_path",
    ),
    (
        "PrefixPathMissing",
        "The prefix path does not exist.",
        "prefix_path",
    ),
    (
        "PrefixPathNotDirectory",
        "The prefix path must be a directory.",
        "prefix_path",
    ),
];

fn install_field(field: &str) -> InstallField {
    InstallField::from_id(field).expect("the table names a form field")
}

fn update_field(field: &str) -> UpdateField {
    UpdateField::from_id(field).expect("the table names a form field")
}

#[test]
fn install_variants_match_the_ts_table_in_order() {
    assert_eq!(InstallValidationError::ALL.len(), INSTALL_TABLE.len());
    for (variant, (name, message, field)) in
        InstallValidationError::ALL.into_iter().zip(INSTALL_TABLE)
    {
        assert_eq!(variant.message(), message, "{name}");
        assert_eq!(variant.field(), install_field(field), "{name}");
        assert_eq!(variant.field().id(), field, "{name}");
        assert_eq!(
            InstallValidationError::from_message(message),
            Some(variant),
            "{name}"
        );
        assert_eq!(format!("{variant:?}"), name);
    }
}

#[test]
fn update_variants_match_the_ts_table_in_order() {
    assert_eq!(UpdateValidationError::ALL.len(), UPDATE_TABLE.len());
    for (variant, (name, message, field)) in
        UpdateValidationError::ALL.into_iter().zip(UPDATE_TABLE)
    {
        assert_eq!(variant.message(), message, "{name}");
        assert_eq!(variant.field(), update_field(field), "{name}");
        assert_eq!(variant.field().id(), field, "{name}");
        assert_eq!(
            UpdateValidationError::from_message(message),
            Some(variant),
            "{name}"
        );
        assert_eq!(format!("{variant:?}"), name);
    }
}

/// Classic's first pass: a message that is exactly one of the texts maps by
/// the table.
#[test]
fn exact_messages_map_by_the_table() {
    for (_, message, field) in INSTALL_TABLE {
        assert_eq!(
            map_install_validation_message(message),
            Some(install_field(field)),
            "{message}"
        );
    }
    for (_, message, field) in UPDATE_TABLE {
        assert_eq!(
            map_update_validation_message(message),
            Some(update_field(field)),
            "{message}"
        );
    }
}

/// Classic's second pass: the same text with anything around it is matched
/// on its keywords, so a prefixed or wrapped backend message maps alike.
#[test]
fn wrapped_messages_map_by_keyword_to_the_same_field() {
    for (_, message, field) in INSTALL_TABLE {
        let wrapped = format!("Validation failed: {message} (code 42)");
        assert_eq!(
            map_install_validation_message(&wrapped),
            Some(install_field(field)),
            "{wrapped}"
        );
    }
    for (_, message, field) in UPDATE_TABLE {
        let wrapped = format!("Validation failed: {message} (code 42)");
        assert_eq!(
            map_update_validation_message(&wrapped),
            Some(update_field(field)),
            "{wrapped}"
        );
    }
}

/// The fallback keywords that no backend text contains, and the order the
/// fallback checks them in (first match wins).
#[test]
fn install_fallback_keywords_and_order() {
    let cases: &[(&str, Option<&str>)] = &[
        ("Invalid characters in the name", Some("profile_name")),
        ("invalid profile name: x", Some("profile_name")),
        ("Installer media not found", Some("installer_path")),
        ("Not a Windows .EXE", Some("installer_path")),
        ("The trainer path is unreadable", Some("trainer_path")),
        ("custom cover art path: bad", Some("custom_cover_art_path")),
        (
            "custom portrait art path: bad",
            Some("custom_portrait_art_path"),
        ),
        (
            "custom background art path: bad",
            Some("custom_background_art_path"),
        ),
        ("PROTON PATH", Some("proton_path")),
        ("Prefix Path", Some("prefix_path")),
        (
            "final game executable path",
            Some("installed_game_executable_path"),
        ),
        // Order: the first matching rule wins.
        ("proton path and prefix path", Some("proton_path")),
        (
            "trainer path, proton path, prefix path",
            Some("trainer_path"),
        ),
        ("profile name: installer path", Some("profile_name")),
        (
            "custom cover art path / custom portrait art path",
            Some("custom_cover_art_path"),
        ),
        ("installer path, trainer path", Some("installer_path")),
        // Nothing matches: the general banner.
        ("", None),
        ("Conflict", None),
        ("another operation is already running for this prefix", None),
        ("The Proton executable is missing", None),
        ("Final executable missing", None),
        ("The prefix must be a directory.", None),
    ];
    for (message, expected) in cases {
        assert_eq!(
            map_install_validation_message(message),
            expected.map(install_field),
            "{message:?}"
        );
    }
}

#[test]
fn update_fallback_keywords_and_order() {
    let cases: &[(&str, Option<&str>)] = &[
        ("Updater failed", Some("updater_path")),
        ("update executable missing", Some("updater_path")),
        ("Windows .exe expected", Some("updater_path")),
        // Classic checks `windows .exe` before `proton path`.
        ("The proton path is a windows .exe", Some("updater_path")),
        ("proton path ... updater", Some("updater_path")),
        ("proton path and prefix path", Some("proton_path")),
        ("prefix path", Some("prefix_path")),
        ("trainer path", None),
        ("profile name", None),
        ("", None),
        ("The updater", Some("updater_path")),
    ];
    for (message, expected) in cases {
        assert_eq!(
            map_update_validation_message(message),
            expected.map(update_field),
            "{message:?}"
        );
    }
}

/// A structured `Validation { field }` names the field without parsing, and
/// wins over a message that would parse elsewhere.
#[test]
fn structured_field_wins_over_message_parsing() {
    let error = ServiceError::validation("profile_name", "The Proton path does not exist.");
    assert_eq!(
        install_validation_target(&error),
        Some(InstallField::ProfileName)
    );
    let error = ServiceError::validation("prefix_path", "The updater executable path is required.");
    assert_eq!(
        update_validation_target(&error),
        Some(UpdateField::PrefixPath)
    );
}

/// A field id the form does not know falls back to the message, then to the
/// general banner.
#[test]
fn unknown_structured_field_falls_back_to_the_message() {
    let error = ServiceError::validation("runtime.steam_app_id", "An installer path is required.");
    assert_eq!(
        install_validation_target(&error),
        Some(InstallField::InstallerPath)
    );
    let error = ServiceError::validation("profile", "A Proton path is required.");
    assert_eq!(
        update_validation_target(&error),
        Some(UpdateField::ProtonPath)
    );
    let error = ServiceError::validation("unknown", "boom");
    assert_eq!(install_validation_target(&error), None);
    assert_eq!(update_validation_target(&error), None);
}

/// Classic parses the message of any rejected invoke, whatever its kind.
#[test]
fn any_error_kind_is_parsed_like_classic() {
    let error = ServiceError::new(
        ServiceErrorKind::Internal,
        "The Proton path does not exist.",
    );
    assert_eq!(
        install_validation_target(&error),
        Some(InstallField::ProtonPath)
    );
    assert_eq!(
        update_validation_target(&error),
        Some(UpdateField::ProtonPath)
    );
    let error = ServiceError::new(ServiceErrorKind::Conflict, OWNER_BUSY_MESSAGE_FOR_TEST);
    assert_eq!(install_validation_target(&error), None);
    assert_eq!(update_validation_target(&error), None);
}

const OWNER_BUSY_MESSAGE_FOR_TEST: &str = "another run is already active for this window";
#[test]
fn validation_state_routes_and_clears() {
    let mut state: ValidationState<InstallField> = ValidationState::default();
    assert!(state.is_empty());
    state.set_field_error(
        InstallField::InstallerPath,
        "An installer path is required.",
    );
    assert_eq!(
        state.field_error(InstallField::InstallerPath),
        Some("An installer path is required.")
    );
    assert_eq!(state.general_error(), None);
    state.set_field_error(InstallField::ProtonPath, "A Proton path is required.");
    assert_eq!(
        state.field_error(InstallField::ProtonPath),
        Some("A Proton path is required.")
    );
    // A second error on the same field replaces the first, not stacks.
    state.set_field_error(
        InstallField::InstallerPath,
        "The installer path must be a file.",
    );
    assert_eq!(
        state.field_error(InstallField::InstallerPath),
        Some("The installer path must be a file.")
    );
    // An edit clears its own field only.
    state.clear_field(InstallField::InstallerPath);
    assert_eq!(state.field_error(InstallField::InstallerPath), None);
    assert!(state.field_error(InstallField::ProtonPath).is_some());
    // The general error clears every field error, and a field error clears it.
    state.set_general_error("boom");
    assert!(state.field_error(InstallField::ProtonPath).is_none());
    assert_eq!(state.general_error(), Some("boom"));
    state.set_field_error(InstallField::PrefixPath, "A prefix path is required.");
    assert_eq!(state.general_error(), None);
    // `show` routes a service error to its field or the banner.
    state.show(
        Some(InstallField::PrefixPath),
        &ServiceError::new(
            ServiceErrorKind::Validation {
                field: "prefix_path",
            },
            "odd text",
        ),
    );
    assert_eq!(
        state.field_error(InstallField::PrefixPath),
        Some("odd text")
    );
    state.show(
        None,
        &ServiceError::new(ServiceErrorKind::Internal, "general"),
    );
    assert_eq!(state.field_error(InstallField::PrefixPath), None);
    assert_eq!(state.general_error(), Some("general"));
    state.clear();
    assert!(state.is_empty());
}

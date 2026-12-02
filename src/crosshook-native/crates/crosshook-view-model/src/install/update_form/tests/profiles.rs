//! The profile list and selection (Classic `loadProfiles`,
//! `populateFromProfile`), field edits and the chooser, and the pure error
//! classifiers.

use super::*;

#[test]
fn mount_lists_the_profiles_and_reports_skips() {
    let mut model = UpdateGameModel::new();
    assert_eq!(model.reduce(I::Mount), vec![E::LoadProfiles { request: 1 }]);
    assert!(model.is_loading_profiles());
    assert_eq!(model.profile_placeholder(), "Loading profiles...");
    assert!(model.profiles().is_empty());
    assert!(model
        .reduce(loaded(1, Ok(list(&["alpha", "beta"], 2))))
        .is_empty());
    assert_eq!(
        model.profiles(),
        ["alpha", "beta"].map(String::from).as_slice()
    );
    assert!(!model.is_loading_profiles());
    assert_eq!(
        model.profiles_error(),
        Some("2 profile(s) could not be loaded.")
    );
    assert_eq!(model.profile_placeholder(), "Select a profile");
    assert!(!model.can_start(), "no profile is selected yet");
}

#[test]
fn an_empty_list_has_its_own_placeholder() {
    let mut model = UpdateGameModel::new();
    let _ = model.reduce(I::Mount);
    assert!(model.reduce(loaded(1, Ok(list(&[], 0)))).is_empty());
    assert!(model.profiles().is_empty());
    assert_eq!(model.profile_placeholder(), "No proton_run profiles found");
    assert_eq!(model.profiles_error(), None);
}

#[test]
fn a_failed_list_shows_the_prefixed_error_and_empties_the_list() {
    let mut model = listed();
    // A reload keeps the previous list while loading.
    assert_eq!(
        model.reduce(I::ReloadProfiles),
        vec![E::LoadProfiles { request: 2 }]
    );
    assert!(model.is_loading_profiles());
    assert_eq!(model.profiles().len(), 2);
    assert!(model
        .reduce(loaded(2, Err(error(ServiceErrorKind::Io, "db locked"))))
        .is_empty());
    assert!(model.profiles().is_empty());
    assert_eq!(
        model.profiles_error(),
        Some("Failed to load profiles: db locked")
    );
    assert_eq!(model.profile_placeholder(), "Select a profile");
    // The next successful list clears the error.
    let _ = model.reduce(I::ReloadProfiles);
    assert!(model.reduce(loaded(3, Ok(list(&["alpha"], 0)))).is_empty());
    assert_eq!(model.profiles_error(), None);
    assert_eq!(model.profiles(), ["alpha"].map(String::from).as_slice());
}

#[test]
fn a_cancelled_list_answer_keeps_nothing() {
    let mut model = UpdateGameModel::new();
    let _ = model.reduce(I::Mount);
    assert!(model
        .reduce(loaded(1, Err(error(ServiceErrorKind::Cancelled, "closed"))))
        .is_empty());
    assert!(!model.is_loading_profiles());
    assert!(model.profiles().is_empty());
    assert_eq!(model.profiles_error(), None);
}

#[test]
fn only_the_newest_list_applies() {
    let mut model = UpdateGameModel::new();
    let _ = model.reduce(I::Mount);
    let _ = model.reduce(I::ReloadProfiles);
    assert!(model.reduce(loaded(1, Ok(list(&["stale"], 0)))).is_empty());
    assert!(model.is_loading_profiles());
    assert!(model.profiles().is_empty());
    assert!(model.reduce(loaded(2, Ok(list(&["fresh"], 0)))).is_empty());
    assert_eq!(model.profiles(), ["fresh"].map(String::from).as_slice());
    assert!(model.reduce(loaded(1, Ok(list(&["stale"], 0)))).is_empty());
    assert_eq!(model.profiles(), ["fresh"].map(String::from).as_slice());
}

#[test]
fn selecting_a_profile_loads_it_and_fills_the_form() {
    let mut model = listed();
    assert!(model
        .reduce(I::SelectProfile {
            name: "   ".to_owned()
        })
        .is_empty());
    assert_eq!(
        model.reduce(I::SelectProfile {
            name: "alpha".to_owned(),
        }),
        vec![E::LoadProfile {
            request: 2,
            name: "alpha".to_owned(),
        }]
    );
    assert_eq!(model.loading_profile(), Some("alpha"));
    assert_eq!(model.selected_profile(), "", "set once it loaded");
    assert_eq!(
        model.reduce(selected("alpha", 2, Ok(source()))),
        Vec::<UpdateEffect>::new()
    );
    assert_eq!(model.loading_profile(), None);
    assert_eq!(model.field_text(UpdateField::ProfileName), "alpha");
    assert_eq!(model.field_text(UpdateField::ProtonPath), PROTON);
    assert_eq!(model.field_text(UpdateField::PrefixPath), PREFIX);
    assert_eq!(model.selected_profile(), "alpha");
    assert_eq!(
        model.cover_source(),
        Some(&UpdateCoverSource {
            steam_app_id: Some("1599470".to_owned()),
            custom_cover_art_path: "/covers/gow.png".to_owned(),
        })
    );
    assert!(!model.can_start(), "the updater is still missing");
    // The paths stay editable after the selection.
    assert!(model
        .reduce(set(UpdateField::ProtonPath, "/other/proton"))
        .is_empty());
    assert_eq!(model.field_text(UpdateField::ProtonPath), "/other/proton");
    assert!(model
        .reduce(set(UpdateField::UpdaterPath, UPDATER))
        .is_empty());
    assert!(model.can_start());
    // Re-selecting the same profile reloads it and resets the paths.
    let _ = model.reduce(I::SelectProfile {
        name: "alpha".to_owned(),
    });
    assert!(model.reduce(selected("alpha", 3, Ok(source()))).is_empty());
    assert_eq!(model.field_text(UpdateField::ProtonPath), PROTON);
    assert_eq!(model.field_text(UpdateField::UpdaterPath), UPDATER);
}

#[test]
fn a_profile_without_a_steam_app_id_has_no_steam_cover() {
    let mut model = listed();
    let _ = model.reduce(I::SelectProfile {
        name: "alpha".to_owned(),
    });
    let plain = UpdateProfileSource {
        steam_app_id: "  ".to_owned(),
        custom_cover_art_path: String::new(),
        ..source()
    };
    assert!(model.reduce(selected("alpha", 2, Ok(plain))).is_empty());
    assert_eq!(
        model.cover_source(),
        Some(&UpdateCoverSource {
            steam_app_id: None,
            custom_cover_art_path: String::new(),
        })
    );
}

#[test]
fn a_failed_profile_load_shows_the_general_error_and_keeps_the_form() {
    let mut model = ready();
    assert_eq!(
        model.reduce(I::SelectProfile {
            name: "beta".to_owned(),
        }),
        vec![E::LoadProfile {
            request: 3,
            name: "beta".to_owned(),
        }]
    );
    assert!(model
        .reduce(selected(
            "beta",
            3,
            Err(error(ServiceErrorKind::Io, "db locked"))
        ))
        .is_empty());
    assert_eq!(
        model.general_error(),
        Some("Failed to load profile \"beta\": db locked")
    );
    assert_eq!(model.selected_profile(), "alpha");
    assert_eq!(model.field_text(UpdateField::ProfileName), "alpha");
    assert_eq!(model.loading_profile(), None);
    assert!(
        model.can_start(),
        "the previous selection still fills the form"
    );
    // A successful load clears the error.
    let _ = model.reduce(I::SelectProfile {
        name: "beta".to_owned(),
    });
    assert!(model.reduce(selected("beta", 4, Ok(source()))).is_empty());
    assert_eq!(model.general_error(), None);
    assert_eq!(model.selected_profile(), "beta");
}

#[test]
fn only_the_newest_selection_applies() {
    let mut model = listed();
    let _ = model.reduce(I::SelectProfile {
        name: "alpha".to_owned(),
    });
    let _ = model.reduce(I::SelectProfile {
        name: "beta".to_owned(),
    });
    assert!(model.reduce(selected("alpha", 2, Ok(source()))).is_empty());
    assert_eq!(model.selected_profile(), "");
    assert_eq!(model.loading_profile(), Some("beta"));
    assert!(model.reduce(selected("beta", 3, Ok(source()))).is_empty());
    assert_eq!(model.selected_profile(), "beta");
    assert_eq!(model.field_text(UpdateField::ProfileName), "beta");
}

#[test]
fn a_later_profile_load_cannot_change_the_confirmed_update_request() {
    let mut model = ready();
    let confirmed = model.form().clone();
    // A new selection is still loading: Apply Update is blocked.
    assert_eq!(
        model.reduce(I::SelectProfile {
            name: "beta".to_owned(),
        }),
        vec![E::LoadProfile {
            request: 3,
            name: "beta".to_owned(),
        }]
    );
    assert!(!model.can_start());
    assert!(model.reduce(I::StartPressed).is_empty());
    // Even after it lands, the request shown in the existing confirmation is
    // the one that is validated and started, never the later profile.
    assert!(model.reduce(selected("beta", 3, Ok(source()))).is_empty());
    assert_eq!(model.field_text(UpdateField::ProfileName), "beta");
    assert_eq!(
        model.reduce(I::StartConfirmed),
        vec![validate(1, &confirmed)]
    );
    assert_eq!(
        model.reduce(I::Validated {
            generation: 1,
            outcome: V::Passed,
        }),
        vec![start(1, &confirmed)]
    );
}

#[test]
fn a_selection_cannot_be_made_while_an_update_is_in_flight() {
    let mut model = running();
    assert!(model
        .reduce(I::SelectProfile {
            name: "beta".to_owned(),
        })
        .is_empty());
}

#[test]
fn edits_clear_their_error_and_only_the_editable_fields_change() {
    let mut model = ready();
    let _ = model.reduce(I::StartConfirmed);
    let _ = model.reduce(I::Validated {
        generation: 1,
        outcome: V::Invalid(UpdateValidationError::PrefixPathNotDirectory),
    });
    assert!(model.field_error(UpdateField::PrefixPath).is_some());
    assert!(model
        .reduce(set(UpdateField::UpdaterPath, "/other.exe"))
        .is_empty());
    assert!(model.field_error(UpdateField::PrefixPath).is_some());
    assert!(model
        .reduce(set(UpdateField::PrefixPath, "/other/prefix"))
        .is_empty());
    assert_eq!(model.field_error(UpdateField::PrefixPath), None);
    // The profile name comes from the selection; the Steam client path is never sent.
    assert!(model
        .reduce(set(UpdateField::ProfileName, "hijacked"))
        .is_empty());
    assert_eq!(model.field_text(UpdateField::ProfileName), "alpha");
    assert!(model
        .reduce(set(UpdateField::SteamClientInstallPath, "/steam/client"))
        .is_empty());
    assert_eq!(model.field_text(UpdateField::SteamClientInstallPath), "");
    // An updater path of whitespace does not enable Apply Update.
    assert!(model
        .reduce(set(UpdateField::UpdaterPath, "   "))
        .is_empty());
    assert!(!model.can_start());
    assert!(model.reduce(I::StartPressed).is_empty());
    assert!(model.reduce(I::StartConfirmed).is_empty());
}

#[test]
fn browse_opens_the_chooser_and_a_picked_path_edits_the_field() {
    let mut model = ready();
    assert_eq!(
        model.reduce(I::Browse(UpdateField::UpdaterPath)),
        vec![E::PickPath {
            request: 3,
            field: UpdateField::UpdaterPath,
        }]
    );
    // A stale or foreign answer is ignored.
    assert!(model
        .reduce(I::PathPicked {
            request: 3,
            field: UpdateField::PrefixPath,
            result: Ok(Some("/wrong".to_owned())),
        })
        .is_empty());
    assert!(model
        .reduce(I::PathPicked {
            request: 9,
            field: UpdateField::UpdaterPath,
            result: Ok(Some("/wrong".to_owned())),
        })
        .is_empty());
    assert_eq!(model.field_text(UpdateField::PrefixPath), PREFIX);
    // A cancelled chooser changes nothing.
    assert!(model
        .reduce(I::PathPicked {
            request: 3,
            field: UpdateField::UpdaterPath,
            result: Err(error(ServiceErrorKind::Cancelled, "closed")),
        })
        .is_empty());
    assert_eq!(model.general_error(), None);
    assert_eq!(model.field_text(UpdateField::UpdaterPath), UPDATER);

    assert_eq!(
        model.reduce(I::Browse(UpdateField::PrefixPath)),
        vec![E::PickPath {
            request: 4,
            field: UpdateField::PrefixPath,
        }]
    );
    assert!(model
        .reduce(I::PathPicked {
            request: 4,
            field: UpdateField::PrefixPath,
            result: Ok(Some("/picked/prefix".to_owned())),
        })
        .is_empty());
    assert_eq!(model.field_text(UpdateField::PrefixPath), "/picked/prefix");

    // A failed chooser shows the typed-path fallback.
    let _ = model.reduce(I::Browse(UpdateField::ProtonPath));
    assert!(model
        .reduce(I::PathPicked {
            request: 5,
            field: UpdateField::ProtonPath,
            result: Err(error(ServiceErrorKind::Unavailable, "no portal")),
        })
        .is_empty());
    assert_eq!(
        model.general_error(),
        Some("no portal Type the path instead.")
    );
    // Fields without a Browse button open nothing.
    assert!(model.reduce(I::Browse(UpdateField::ProfileName)).is_empty());
}

#[test]
fn the_pure_classifiers_name_every_failure() {
    use crate::install::{update_start_failure, update_validation_failure};
    assert_eq!(
        update_validation_failure(ServiceError::new(ServiceErrorKind::Internal, "boom")),
        UpdateValidationOutcome::Failed(ServiceError::new(ServiceErrorKind::Internal, "boom"))
    );
    assert_eq!(
        update_validation_failure(ServiceError::validation(
            "prefix_path",
            "The prefix path must be a directory."
        )),
        UpdateValidationOutcome::Invalid(UpdateValidationError::PrefixPathNotDirectory)
    );
    // The text alone names the variant, whatever the field id says.
    assert_eq!(
        update_validation_failure(ServiceError::validation(
            "something",
            "A Proton path is required."
        )),
        UpdateValidationOutcome::Invalid(UpdateValidationError::ProtonPathRequired)
    );

    let busy = ServiceError::new(
        ServiceErrorKind::Conflict,
        crate::install::OWNER_BUSY_MESSAGE,
    );
    assert_eq!(update_start_failure(busy), UpdateStartError::Busy);
    let prefix_busy = ServiceError::new(
        ServiceErrorKind::Conflict,
        "another operation is already running for this prefix",
    );
    assert_eq!(
        update_start_failure(prefix_busy.clone()),
        UpdateStartError::Runtime(prefix_busy)
    );
    assert_eq!(
        update_start_failure(ServiceError::new(ServiceErrorKind::Cancelled, "x")),
        UpdateStartError::Cancelled
    );
    let odd = ServiceError::validation("updater_path", "odd text");
    assert!(matches!(update_start_failure(odd.clone()), UpdateStartError::Field(e) if e == odd));
    assert_eq!(
        update_start_failure(ServiceError::validation(
            "updater_path",
            "The updater executable path is required."
        )),
        UpdateStartError::Validation(UpdateValidationError::UpdaterPathRequired)
    );
}

//! The suggested default prefix: when it is asked for, when it fills the
//! form, the generation guard, and the start's own resolution (Classic
//! `resolveDefaultPrefixPath`, `lastAutoSuggestedPrefixRef` and
//! `startInstall`).

use super::*;

fn resolve(request: u64, path: &str) -> I {
    I::DefaultPrefixResolved {
        request,
        result: Ok(path.to_owned()),
    }
}

/// A native install needs no prefix for its gate, so a blank prefix reaches
/// the start's own resolution (Classic's defensive `startInstall` branch).
fn native_with_blank_prefix() -> InstallGameModel {
    let mut model = filled();
    assert!(model
        .reduce(set(InstallField::RunnerMethod, "native"))
        .is_empty());
    assert!(model.reduce(set(InstallField::PrefixPath, "")).is_empty());
    assert!(model.required_fields().is_ready());
    assert!(model.can_start());
    model
}

fn fail(request: u64, message: &str) -> I {
    I::DefaultPrefixResolved {
        request,
        result: Err(error(ServiceErrorKind::Unavailable, message)),
    }
}

#[test]
fn typing_a_profile_name_asks_for_the_suggested_prefix_of_the_trimmed_name() {
    let mut model = InstallGameModel::new();
    assert_eq!(
        model.reduce(set(InstallField::ProfileName, "  God of War  ")),
        vec![E::ResolveDefaultPrefix {
            request: 1,
            profile_name: "God of War".to_owned(),
        }]
    );
    assert_eq!(model.default_prefix_state(), DefaultPrefixState::Loading);
    assert!(model.is_resolving_default_prefix());
    assert_eq!(model.prefix_state_label(), "Resolving default prefix...");
    assert_eq!(
        model.status_text(),
        "Resolving the default prefix path from the current profile name."
    );
    assert_eq!(
        model.hint_text(),
        "As you type the profile name, CrossHook will resolve a default prefix under your local data directory.",
        "the hint does not change while loading"
    );
    assert_eq!(
        model.actions_guidance(),
        "Resolving the suggested prefix path before install."
    );
    assert_eq!(model.default_prefix_path(), "");
    assert_eq!(model.default_prefix_error(), None);

    // Every edit of a non-blank name asks again (the screen debounces).
    assert_eq!(
        model.reduce(set(InstallField::ProfileName, "God of War ")),
        vec![E::ResolveDefaultPrefix {
            request: 2,
            profile_name: "God of War".to_owned(),
        }]
    );

    // A blank name resets the suggestion without asking.
    assert!(model
        .reduce(set(InstallField::ProfileName, "   "))
        .is_empty());
    assert_eq!(model.default_prefix_state(), DefaultPrefixState::Idle);
    assert_eq!(model.default_prefix_path(), "");
    assert_eq!(model.prefix_state_label(), "Awaiting profile name");
    assert_eq!(
        model.status_text(),
        "Fill the install form to resolve a default prefix and launch the installer."
    );
}

#[test]
fn the_suggestion_fills_an_empty_prefix_and_follows_the_name() {
    let mut model = InstallGameModel::new();
    let _ = model.reduce(set(InstallField::ProfileName, "alpha"));
    assert!(model.reduce(resolve(1, "/prefixes/alpha")).is_empty());
    assert_eq!(
        model.field_text(InstallField::PrefixPath),
        "/prefixes/alpha"
    );
    assert_eq!(model.default_prefix_path(), "/prefixes/alpha");
    assert_eq!(model.default_prefix_state(), DefaultPrefixState::Ready);
    assert!(!model.is_resolving_default_prefix());
    assert_eq!(model.prefix_state_label(), "Default prefix resolved");
    assert_eq!(
        model.status_text(),
        "Install fields are ready. CrossHook will use the suggested default prefix unless you override it."
    );
    assert_eq!(
        model.hint_text(),
        "CrossHook keeps the suggested prefix path editable so you can override it before running the installer."
    );
    assert_eq!(
        model.actions_guidance(),
        "The generated profile stays editable until the modal save step."
    );

    // Renaming asks again and the new suggestion replaces the old one.
    assert_eq!(
        model.reduce(set(InstallField::ProfileName, "beta")),
        vec![E::ResolveDefaultPrefix {
            request: 2,
            profile_name: "beta".to_owned(),
        }]
    );
    // While loading, the previous suggestion stays shown.
    assert_eq!(model.default_prefix_path(), "/prefixes/alpha");
    assert_eq!(
        model.field_text(InstallField::PrefixPath),
        "/prefixes/alpha"
    );
    assert!(model.reduce(resolve(2, "/prefixes/beta")).is_empty());
    assert_eq!(model.field_text(InstallField::PrefixPath), "/prefixes/beta");

    // Clearing the prefix lets the next suggestion in again.
    assert!(model.reduce(set(InstallField::PrefixPath, "")).is_empty());
    let _ = model.reduce(set(InstallField::ProfileName, "gamma"));
    assert!(model.reduce(resolve(3, "/prefixes/gamma")).is_empty());
    assert_eq!(
        model.field_text(InstallField::PrefixPath),
        "/prefixes/gamma"
    );
}

#[test]
fn a_typed_prefix_is_never_overwritten() {
    let mut model = InstallGameModel::new();
    let _ = model.reduce(set(InstallField::ProfileName, "alpha"));
    assert!(model
        .reduce(set(InstallField::PrefixPath, "/mine"))
        .is_empty());
    assert!(model.reduce(resolve(1, "/prefixes/alpha")).is_empty());
    assert_eq!(model.field_text(InstallField::PrefixPath), "/mine");
    // The suggestion itself is still reported.
    assert_eq!(model.default_prefix_path(), "/prefixes/alpha");
    assert_eq!(model.default_prefix_state(), DefaultPrefixState::Ready);

    let _ = model.reduce(set(InstallField::ProfileName, "beta"));
    assert!(model.reduce(resolve(2, "/prefixes/beta")).is_empty());
    assert_eq!(model.field_text(InstallField::PrefixPath), "/mine");

    // An edit of a suggestion makes it the user's.
    let mut model = InstallGameModel::new();
    let _ = model.reduce(set(InstallField::ProfileName, "alpha"));
    assert!(model.reduce(resolve(1, "/prefixes/alpha")).is_empty());
    assert!(model
        .reduce(set(InstallField::PrefixPath, "/prefixes/alpha-edited"))
        .is_empty());
    let _ = model.reduce(set(InstallField::ProfileName, "beta"));
    assert!(model.reduce(resolve(2, "/prefixes/beta")).is_empty());
    assert_eq!(
        model.field_text(InstallField::PrefixPath),
        "/prefixes/alpha-edited"
    );
    assert_eq!(model.default_prefix_path(), "/prefixes/beta");
}

#[test]
fn only_the_newest_suggestion_applies() {
    // The older answer lands first.
    let mut model = InstallGameModel::new();
    let _ = model.reduce(set(InstallField::ProfileName, "a"));
    let _ = model.reduce(set(InstallField::ProfileName, "ab"));
    assert!(model.reduce(resolve(1, "/prefixes/a")).is_empty());
    assert_eq!(model.default_prefix_state(), DefaultPrefixState::Loading);
    assert_eq!(model.field_text(InstallField::PrefixPath), "");
    assert!(model.reduce(resolve(2, "/prefixes/ab")).is_empty());
    assert_eq!(model.default_prefix_state(), DefaultPrefixState::Ready);
    assert_eq!(model.field_text(InstallField::PrefixPath), "/prefixes/ab");

    // The newer answer lands first; the older one changes nothing.
    let mut model = InstallGameModel::new();
    let _ = model.reduce(set(InstallField::ProfileName, "a"));
    let _ = model.reduce(set(InstallField::ProfileName, "ab"));
    assert!(model.reduce(resolve(2, "/prefixes/ab")).is_empty());
    assert!(model.reduce(resolve(1, "/prefixes/a")).is_empty());
    assert_eq!(model.default_prefix_state(), DefaultPrefixState::Ready);
    assert_eq!(model.default_prefix_path(), "/prefixes/ab");
    assert_eq!(model.field_text(InstallField::PrefixPath), "/prefixes/ab");
    // An unknown request is ignored too.
    assert!(model.reduce(resolve(9, "/prefixes/x")).is_empty());
    assert_eq!(model.default_prefix_path(), "/prefixes/ab");
}

#[test]
fn a_failed_resolution_is_reported_and_leaves_the_gate_closed() {
    let mut model = InstallGameModel::new();
    let _ = model.reduce(set(InstallField::ProfileName, "alpha"));
    assert!(model
        .reduce(fail(1, "home directory unavailable"))
        .is_empty());
    assert_eq!(model.default_prefix_state(), DefaultPrefixState::Failed);
    assert_eq!(model.default_prefix_path(), "");
    assert_eq!(
        model.default_prefix_error(),
        Some("home directory unavailable")
    );
    assert_eq!(model.prefix_state_label(), "Default prefix unavailable");
    assert_eq!(model.hint_text(), "home directory unavailable");
    assert_eq!(model.field_text(InstallField::PrefixPath), "");
    // The failure itself does not block the start (nothing is loading); the
    // gate does, because `proton_run` needs a prefix.
    assert!(!model.is_resolving_default_prefix());
    for intent in [
        set(InstallField::DisplayName, GAME),
        set(InstallField::InstallerPath, INSTALLER),
        set(InstallField::ProtonPath, PROTON),
    ] {
        assert!(model.reduce(intent).is_empty());
    }
    assert_eq!(
        model.required_fields().first_missing_id(),
        Some("runtime-prefix-path")
    );
    assert!(!model.can_start());
    assert!(model.reduce(I::StartConfirmed).is_empty());
    // Typing a prefix satisfies the gate.
    assert!(model
        .reduce(set(InstallField::PrefixPath, "/typed"))
        .is_empty());
    assert!(model.can_start());

    // A new edit clears the error and asks again.
    let _ = model.reduce(set(InstallField::ProfileName, "beta"));
    assert_eq!(model.default_prefix_state(), DefaultPrefixState::Loading);
    assert_eq!(model.default_prefix_error(), None);
    assert_eq!(
        model.hint_text(),
        "As you type the profile name, CrossHook will resolve a default prefix under your local data directory."
    );
}

#[test]
fn an_empty_suggestion_is_reported_ready_and_changes_nothing() {
    let mut model = InstallGameModel::new();
    let _ = model.reduce(set(InstallField::ProfileName, "alpha"));
    assert!(model.reduce(resolve(1, "")).is_empty());
    assert_eq!(model.default_prefix_state(), DefaultPrefixState::Ready);
    assert_eq!(model.default_prefix_path(), "");
    assert_eq!(model.field_text(InstallField::PrefixPath), "");
    assert_eq!(model.prefix_state_label(), "Default prefix resolved");
}

#[test]
fn a_start_with_a_blank_prefix_resolves_its_own_and_writes_the_form() {
    let mut model = native_with_blank_prefix();
    assert_eq!(
        model.reduce(I::StartConfirmed),
        vec![E::ResolveDefaultPrefix {
            request: 2,
            profile_name: NAME.to_owned(),
        }]
    );
    assert_eq!(model.default_prefix_state(), DefaultPrefixState::Loading);
    assert_eq!(model.stage(), S::Preparing);
    let expected = InstallGameForm {
        prefix_path: "/prefixes/fresh".to_owned(),
        ..model.form().clone()
    };
    assert_eq!(
        model.reduce(resolve(2, "/prefixes/fresh")),
        vec![E::Validate {
            generation: 1,
            request: expected,
        }]
    );
    assert_eq!(
        model.field_text(InstallField::PrefixPath),
        "/prefixes/fresh"
    );
    assert_eq!(model.default_prefix_path(), "/prefixes/fresh");
    assert_eq!(model.default_prefix_state(), DefaultPrefixState::Ready);
}

#[test]
fn the_start_resolution_counts_as_the_previous_suggestion() {
    // After the start's own resolution, the next suggestion still replaces
    // the prefix the service suggested (Classic's `lastAutoSuggestedPrefix`).
    let mut model = native_with_blank_prefix();
    let _ = model.reduce(I::StartConfirmed);
    assert_eq!(
        model.reduce(resolve(2, "/prefixes/fresh")).len(),
        1,
        "the start's resolution is followed by validation"
    );
    // Cancel while validating, then rename: the suggestion follows.
    assert_eq!(model.reduce(I::Cancel), vec![E::CancelRun]);
    assert!(model
        .reduce(I::Validated {
            generation: 1,
            outcome: V::Passed,
        })
        .is_empty());
    assert_eq!(model.stage(), S::Cancelled);
    let _ = model.reduce(set(InstallField::ProfileName, "renamed"));
    assert!(model.reduce(resolve(3, "/prefixes/renamed")).is_empty());
    assert_eq!(
        model.field_text(InstallField::PrefixPath),
        "/prefixes/renamed"
    );
}

#[test]
fn a_failed_start_resolution_validates_the_blank_prefix() {
    let mut model = native_with_blank_prefix();
    let _ = model.reduce(I::StartConfirmed);
    let expected = InstallGameForm {
        prefix_path: String::new(),
        ..model.form().clone()
    };
    assert_eq!(
        model.reduce(fail(2, "home directory unavailable")),
        vec![E::Validate {
            generation: 1,
            request: expected,
        }]
    );
    assert_eq!(model.field_text(InstallField::PrefixPath), "");
    assert_eq!(model.default_prefix_state(), DefaultPrefixState::Failed);
    assert_eq!(
        model.default_prefix_error(),
        Some("home directory unavailable")
    );
    assert_eq!(model.stage(), S::Preparing);
    // The backend is authoritative: a native install still needs a prefix.
    assert!(model
        .reduce(I::Validated {
            generation: 1,
            outcome: V::Invalid(InstallValidationError::PrefixPathRequired),
        })
        .is_empty());
    assert_eq!(model.stage(), S::Idle);
    assert_eq!(
        model.field_error(InstallField::PrefixPath),
        Some("A prefix path is required.")
    );
}

#[test]
fn cancel_during_the_start_resolution_prevents_validation() {
    let mut model = native_with_blank_prefix();
    let _ = model.reduce(I::StartConfirmed);
    assert_eq!(model.reduce(I::Cancel), vec![E::CancelRun]);
    assert_eq!(model.stage(), S::Cancelling);
    assert!(model.reduce(resolve(2, "/prefixes/fresh")).is_empty());
    assert_eq!(model.stage(), S::Cancelled);
    assert_eq!(
        model.field_text(InstallField::PrefixPath),
        "",
        "a cancelled start writes nothing"
    );
    assert!(model.can_start(), "the native gate needs no prefix");
}

#[test]
fn reset_invalidates_in_flight_requests() {
    let mut model = InstallGameModel::new();
    let _ = model.reduce(set(InstallField::ProfileName, "alpha"));
    assert!(model.reduce(I::Reset).is_empty());
    assert!(model.reduce(resolve(1, "/prefixes/alpha")).is_empty());
    assert_eq!(model.default_prefix_state(), DefaultPrefixState::Idle);
    assert_eq!(model.default_prefix_path(), "");
    assert_eq!(model.field_text(InstallField::PrefixPath), "");
    assert_eq!(model.field_text(InstallField::ProfileName), "");
}

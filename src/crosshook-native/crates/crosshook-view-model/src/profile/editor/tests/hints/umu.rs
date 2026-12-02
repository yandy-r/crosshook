//! umu coverage hint: Classic's app-id precedence, the effective runner,
//! request cadence (never per keystroke, once per runner and app id),
//! visibility and exact text, errors and stale answers.

use super::*;

const APP_ID: ProfileField = ProfileField::RuntimeSteamAppId;

#[test]
fn umu_app_id_follows_classic_resolve_umu_app_id() {
    let mut draft = ProfileDraft::default();
    assert_eq!(draft.runtime.umu_app_id(), "");
    draft.runtime.runtime_steam_app_id = " 570 ".to_owned();
    assert_eq!(draft.runtime.umu_app_id(), "570");
    draft.runtime.steam_app_id = "440".to_owned();
    assert_eq!(draft.runtime.umu_app_id(), "440", "steam.app_id wins");
    draft.runtime.umu_game_id = " umu-42 ".to_owned();
    assert_eq!(draft.runtime.umu_app_id(), "umu-42", "umu_game_id wins");
    draft.runtime.umu_game_id = "   ".to_owned();
    assert_eq!(draft.runtime.umu_app_id(), "440", "a blank override skips");
    // Unlike the art app id this does not depend on the method: the art id
    // prefers the runtime id outside Steam, the umu id always the Steam one.
    for method in [LaunchMethod::ProtonRun, LaunchMethod::Native] {
        draft.runtime.launch_method = method;
        assert_eq!(draft.runtime.umu_app_id(), "440");
        assert_eq!(draft.runtime.art_app_id(), "570");
    }
    draft.runtime.launch_method = LaunchMethod::SteamApplaunch;
    assert_eq!(draft.runtime.umu_app_id(), "440");
    assert_eq!(draft.runtime.art_app_id(), "440");
    // The override is loaded context: no field edits it, so the form never
    // sees it as dirty.
    for &field in ALL_FIELDS {
        assert_ne!(field.id(), "runtime.umu_game_id");
    }
}

#[test]
fn the_effective_runner_is_the_override_else_the_global_default() {
    let mut editor = Editor::default();
    assert_eq!(editor.effective_umu_preference(), UmuPreference::Auto);
    editor.reduce(Intent::ContextLoaded(Ok(umu_context())));
    assert_eq!(editor.effective_umu_preference(), UmuPreference::Umu);
    assert!(!editor.hints_in_flight(), "no profile: nothing to check");
    // The override wins over the global default.
    let mut draft = saved_draft();
    draft.runtime.umu_preference = Some(UmuPreference::Proton);
    editor.reduce(Intent::Open(OpenTarget::Existing("Alpha".to_owned())));
    editor.reduce(loaded_as(Some("Alpha"), draft));
    assert_eq!(editor.effective_umu_preference(), UmuPreference::Proton);
    assert_eq!(editor.umu_coverage_note(), None);
}

#[test]
fn the_override_opts_in_and_a_pair_is_asked_once() {
    let mut draft = saved_draft();
    draft.runtime.runtime_steam_app_id = " 570 ".to_owned();
    let mut editor = opening(context(), OpenTarget::Existing("Alpha".to_owned()));
    // The global runner is `auto`: there is nothing to check.
    let effects = editor.reduce(loaded_as(Some("Alpha"), draft));
    assert_eq!(
        effects,
        [
            installs_effect(2, Some("/steam")),
            metadata_effect(3, "570"),
            suggestion_effect(4, "Alpha Game", Some("/steam")),
        ]
    );
    for answer in neutral(&effects) {
        editor.reduce(answer);
    }
    assert!(!editor.hints_in_flight());
    assert_eq!(editor.umu_coverage(), CsvCoverage::Unknown);
    assert_eq!(editor.umu_coverage_note(), None);
    // The override opts in: the check runs at once, with the trimmed id.
    assert_eq!(
        editor.reduce(Intent::SetUmuPreference(Some(UmuPreference::Umu))),
        [umu_effect(5, "570")]
    );
    assert!(editor.hints_in_flight());
    assert_eq!(editor.umu_coverage(), CsvCoverage::Unknown, "pending");
    assert_eq!(editor.umu_coverage_note(), None);
    // The same pair is not asked twice, and a stale answer changes nothing.
    assert_eq!(
        editor.reduce(Intent::SetUmuPreference(Some(UmuPreference::Umu))),
        []
    );
    assert_eq!(editor.reduce(Intent::Blur(APP_ID)), []);
    editor.reduce(coverage_loaded(4, Ok(CsvCoverage::Found)));
    assert!(editor.hints_in_flight());
    editor.reduce(coverage_loaded(5, Ok(CsvCoverage::Missing)));
    assert!(!editor.hints_in_flight());
    assert_eq!(editor.umu_coverage(), CsvCoverage::Missing);
    let note = editor
        .umu_coverage_note()
        .expect("missing coverage shows the note");
    assert_eq!(note.app_id, "570");
    assert_eq!(
        note.tooltip,
        "umu has no known entry for Steam app id 570 in the current umu database. The database only \
         tracks titles needing protonfixes \u{2014} most titles work fine without an entry."
    );
    assert_eq!(
        note.hint,
        "umu has no known entry for this app id in the current umu database. The database only \
         tracks titles needing protonfixes \u{2014} most titles work fine without an entry."
    );
    assert_eq!(note.tooltip, UMU_COVERAGE_TOOLTIP.replace("{id}", "570"));
    assert_eq!(note.hint, UMU_COVERAGE_HINT);
    // Another runner hides the note and forgets the answer.
    editor.reduce(Intent::SetUmuPreference(Some(UmuPreference::Proton)));
    assert_eq!(editor.umu_coverage_note(), None);
    assert_eq!(editor.umu_coverage(), CsvCoverage::Unknown);
    assert_eq!(
        editor.reduce(Intent::SetUmuPreference(Some(UmuPreference::Umu))),
        [umu_effect(6, "570")],
        "a pair is asked again once it was left"
    );
}

#[test]
fn the_global_runner_arrives_with_the_context_and_another_method_only_hides() {
    let mut draft = saved_draft();
    draft.runtime.steam_app_id = "440".to_owned();
    // Loaded before the context: the runner is unknown (`Auto`), so no
    // check; the metadata lookup and the suggestion do not wait for it.
    let mut editor = Editor::default();
    editor.reduce(Intent::Open(OpenTarget::Existing("Alpha".to_owned())));
    let effects = editor.reduce(loaded_as(Some("Alpha"), draft));
    assert_eq!(
        effects,
        [
            metadata_effect(2, "440"),
            suggestion_effect(3, "Alpha Game", None),
        ]
    );
    for answer in neutral(&effects) {
        editor.reduce(answer);
    }
    assert!(!editor.hints_in_flight());
    // The context brings the global `umu` runner and the Steam root: the
    // check follows, and so does the suggestion under the new root.
    let effects = editor.reduce(Intent::ContextLoaded(Ok(umu_context())));
    assert_eq!(
        effects,
        [
            installs_effect(4, Some("/steam")),
            umu_effect(5, "440"),
            suggestion_effect(6, "Alpha Game", Some("/steam")),
        ]
    );
    editor.reduce(installs_loaded(4));
    editor.reduce(suggestion_loaded(6, no_suggestion()));
    editor.reduce(coverage_loaded(5, Ok(CsvCoverage::Missing)));
    assert!(!editor.hints_in_flight());
    let note = editor
        .umu_coverage_note()
        .expect("missing coverage shows the note");
    assert_eq!(
        note.app_id, "440",
        "steam.app_id before runtime.steam_app_id"
    );
    // Another method hides the note; the answer is kept and nothing is
    // asked again, so returning to proton_run shows it at once.
    editor.reduce(Intent::SetLaunchMethod(LaunchMethod::Native));
    assert_eq!(editor.umu_coverage_note(), None);
    assert_eq!(editor.umu_coverage(), CsvCoverage::Missing);
    editor.reduce(Intent::SetLaunchMethod(LaunchMethod::ProtonRun));
    assert_eq!(editor.umu_coverage_note(), Some(note));
    // A failed load of the context leaves Classic's default.
    let mut failed = Editor::default();
    failed.reduce(Intent::ContextLoaded(Err(ServiceError::new(
        ServiceErrorKind::Unavailable,
        "settings unreadable",
    ))));
    assert_eq!(failed.effective_umu_preference(), UmuPreference::Auto);
    assert!(failed.profile_name_suggestions().is_empty());
}

#[test]
fn typing_never_asks_and_a_changed_id_hides_the_note_until_blur() {
    let mut draft = saved_draft();
    draft.runtime.umu_preference = Some(UmuPreference::Umu);
    let mut editor = opening(umu_context(), OpenTarget::Existing("Alpha".to_owned()));
    let effects = editor.reduce(loaded_as(Some("Alpha"), draft));
    assert_eq!(
        effects,
        [
            installs_effect(2, Some("/steam")),
            suggestion_effect(3, "Alpha Game", Some("/steam")),
        ]
    );
    for answer in neutral(&effects) {
        editor.reduce(answer);
    }
    for value in ["5", "57", "570"] {
        assert!(editor.reduce(text(APP_ID, value)).is_empty(), "{value:?}");
        assert_eq!(editor.umu_coverage(), CsvCoverage::Unknown);
        assert_eq!(editor.umu_coverage_note(), None);
    }
    assert!(!editor.hints_in_flight());
    // Blur commits the id: one check for the pair.
    assert_eq!(
        editor.reduce(Intent::Blur(APP_ID)),
        [umu_effect(4, "570"), metadata_effect(5, "570")]
    );
    editor.reduce(coverage_loaded(4, Ok(CsvCoverage::Missing)));
    let note = editor
        .umu_coverage_note()
        .expect("missing coverage shows the note");
    assert_eq!(note.app_id, "570");
    // Typing another id hides the note at once: the answer is not for it.
    assert!(editor.reduce(text(APP_ID, "5700")).is_empty());
    assert_eq!(editor.umu_coverage_note(), None);
    assert_eq!(editor.umu_coverage(), CsvCoverage::Unknown);
    // Typing the same id back shows the settled answer, and blur does not
    // ask again.
    assert!(editor.reduce(text(APP_ID, "570")).is_empty());
    assert_eq!(editor.umu_coverage_note(), Some(note));
    assert_eq!(editor.reduce(Intent::Blur(APP_ID)), []);
    // The same for the Steam App ID field.
    assert_eq!(editor.reduce(Intent::Blur(ProfileField::SteamAppId)), []);
}

#[test]
fn a_failed_check_is_unknown_and_hidden_and_a_cancelled_one_is_retried() {
    let mut draft = saved_draft();
    draft.runtime.umu_preference = Some(UmuPreference::Umu);
    draft.runtime.runtime_steam_app_id = "570".to_owned();
    let mut editor = opening(umu_context(), OpenTarget::Existing("Alpha".to_owned()));
    let effects = editor.reduce(loaded_as(Some("Alpha"), draft));
    assert_eq!(
        effects,
        [
            installs_effect(2, Some("/steam")),
            umu_effect(3, "570"),
            metadata_effect(4, "570"),
            suggestion_effect(5, "Alpha Game", Some("/steam")),
        ]
    );
    editor.reduce(installs_loaded(2));
    editor.reduce(suggestion_loaded(5, no_suggestion()));
    editor.reduce(metadata_loaded(
        4,
        Ok(lookup(SteamMetadataLookupState::Ready, "570", None)),
    ));
    editor.reduce(coverage_loaded(
        3,
        Err(ServiceError::new(
            ServiceErrorKind::Internal,
            "database unreadable",
        )),
    ));
    assert!(!editor.hints_in_flight());
    assert_eq!(editor.umu_coverage(), CsvCoverage::Unknown);
    assert_eq!(editor.umu_coverage_note(), None, "errors hide");
    assert!(editor.take_signals().is_empty(), "and stay silent");
    // Classic never retries the same pair.
    assert_eq!(editor.reduce(Intent::Blur(APP_ID)), []);
    // A cancelled check is asked again on the next trigger.
    assert!(editor.reduce(text(APP_ID, "5700")).is_empty());
    assert_eq!(
        editor.reduce(Intent::Blur(APP_ID)),
        [umu_effect(6, "5700"), metadata_effect(7, "5700")]
    );
    editor.reduce(coverage_loaded(
        6,
        Err(ServiceError::new(ServiceErrorKind::Cancelled, "")),
    ));
    assert_eq!(editor.umu_coverage(), CsvCoverage::Unknown);
    assert_eq!(
        editor.reduce(Intent::Blur(APP_ID)),
        [umu_effect(8, "5700")],
        "the metadata answer is kept; the cancelled check is retried"
    );
    editor.reduce(coverage_loaded(8, Ok(CsvCoverage::Found)));
    editor.reduce(metadata_loaded(
        7,
        Ok(lookup(SteamMetadataLookupState::Ready, "5700", None)),
    ));
    assert!(!editor.hints_in_flight());
    assert_eq!(editor.umu_coverage(), CsvCoverage::Found);
    assert_eq!(editor.umu_coverage_note(), None);
}

#[test]
fn hints_in_flight_reports_each_pending_request() {
    let mut draft = saved_draft();
    draft.runtime.umu_preference = Some(UmuPreference::Umu);
    draft.runtime.runtime_steam_app_id = "570".to_owned();
    let editor = Editor::default();
    assert!(!editor.hints_in_flight());
    let mut editor = opening(umu_context(), OpenTarget::Existing("Alpha".to_owned()));
    let effects = editor.reduce(loaded_as(Some("Alpha"), draft));
    assert_eq!(
        effects,
        [
            installs_effect(2, Some("/steam")),
            umu_effect(3, "570"),
            metadata_effect(4, "570"),
            suggestion_effect(5, "Alpha Game", Some("/steam")),
        ]
    );
    assert!(editor.hints_in_flight());
    // Settling one request at a time keeps the flag set until the last; the
    // Proton list is not a hint and does not count.
    editor.reduce(installs_loaded(2));
    assert!(editor.hints_in_flight());
    editor.reduce(coverage_loaded(3, Ok(CsvCoverage::Found)));
    assert!(editor.hints_in_flight());
    editor.reduce(metadata_loaded(
        4,
        Ok(lookup(SteamMetadataLookupState::Ready, "570", None)),
    ));
    assert!(editor.hints_in_flight());
    editor.reduce(suggestion_loaded(5, Ok(missing("GE-Proton9-27"))));
    assert!(!editor.hints_in_flight());
    // An install started from the banner counts as pending.
    assert_eq!(
        editor.reduce(Intent::InstallSuggestedProton),
        [install_effect(6, "GE-Proton9-27")]
    );
    assert!(editor.hints_in_flight());
    // Stale answers change nothing while it is pending.
    editor.reduce(suggestion_loaded(5, no_suggestion()));
    editor.reduce(coverage_loaded(3, Ok(CsvCoverage::Missing)));
    assert!(editor.hints_in_flight());
    assert_eq!(
        editor.reduce(installed(6, Ok(()))),
        [installs_effect(7, Some("/steam"))]
    );
    assert!(!editor.hints_in_flight());
    editor.reduce(suggestion_loaded(5, no_suggestion()));
    assert!(!editor.hints_in_flight());
}

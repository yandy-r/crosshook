//! Community runtime suggestion: exact banner texts and actions, which
//! profiles ask on load, the reset-without-asking rule for game-name and
//! Steam-root edits, install (enabled rules, success, errors, cancel) and
//! stale answers never clobbering a newer query.

use super::*;

const GAME_NAME: ProfileField = ProfileField::GameName;
const PREFIX: ProfileField = ProfileField::SteamCompatdataPath;

/// `Alpha` open with a `Missing` suggestion for `version` answered (rid 3).
fn with_suggestion(version: &str) -> Editor {
    let mut editor = opening(context(), OpenTarget::Existing("Alpha".to_owned()));
    let effects = editor.reduce(loaded_as(Some("Alpha"), saved_draft()));
    assert_eq!(
        effects,
        [
            installs_effect(2, Some("/steam")),
            suggestion_effect(3, "Alpha Game", Some("/steam")),
        ]
    );
    editor.reduce(installs_loaded(2));
    editor.reduce(suggestion_loaded(3, Ok(missing(version))));
    editor
}

#[test]
fn banner_texts_match_classic() {
    assert_eq!(RUNTIME_SUGGESTION_TITLE, "Runtime suggestion");
    assert_eq!(RUNTIME_SUGGESTION_INSTALL, "Install recommended");
    assert_eq!(RUNTIME_SUGGESTION_INSTALLING, "Installing\u{2026}");
    assert_eq!(RUNTIME_SUGGESTION_DISMISS, "Dismiss");
    assert_eq!(
        runtime_suggestion_body("GE-Proton9-27"),
        "This community profile recommends GE-Proton9-27, which is not currently installed. \
         You can still launch with your current runtime."
    );
    // Without a version Classic drops the comma.
    assert_eq!(
        runtime_suggestion_body(""),
        "This community profile recommends which is not currently installed. \
         You can still launch with your current runtime."
    );
    assert_eq!(missing("GE-Proton9-27").shown_version(), "GE-Proton9-27");
    // `community_version ?? recommended_version`, blank ones aside.
    let fallback = ProtonSuggestion {
        community_version: Some(" ".to_owned()),
        recommended_version: Some(" GE-9 ".to_owned()),
        ..missing("")
    };
    assert_eq!(fallback.shown_version(), "GE-9");
    assert_eq!(ProtonSuggestion::default().shown_version(), "");
    assert_eq!(ProtonSuggestion::default().installable_version(), None);
    assert_eq!(fallback.installable_version(), Some("GE-9"));
}

#[test]
fn only_saved_profiles_with_a_game_name_ask_on_load() {
    // A new profile never asks, however named.
    let mut editor = opening(context(), OpenTarget::New);
    let mut draft = saved_draft();
    draft.identity.name = "Typed".to_owned();
    assert_eq!(
        editor.reduce(loaded_as(None, draft.clone())),
        [installs_effect(2, Some("/steam"))]
    );
    editor.reduce(installs_loaded(2));
    assert_eq!(editor.proton_suggestion(), None);
    assert!(editor.reduce(text(GAME_NAME, "Other")).is_empty());
    assert_eq!(editor.reduce(Intent::Blur(GAME_NAME)), []);
    assert!(!editor.hints_in_flight());
    // Its first save makes it a saved profile: the post-save reload asks.
    let mut saved = draft;
    saved.identity.game_name = "Other".to_owned();
    let submit = crate::SubmitId::nth(1);
    assert_eq!(
        editor.reduce(Intent::Save),
        [Effect::Save {
            id: submit,
            request: Box::new(SaveProfileRequest {
                name: "Typed".to_owned(),
                base: 7,
                draft: saved.clone(),
                is_new: true,
                launch: None,
            }),
        }]
    );
    assert_eq!(
        editor.reduce(Intent::SaveFinished {
            id: submit,
            result: Ok(()),
        }),
        [Effect::LoadProfile {
            request: rid(3),
            name: "Typed".to_owned(),
        }]
    );
    assert_eq!(
        editor.reduce(Intent::Loaded {
            request: rid(3),
            result: loaded(Some("Typed"), saved),
        }),
        [suggestion_effect(4, "Other", Some("/steam"))]
    );
    // A saved profile with a blank game name never asks either.
    let mut editor = opening(context(), OpenTarget::Existing("Alpha".to_owned()));
    let mut blank = saved_draft();
    blank.identity.game_name = "  ".to_owned();
    assert_eq!(
        editor.reduce(loaded_as(Some("Alpha"), blank)),
        [installs_effect(2, Some("/steam"))]
    );
    editor.reduce(installs_loaded(2));
    assert!(!editor.hints_in_flight());
    assert_eq!(editor.proton_suggestion(), None);
    assert_eq!(editor.runtime_suggestion_banner(), None);
}

#[test]
fn the_banner_shows_only_for_missing_and_not_dismissed() {
    let editor = with_suggestion("GE-Proton9-27");
    let banner = editor
        .runtime_suggestion_banner()
        .expect("missing: the banner");
    assert_eq!(banner.community_version, "GE-Proton9-27");
    assert_eq!(
        banner.body,
        "This community profile recommends GE-Proton9-27, which is not currently installed. \
         You can still launch with your current runtime."
    );
    assert_eq!(banner.install_label, RUNTIME_SUGGESTION_INSTALL);
    assert!(banner.can_install);
    assert_eq!(banner.error, None);
    assert!(!editor.is_installing_suggested_proton());
    // Matched and Unknown keep the suggestion but hide the banner.
    for hidden in [matched("GE-Proton9-27"), ProtonSuggestion::default()] {
        let mut editor = opening(context(), OpenTarget::Existing("Alpha".to_owned()));
        editor.reduce(loaded_as(Some("Alpha"), saved_draft()));
        editor.reduce(installs_loaded(2));
        editor.reduce(suggestion_loaded(3, Ok(hidden)));
        assert!(editor.proton_suggestion().is_some());
        assert_eq!(editor.runtime_suggestion_banner(), None);
    }
    // Dismiss hides it until the query changes; the suggestion stays.
    let mut editor = with_suggestion("GE-Proton9-27");
    editor.reduce(Intent::DismissSuggestion);
    assert_eq!(editor.runtime_suggestion_banner(), None);
    assert!(editor.proton_suggestion().is_some());
    editor.reduce(Intent::DismissSuggestion);
    assert!(editor.take_signals().is_empty());
    // Nothing to install from without the banner.
    assert!(editor.reduce(Intent::InstallSuggestedProton).is_empty());
}

#[test]
fn install_needs_a_recommended_version() {
    // A community version without a recommended one cannot be installed.
    let mut editor = opening(context(), OpenTarget::Existing("Alpha".to_owned()));
    editor.reduce(loaded_as(Some("Alpha"), saved_draft()));
    editor.reduce(installs_loaded(2));
    editor.reduce(suggestion_loaded(
        3,
        Ok(ProtonSuggestion {
            community_version: Some("GE-9".to_owned()),
            recommended_version: None,
            ..missing("")
        }),
    ));
    let banner = editor.runtime_suggestion_banner().unwrap();
    assert_eq!(banner.community_version, "GE-9");
    assert!(!banner.can_install);
    assert!(editor.reduce(Intent::InstallSuggestedProton).is_empty());
}

#[test]
fn writable_trusted_root_enables_install_without_a_steam_path() {
    // The backend can have a writable home-relative root even when the
    // editor's Steam client path lookup comes back empty.
    let mut editor = opening(
        derived_root_context(),
        OpenTarget::Existing("Alpha".to_owned()),
    );
    assert_eq!(
        editor.reduce(loaded_as(Some("Alpha"), saved_draft())),
        [
            installs_effect(2, None),
            suggestion_effect(3, "Alpha Game", None),
        ]
    );
    editor.reduce(installs_loaded(2));
    editor.reduce(suggestion_loaded(3, Ok(missing("GE-9"))));
    let banner = editor.runtime_suggestion_banner().unwrap();
    assert_eq!(banner.install_label, RUNTIME_SUGGESTION_INSTALL);
    assert!(banner.can_install);
    assert_eq!(banner.install_disabled_reason, None);
    assert_eq!(
        editor.reduce(Intent::InstallSuggestedProton),
        [install_effect(4, "GE-9")]
    );
}

#[test]
fn a_refresh_with_no_writable_root_disables_install_even_with_a_steam_path() {
    let mut editor = with_suggestion("GE-9");
    assert_eq!(editor.reduce(Intent::RefreshContext), [Effect::LoadContext]);
    let context = EditorContext {
        has_writable_proton_install_root: false,
        ..context()
    };
    assert!(editor.reduce(Intent::ContextLoaded(Ok(context))).is_empty());
    let banner = editor.runtime_suggestion_banner().unwrap();
    assert!(!banner.can_install);
    assert_eq!(
        banner.install_disabled_reason,
        Some("No writable trusted Proton install location is available.")
    );
    assert!(editor.reduce(Intent::InstallSuggestedProton).is_empty());
}

#[test]
fn install_success_dismisses_and_reloads_the_proton_list() {
    let mut editor = with_suggestion("GE-Proton9-27");
    assert_eq!(
        editor.reduce(Intent::InstallSuggestedProton),
        [install_effect(4, "GE-Proton9-27")]
    );
    assert!(editor.is_installing_suggested_proton());
    assert!(editor.hints_in_flight());
    let banner = editor.runtime_suggestion_banner().unwrap();
    assert_eq!(banner.install_label, RUNTIME_SUGGESTION_INSTALLING);
    assert!(!banner.can_install);
    // No second install while one runs.
    assert!(editor.reduce(Intent::InstallSuggestedProton).is_empty());
    assert_eq!(
        editor.reduce(installed(4, Ok(()))),
        [installs_effect(5, Some("/steam"))],
        "the install list is forced to reload"
    );
    assert!(!editor.is_installing_suggested_proton());
    assert!(!editor.hints_in_flight());
    assert_eq!(editor.runtime_suggestion_banner(), None, "dismissed");
    assert!(editor.take_signals().is_empty());
}

#[test]
fn install_errors_stay_visible_and_a_cancel_is_silent() {
    let mut editor = with_suggestion("GE-Proton9-27");
    editor.reduce(Intent::InstallSuggestedProton);
    editor.reduce(installed(
        4,
        Err(ServiceError::new(
            ServiceErrorKind::Internal,
            "download failed",
        )),
    ));
    let banner = editor
        .runtime_suggestion_banner()
        .expect("kept with the error");
    assert_eq!(banner.error, Some("download failed"));
    assert_eq!(banner.install_label, RUNTIME_SUGGESTION_INSTALL);
    assert!(banner.can_install, "a retry is possible");
    assert_eq!(
        editor.take_signals(),
        [EditorSignal::Announce {
            message: "download failed".to_owned(),
            assertive: true,
        }]
    );
    // The error stays until the next attempt or a reset.
    assert_eq!(editor.reduce(Intent::Blur(GAME_NAME)), []);
    assert_eq!(
        editor.runtime_suggestion_banner().unwrap().error,
        Some("download failed")
    );
    // A retry clears it while it runs; a cancel is silent and changes
    // nothing else.
    assert_eq!(
        editor.reduce(Intent::InstallSuggestedProton),
        [install_effect(5, "GE-Proton9-27")]
    );
    assert_eq!(editor.runtime_suggestion_banner().unwrap().error, None);
    editor.reduce(installed(
        5,
        Err(ServiceError::new(ServiceErrorKind::Cancelled, "")),
    ));
    assert!(!editor.is_installing_suggested_proton());
    let banner = editor.runtime_suggestion_banner().unwrap();
    assert_eq!(banner.error, None);
    assert_eq!(banner.install_label, RUNTIME_SUGGESTION_INSTALL);
    assert!(editor.take_signals().is_empty());
}

#[test]
fn a_failure_after_dismiss_during_the_install_stays_hidden_and_silent() {
    // Classic keeps the banner (and its alert) behind `Missing &&
    // !suggestionDismissed`: dismissing while the install runs keeps it
    // hidden when the install later fails.
    let mut editor = with_suggestion("GE-Proton9-27");
    assert_eq!(
        editor.reduce(Intent::InstallSuggestedProton),
        [install_effect(4, "GE-Proton9-27")]
    );
    editor.reduce(Intent::DismissSuggestion);
    assert_eq!(editor.runtime_suggestion_banner(), None);
    assert!(
        editor.is_installing_suggested_proton(),
        "the install runs on"
    );
    editor.reduce(installed(
        4,
        Err(ServiceError::new(ServiceErrorKind::Io, "disk full")),
    ));
    assert!(!editor.is_installing_suggested_proton());
    assert_eq!(editor.runtime_suggestion_banner(), None, "still dismissed");
    assert!(
        editor.take_signals().is_empty(),
        "nothing to announce for a hidden banner"
    );
    assert!(!editor.hints_in_flight());
    // The same when the failure is reported after a success elsewhere in
    // the flow: only a query change brings the banner back, without the
    // stale error.
    assert_eq!(
        editor.reduce(Intent::Blur(GAME_NAME)),
        [],
        "the same query is not asked again"
    );
    assert_eq!(editor.runtime_suggestion_banner(), None);
    assert!(editor.reduce(text(GAME_NAME, "Beta Game")).is_empty());
    assert_eq!(
        editor.reduce(Intent::Blur(GAME_NAME)),
        [suggestion_effect(5, "Beta Game", Some("/steam"))]
    );
    editor.reduce(suggestion_loaded(5, Ok(missing("GE-Proton9-27"))));
    let banner = editor
        .runtime_suggestion_banner()
        .expect("a new query shows it again");
    assert_eq!(banner.error, None);
    assert!(banner.can_install);
}

#[test]
fn edits_reset_without_asking_and_a_commit_asks_again() {
    let mut editor = with_suggestion("GE-Proton9-27");
    editor.reduce(Intent::DismissSuggestion);
    // Typing the game name resets at once, with no service call.
    assert!(editor.reduce(text(GAME_NAME, "Alpha Gam")).is_empty());
    assert_eq!(editor.proton_suggestion(), None);
    assert_eq!(editor.runtime_suggestion_banner(), None);
    assert!(!editor.hints_in_flight());
    // Blur commits: asked once for the new name, and the reset cleared the
    // dismissal.
    assert_eq!(
        editor.reduce(Intent::Blur(GAME_NAME)),
        [suggestion_effect(4, "Alpha Gam", Some("/steam"))]
    );
    editor.reduce(suggestion_loaded(4, Ok(missing("GE-Proton9-27"))));
    assert!(editor.runtime_suggestion_banner().is_some());
    // The same trimmed name is neither reset nor asked again.
    assert!(editor.reduce(text(GAME_NAME, " Alpha Gam ")).is_empty());
    assert!(editor.runtime_suggestion_banner().is_some());
    assert_eq!(editor.reduce(Intent::Blur(GAME_NAME)), []);
    assert!(!editor.hints_in_flight());
    // A blank name resets and asks nothing.
    assert!(editor.reduce(text(GAME_NAME, " ")).is_empty());
    assert_eq!(editor.proton_suggestion(), None);
    assert_eq!(editor.reduce(Intent::Blur(GAME_NAME)), []);
    // Back to a name: asked again.
    assert!(editor.reduce(text(GAME_NAME, "Alpha Game")).is_empty());
    assert_eq!(
        editor.reduce(Intent::Blur(GAME_NAME)),
        [suggestion_effect(5, "Alpha Game", Some("/steam"))]
    );
    // Unrelated edits change nothing.
    editor.reduce(suggestion_loaded(5, Ok(missing("GE-Proton9-27"))));
    assert!(editor
        .reduce(text(ProfileField::RuntimeProtonPath, "/p/proton"))
        .is_empty());
    assert!(editor.runtime_suggestion_banner().is_some());
}

#[test]
fn changing_the_discovered_default_refreshes_lookups_without_a_profile_hint() {
    let mut old = derived_root_context();
    old.discovered_steam_client_path = "/steam-old".to_owned();
    let mut editor = opening(old.clone(), OpenTarget::Existing("Alpha".to_owned()));
    editor.reduce(loaded_as(Some("Alpha"), saved_draft()));
    editor.reduce(installs_loaded(2));
    editor.reduce(suggestion_loaded(3, Ok(missing("GE-9"))));

    assert_eq!(editor.reduce(Intent::RefreshContext), [Effect::LoadContext]);
    old.discovered_steam_client_path = "/steam-new".to_owned();
    assert_eq!(
        editor.reduce(Intent::ContextLoaded(Ok(old))),
        [
            installs_effect(4, None),
            suggestion_effect(5, "Alpha Game", None),
        ],
    );
    assert!(editor.runtime_suggestion_banner().is_none());
}

#[test]
fn an_effective_root_edit_resets_and_a_pick_asks_under_the_new_root() {
    // Without a default root the raw prefix path goes to the backend resolver.
    let mut editor = opening(
        derived_root_context(),
        OpenTarget::Existing("Alpha".to_owned()),
    );
    assert_eq!(
        editor.reduce(loaded_as(Some("Alpha"), saved_draft())),
        [
            installs_effect(2, None),
            suggestion_effect(3, "Alpha Game", None),
        ]
    );
    editor.reduce(installs_loaded(2));
    editor.reduce(suggestion_loaded(3, Ok(missing("GE-9"))));
    // Typing a prefix path: no call per keystroke, but the reset at once.
    assert!(editor
        .reduce(text(PREFIX, "/home/u/.steam/root/steamapps/compatdata/570"))
        .is_empty());
    assert_eq!(editor.proton_suggestion(), None);
    assert!(!editor.hints_in_flight());
    // Blur asks with the committed prefix.
    assert_eq!(
        editor.reduce(Intent::Blur(PREFIX)),
        [
            Effect::ListProtonInstalls {
                request: rid(4),
                steam_client_path: compatdata_input("/home/u/.steam/root/steamapps/compatdata/570"),
            },
            Effect::LoadProtonSuggestion {
                request: rid(5),
                game_name: "Alpha Game".to_owned(),
                steam_client_path: compatdata_input("/home/u/.steam/root/steamapps/compatdata/570"),
            },
        ]
    );
    editor.reduce(installs_loaded(4));
    editor.reduce(suggestion_loaded(5, Ok(missing("GE-9"))));
    assert_eq!(
        editor.steam_client_path_input().compatdata_path,
        "/home/u/.steam/root/steamapps/compatdata/570"
    );
    assert!(editor.runtime_suggestion_banner().unwrap().can_install);
    // A different prefix invalidates the suggestion. The blur starts the new lookup.
    assert!(editor
        .reduce(text(PREFIX, "/home/u/.steam/root/steamapps/compatdata/571"))
        .is_empty());
    assert!(editor.runtime_suggestion_banner().is_none());
    assert_eq!(
        editor.reduce(Intent::Blur(PREFIX)),
        [
            Effect::ListProtonInstalls {
                request: rid(6),
                steam_client_path: compatdata_input("/home/u/.steam/root/steamapps/compatdata/571"),
            },
            Effect::LoadProtonSuggestion {
                request: rid(7),
                game_name: "Alpha Game".to_owned(),
                steam_client_path: compatdata_input("/home/u/.steam/root/steamapps/compatdata/571"),
            },
        ]
    );
    // A picked prefix path is a commit too.
    let spec = PREFIX.picker(LaunchMethod::ProtonRun).unwrap();
    assert_eq!(
        editor.reduce(Intent::Browse(PREFIX)),
        [Effect::PickPath {
            request: rid(8),
            field: PREFIX,
            spec,
        }]
    );
    assert_eq!(
        editor.reduce(Intent::PathPicked {
            request: rid(8),
            field: PREFIX,
            result: Ok(Some("/other/steam/steamapps/compatdata/9".to_owned())),
        }),
        [
            Effect::ListProtonInstalls {
                request: rid(9),
                steam_client_path: compatdata_input("/other/steam/steamapps/compatdata/9"),
            },
            Effect::LoadProtonSuggestion {
                request: rid(10),
                game_name: "Alpha Game".to_owned(),
                steam_client_path: compatdata_input("/other/steam/steamapps/compatdata/9"),
            },
        ]
    );
    assert_eq!(editor.proton_suggestion(), None, "reset until answered");
    // An explicit configured root wins once the context loads it.
    let mut editor = opening(
        derived_root_context(),
        OpenTarget::Existing("Alpha".to_owned()),
    );
    editor.reduce(loaded_as(Some("Alpha"), saved_draft()));
    editor.reduce(installs_loaded(2));
    editor.reduce(suggestion_loaded(3, Ok(missing("GE-9"))));
    let default_only = EditorContext {
        configured_steam_client_install_path: "/steam".to_owned(),
        ..context()
    };
    assert_eq!(
        editor.reduce(Intent::ContextLoaded(Ok(default_only))),
        [
            installs_effect(4, Some("/steam")),
            suggestion_effect(5, "Alpha Game", Some("/steam")),
        ]
    );
}

#[test]
fn stale_answers_never_clobber_a_newer_query() {
    let mut editor = opening(context(), OpenTarget::Existing("Alpha".to_owned()));
    assert_eq!(
        editor.reduce(loaded_as(Some("Alpha"), saved_draft())),
        [
            installs_effect(2, Some("/steam")),
            suggestion_effect(3, "Alpha Game", Some("/steam")),
        ]
    );
    editor.reduce(installs_loaded(2));
    // The query changes while the first lookup is pending.
    assert!(editor.reduce(text(GAME_NAME, "Beta Game")).is_empty());
    assert_eq!(
        editor.reduce(Intent::Blur(GAME_NAME)),
        [suggestion_effect(4, "Beta Game", Some("/steam"))]
    );
    editor.reduce(suggestion_loaded(3, Ok(missing("STALE-1"))));
    assert_eq!(
        editor.proton_suggestion(),
        None,
        "the stale answer is dropped"
    );
    assert!(editor.hints_in_flight());
    editor.reduce(suggestion_loaded(4, Ok(missing("FRESH-1"))));
    assert_eq!(
        editor
            .runtime_suggestion_banner()
            .unwrap()
            .community_version,
        "FRESH-1"
    );
    // Opening another profile resets suggestion, dismissal and error, and
    // drops the pending answer of the old query.
    editor.reduce(Intent::InstallSuggestedProton);
    editor.reduce(installed(
        5,
        Err(ServiceError::new(ServiceErrorKind::Internal, "old error")),
    ));
    assert_eq!(
        editor.runtime_suggestion_banner().unwrap().error,
        Some("old error")
    );
    assert_eq!(
        editor.take_signals(),
        [EditorSignal::Announce {
            message: "old error".to_owned(),
            assertive: true,
        }]
    );
    editor.reduce(Intent::DismissSuggestion);
    assert_eq!(
        editor.reduce(Intent::Open(OpenTarget::Existing("Beta".to_owned()))),
        [Effect::LoadProfile {
            request: rid(6),
            name: "Beta".to_owned()
        }]
    );
    assert_eq!(editor.proton_suggestion(), None);
    assert_eq!(editor.runtime_suggestion_banner(), None);
    editor.reduce(suggestion_loaded(4, Ok(missing("LATE-1"))));
    assert_eq!(editor.proton_suggestion(), None, "dropped after the open");
    let mut beta = saved_draft();
    beta.identity.name = "Beta".to_owned();
    assert_eq!(
        editor.reduce(Intent::Loaded {
            request: rid(6),
            result: loaded(Some("Beta"), beta),
        }),
        [suggestion_effect(7, "Alpha Game", Some("/steam"))]
    );
    editor.reduce(suggestion_loaded(7, Ok(missing("FRESH-2"))));
    assert_eq!(
        editor
            .runtime_suggestion_banner()
            .unwrap()
            .community_version,
        "FRESH-2"
    );
    // A failed lookup shows nothing and, like Classic, is not retried for
    // the same query...
    assert!(editor.reduce(text(GAME_NAME, "Beta Game")).is_empty());
    assert_eq!(
        editor.reduce(Intent::Blur(GAME_NAME)),
        [suggestion_effect(8, "Beta Game", Some("/steam"))]
    );
    editor.reduce(Intent::ProtonSuggestionLoaded {
        request: rid(8),
        result: Err(ServiceError::new(
            ServiceErrorKind::Internal,
            "index unreadable",
        )),
    });
    assert_eq!(editor.proton_suggestion(), None);
    assert_eq!(editor.runtime_suggestion_banner(), None);
    assert!(!editor.hints_in_flight());
    assert!(editor.take_signals().is_empty(), "silently, like Classic");
    assert_eq!(editor.reduce(Intent::Blur(GAME_NAME)), []);
    // ...but a cancelled one is retried on the next trigger.
    assert!(editor.reduce(text(GAME_NAME, "Gamma Game")).is_empty());
    assert_eq!(
        editor.reduce(Intent::Blur(GAME_NAME)),
        [suggestion_effect(9, "Gamma Game", Some("/steam"))]
    );
    editor.reduce(Intent::ProtonSuggestionLoaded {
        request: rid(9),
        result: Err(ServiceError::new(ServiceErrorKind::Cancelled, "")),
    });
    assert_eq!(
        editor.reduce(Intent::Blur(GAME_NAME)),
        [suggestion_effect(10, "Gamma Game", Some("/steam"))]
    );
    assert!(editor.take_signals().is_empty());
}

#[test]
fn an_install_survives_a_reset_without_dismissing_a_newer_suggestion() {
    let mut editor = with_suggestion("GE-Proton9-27");
    assert_eq!(
        editor.reduce(Intent::InstallSuggestedProton),
        [install_effect(4, "GE-Proton9-27")]
    );
    // The query changes while the install runs: reset, then a new answer.
    assert!(editor.reduce(text(GAME_NAME, "Beta Game")).is_empty());
    assert_eq!(editor.runtime_suggestion_banner(), None);
    assert!(editor.is_installing_suggested_proton(), "it keeps running");
    assert_eq!(
        editor.reduce(Intent::Blur(GAME_NAME)),
        [suggestion_effect(5, "Beta Game", Some("/steam"))]
    );
    editor.reduce(suggestion_loaded(5, Ok(missing("OTHER-1"))));
    let banner = editor.runtime_suggestion_banner().unwrap();
    assert_eq!(banner.community_version, "OTHER-1");
    assert_eq!(banner.install_label, RUNTIME_SUGGESTION_INSTALLING);
    assert!(!banner.can_install);
    // The install's answer reloads the Proton list but must not dismiss the
    // newer suggestion.
    assert_eq!(
        editor.reduce(installed(4, Ok(()))),
        [installs_effect(6, Some("/steam"))]
    );
    assert!(!editor.is_installing_suggested_proton());
    let banner = editor
        .runtime_suggestion_banner()
        .expect("not dismissed by a stale success");
    assert_eq!(banner.community_version, "OTHER-1");
    assert!(banner.can_install);
    assert_eq!(banner.error, None);
    // A stale failure is dropped the same way.
    assert_eq!(
        editor.reduce(Intent::InstallSuggestedProton),
        [install_effect(7, "OTHER-1")]
    );
    assert!(editor.reduce(text(GAME_NAME, "Gamma Game")).is_empty());
    assert_eq!(
        editor.reduce(Intent::Blur(GAME_NAME)),
        [suggestion_effect(8, "Gamma Game", Some("/steam"))]
    );
    editor.reduce(suggestion_loaded(8, Ok(missing("THIRD-1"))));
    editor.reduce(installed(
        7,
        Err(ServiceError::new(
            ServiceErrorKind::Internal,
            "late failure",
        )),
    ));
    let banner = editor.runtime_suggestion_banner().unwrap();
    assert_eq!(banner.error, None, "a stale failure is dropped");
    assert!(banner.can_install);
    assert!(!editor.is_installing_suggested_proton());
    assert!(editor.take_signals().is_empty());
}

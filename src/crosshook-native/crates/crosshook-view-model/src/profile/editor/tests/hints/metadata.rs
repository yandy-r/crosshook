//! Game metadata bar: Classic's app-id normalization and priority, request
//! cadence (never per keystroke, once per id), the bar's states (loading
//! with and without retained details, stale with none), errors and stale
//! answers.

use super::*;

const APP_ID: ProfileField = ProfileField::RuntimeSteamAppId;
const STEAM_ID: ProfileField = ProfileField::SteamAppId;

#[test]
fn app_id_is_normalized_and_prioritized_like_classic() {
    for ok in ["570", " 570 ", "0", "001", "1234567890123"] {
        assert_eq!(normalize_app_id(ok), ok.trim(), "{ok:?}");
    }
    for bad in ["", "  ", "12a", "1.5", "-1", "\u{0661}\u{0662}", "5 70"] {
        assert_eq!(normalize_app_id(bad), "", "{bad:?}");
    }
    let mut draft = ProfileDraft::default();
    assert_eq!(draft.runtime.metadata_app_id(), "");
    draft.runtime.runtime_steam_app_id = " 440 ".to_owned();
    assert_eq!(draft.runtime.metadata_app_id(), "440");
    draft.runtime.steam_app_id = "570".to_owned();
    for method in [
        LaunchMethod::ProtonRun,
        LaunchMethod::SteamApplaunch,
        LaunchMethod::Native,
    ] {
        draft.runtime.launch_method = method;
        assert_eq!(draft.runtime.metadata_app_id(), "570", "steam.app_id first");
    }
    draft.runtime.steam_app_id = " ".to_owned();
    assert_eq!(draft.runtime.metadata_app_id(), "440", "a blank one skips");
    // The umu GAMEID override plays no part here.
    draft.runtime.umu_game_id = "umu-1".to_owned();
    assert_eq!(draft.runtime.metadata_app_id(), "440");
    // Only digits are looked up, however they are prioritized.
    draft.runtime.steam_app_id = " 12a ".to_owned();
    assert_eq!(normalize_app_id(draft.runtime.metadata_app_id()), "");
}

#[test]
fn loading_lookup_keeps_same_id_details_and_lends_nothing_across_ids() {
    let full = details("Dota 2", &["Action", "Free To Play"]);
    let previous = SteamMetadataLookupResult {
        from_cache: true,
        is_stale: true,
        ..lookup(SteamMetadataLookupState::Ready, "570", Some(full))
    };
    let same = loading_lookup("570", &previous);
    assert_eq!(same.state, SteamMetadataLookupState::Loading);
    assert_eq!(same.app_id, "570");
    assert_eq!(same.app_details, previous.app_details);
    assert!(
        same.from_cache && same.is_stale,
        "cache flags follow the details"
    );
    let other = loading_lookup("440", &previous);
    assert_eq!(other.app_id, "440");
    assert_eq!(other.app_details, None);
    assert!(!other.from_cache && !other.is_stale);
    assert_eq!(
        loading_lookup("440", &SteamMetadataLookupResult::idle()).app_details,
        None
    );
    assert_eq!(
        SteamMetadataLookupResult::idle().state,
        SteamMetadataLookupState::Idle
    );
    let unavailable = SteamMetadataLookupResult::unavailable("440");
    assert_eq!(unavailable.state, SteamMetadataLookupState::Unavailable);
    assert_eq!(unavailable.app_id, "440");
    assert_eq!(unavailable.app_details, None);
}

#[test]
fn bar_states_match_classic() {
    let full = details("Dota 2", &["Action", "Free To Play"]);
    let with =
        |details: SteamAppDetails| lookup(SteamMetadataLookupState::Ready, "570", Some(details));
    let empty_name = SteamAppDetails {
        name: Some(String::new()),
        ..details("", &[])
    };
    let none = lookup(SteamMetadataLookupState::Ready, "570", None);
    let other_id = lookup(SteamMetadataLookupState::Ready, "440", Some(full.clone()));
    let name_only = with(SteamAppDetails {
        name: Some("Dota 2".to_owned()),
        ..SteamAppDetails::default()
    });
    let genres_only = with(SteamAppDetails {
        genres: full.genres.clone(),
        ..SteamAppDetails::default()
    });
    let both = with(full.clone());
    let retained = loading_lookup("570", &both);
    let retained_none = loading_lookup("570", &none);
    let stale_empty = lookup(SteamMetadataLookupState::Stale, "570", None);
    let stale_full = lookup(SteamMetadataLookupState::Stale, "570", Some(full));
    // The bar reads the state; the cache flags alone do not make it stale.
    let flagged = SteamMetadataLookupResult {
        from_cache: true,
        is_stale: true,
        ..lookup(SteamMetadataLookupState::Ready, "570", None)
    };
    // Idle and Unavailable hide.
    assert!(SteamMetadataLookupResult::idle().bar().is_none());
    assert!(SteamMetadataLookupResult::unavailable("570")
        .bar()
        .is_none());
    // Ready shows only with a name or genres.
    assert!(none.bar().is_none());
    assert!(with(empty_name).bar().is_none(), "an empty name is no name");
    let name_only = name_only.bar().unwrap();
    assert_eq!(
        (name_only.app_id, name_only.name, name_only.genres.len()),
        ("570", Some("Dota 2"), 0)
    );
    assert!(!name_only.cached && !name_only.loading);
    let genres_only = genres_only.bar().unwrap();
    assert_eq!((genres_only.name, genres_only.genres.len()), (None, 2));
    let both = both.bar().unwrap();
    assert_eq!((both.name, both.genres.len()), (Some("Dota 2"), 2));
    assert_eq!(METADATA_CACHED_LABEL, "Cached");
    // Loading with no details renders no empty bar; with retained same-id
    // details it shows them while refreshing.
    assert!(retained_none.bar().is_none());
    assert!(loading_lookup("570", &other_id).bar().is_none());
    let retained = retained.bar().unwrap();
    assert!(retained.loading);
    assert_eq!((retained.name, retained.genres.len()), (Some("Dota 2"), 2));
    assert!(!retained.cached);
    // Stale renders even with no details, with the Cached chip; and with
    // details too.
    let stale_empty = stale_empty.bar().unwrap();
    assert_eq!(
        (
            stale_empty.name,
            stale_empty.genres.len(),
            stale_empty.cached
        ),
        (None, 0, true)
    );
    assert!(!stale_empty.loading);
    let stale_full = stale_full.bar().unwrap();
    assert!(stale_full.cached);
    assert_eq!(
        (stale_full.name, stale_full.genres.len()),
        (Some("Dota 2"), 2)
    );
    assert!(flagged.bar().is_none());
}

#[test]
fn load_asks_once_per_id_and_blur_reasks_only_for_a_new_id() {
    let mut draft = saved_draft();
    draft.runtime.runtime_steam_app_id = " 570 ".to_owned();
    let mut editor = opening(context(), OpenTarget::Existing("Alpha".to_owned()));
    let effects = editor.reduce(loaded_as(Some("Alpha"), draft));
    assert_eq!(
        effects,
        [
            installs_effect(2, Some("/steam")),
            metadata_effect(3, "570"),
            suggestion_effect(4, "Alpha Game", Some("/steam")),
        ]
    );
    // Pending: a loading lookup without details renders no bar.
    assert!(editor.hints_in_flight());
    assert_eq!(editor.game_metadata_bar(), None);
    assert_eq!(
        editor.game_metadata().map(|result| result.state),
        Some(SteamMetadataLookupState::Loading)
    );
    editor.reduce(installs_loaded(2));
    editor.reduce(suggestion_loaded(4, no_suggestion()));
    assert!(editor.hints_in_flight(), "the lookup is still pending");
    editor.reduce(metadata_loaded(
        3,
        Ok(lookup(
            SteamMetadataLookupState::Ready,
            "570",
            Some(details("Dota 2", &["Action", "Free To Play"])),
        )),
    ));
    let bar = editor.game_metadata_bar().expect("ready with details");
    assert_eq!(bar.app_id, "570");
    assert_eq!(bar.name, Some("Dota 2"));
    assert_eq!(
        bar.genres
            .iter()
            .map(|genre| genre.description.as_str())
            .collect::<Vec<_>>(),
        ["Action", "Free To Play"],
        "the store order is kept"
    );
    assert!(!bar.cached && !bar.loading);
    assert!(!editor.hints_in_flight());
    // Blur and method changes with the same id: nothing.
    assert_eq!(editor.reduce(Intent::Blur(APP_ID)), []);
    assert_eq!(editor.reduce(Intent::Blur(STEAM_ID)), []);
    editor.reduce(Intent::SetLaunchMethod(LaunchMethod::SteamApplaunch));
    editor.reduce(Intent::SetLaunchMethod(LaunchMethod::ProtonRun));
    assert!(!editor.hints_in_flight());
    assert_eq!(
        editor
            .game_metadata_bar()
            .map(|bar| bar.name.map(str::to_owned)),
        Some(Some("Dota 2".to_owned()))
    );
    // A new id hides the old details at once and is asked on blur.
    assert!(editor.reduce(text(APP_ID, "440")).is_empty());
    assert_eq!(editor.game_metadata_bar(), None, "not for this id");
    assert_eq!(
        editor.reduce(Intent::Blur(APP_ID)),
        [metadata_effect(5, "440")]
    );
    assert_eq!(editor.game_metadata_bar(), None, "loading without details");
    // A stale answer is dropped; the answer is stamped with the id asked.
    editor.reduce(metadata_loaded(
        3,
        Ok(lookup(
            SteamMetadataLookupState::Ready,
            "570",
            Some(details("Dota 2", &[])),
        )),
    ));
    assert!(editor.hints_in_flight());
    assert_eq!(editor.game_metadata_bar(), None);
    editor.reduce(metadata_loaded(
        5,
        Ok(lookup(
            SteamMetadataLookupState::Ready,
            "other",
            Some(details("Counter-Strike 2", &["Action"])),
        )),
    ));
    let bar = editor.game_metadata_bar().unwrap();
    assert_eq!((bar.app_id, bar.name), ("440", Some("Counter-Strike 2")));
    assert!(!editor.hints_in_flight());
    // An invalid id settles to idle without asking.
    assert!(editor.reduce(text(APP_ID, "12a")).is_empty());
    assert_eq!(editor.reduce(Intent::Blur(APP_ID)), []);
    assert_eq!(editor.game_metadata(), None);
    assert_eq!(editor.game_metadata_bar(), None);
    // Idle is not an answer: a valid id is asked again.
    assert!(editor.reduce(text(APP_ID, "440")).is_empty());
    assert_eq!(
        editor.reduce(Intent::Blur(APP_ID)),
        [metadata_effect(6, "440")]
    );
}

#[test]
fn reopening_the_same_app_id_reloads_with_its_details_retained() {
    let mut draft = saved_draft();
    draft.runtime.runtime_steam_app_id = "570".to_owned();
    let mut editor = opening(context(), OpenTarget::Existing("Alpha".to_owned()));
    let effects = editor.reduce(loaded_as(Some("Alpha"), draft.clone()));
    assert_eq!(
        effects,
        [
            installs_effect(2, Some("/steam")),
            metadata_effect(3, "570"),
            suggestion_effect(4, "Alpha Game", Some("/steam")),
        ]
    );
    editor.reduce(installs_loaded(2));
    editor.reduce(suggestion_loaded(4, no_suggestion()));
    editor.reduce(metadata_loaded(
        3,
        Ok(lookup(
            SteamMetadataLookupState::Ready,
            "570",
            Some(details("Dota 2", &["Action"])),
        )),
    ));
    assert_eq!(
        editor
            .game_metadata_bar()
            .map(|bar| bar.name.map(str::to_owned)),
        Some(Some("Dota 2".to_owned()))
    );
    // Another profile with the same app id is asked again on load; the
    // details stay on screen while it refreshes.
    assert_eq!(
        editor.reduce(Intent::Open(OpenTarget::Existing("Beta".to_owned()))),
        [Effect::LoadProfile {
            request: rid(5),
            name: "Beta".to_owned()
        }]
    );
    let mut beta = saved_draft();
    beta.identity.name = "Beta".to_owned();
    beta.identity.game_name = "Beta Game".to_owned();
    beta.runtime.runtime_steam_app_id = "570".to_owned();
    let effects = editor.reduce(Intent::Loaded {
        request: rid(5),
        result: loaded(Some("Beta"), beta),
    });
    assert_eq!(
        effects,
        [
            metadata_effect(6, "570"),
            suggestion_effect(7, "Beta Game", Some("/steam")),
        ],
        "the Steam root did not change, so the install list is kept"
    );
    let bar = editor.game_metadata_bar().unwrap();
    assert!(bar.loading, "loading again for the same id");
    assert_eq!(bar.name, Some("Dota 2"), "retained while it refreshes");
    editor.reduce(suggestion_loaded(7, no_suggestion()));
    editor.reduce(metadata_loaded(
        6,
        Ok(lookup(
            SteamMetadataLookupState::Stale,
            "570",
            Some(details("Dota 2", &["Action"])),
        )),
    ));
    let bar = editor.game_metadata_bar().unwrap();
    assert!(bar.cached && !bar.loading);
    assert!(!editor.hints_in_flight());
    // A failed lookup is unavailable (hidden) and silent.
    assert_eq!(
        editor.reduce(Intent::Open(OpenTarget::Existing("Gamma".to_owned()))),
        [Effect::LoadProfile {
            request: rid(8),
            name: "Gamma".to_owned()
        }]
    );
    let mut gamma = saved_draft();
    gamma.identity.name = "Gamma".to_owned();
    gamma.runtime.runtime_steam_app_id = "570".to_owned();
    let effects = editor.reduce(Intent::Loaded {
        request: rid(8),
        result: loaded(Some("Gamma"), gamma),
    });
    assert_eq!(
        effects,
        [
            metadata_effect(9, "570"),
            suggestion_effect(10, "Alpha Game", Some("/steam")),
        ]
    );
    editor.reduce(suggestion_loaded(10, no_suggestion()));
    editor.reduce(metadata_loaded(
        9,
        Err(ServiceError::new(
            ServiceErrorKind::Internal,
            "store unreachable",
        )),
    ));
    assert_eq!(editor.game_metadata_bar(), None);
    assert_eq!(
        editor.game_metadata().map(|result| result.state),
        Some(SteamMetadataLookupState::Unavailable)
    );
    assert!(
        editor.take_signals().is_empty(),
        "silent, like Classic's console error"
    );
    assert!(!editor.hints_in_flight());
    // Like Classic, a failed lookup is not retried for the same id until it
    // changes or another profile is opened.
    assert_eq!(editor.reduce(Intent::Blur(APP_ID)), []);
    assert_eq!(editor.game_metadata_bar(), None);
    assert_eq!(
        editor.reduce(Intent::Open(OpenTarget::Existing("Delta".to_owned()))),
        [Effect::LoadProfile {
            request: rid(11),
            name: "Delta".to_owned()
        }]
    );
    let mut delta = saved_draft();
    delta.identity.name = "Delta".to_owned();
    delta.runtime.runtime_steam_app_id = "570".to_owned();
    let effects = editor.reduce(Intent::Loaded {
        request: rid(11),
        result: loaded(Some("Delta"), delta),
    });
    assert_eq!(
        effects,
        [
            metadata_effect(12, "570"),
            suggestion_effect(13, "Alpha Game", Some("/steam")),
        ]
    );
    editor.reduce(suggestion_loaded(13, no_suggestion()));
    // A cancelled lookup is retried on the next trigger.
    editor.reduce(metadata_loaded(
        12,
        Err(ServiceError::new(ServiceErrorKind::Cancelled, "")),
    ));
    assert_eq!(editor.game_metadata_bar(), None);
    assert_eq!(
        editor.reduce(Intent::Blur(APP_ID)),
        [metadata_effect(14, "570")]
    );
    editor.reduce(metadata_loaded(
        14,
        Ok(lookup(
            SteamMetadataLookupState::Ready,
            "570",
            Some(details("Dota 2", &["Action"])),
        )),
    ));
    assert_eq!(
        editor
            .game_metadata_bar()
            .map(|bar| bar.name.map(str::to_owned)),
        Some(Some("Dota 2".to_owned()))
    );
    assert!(!editor.hints_in_flight());
}

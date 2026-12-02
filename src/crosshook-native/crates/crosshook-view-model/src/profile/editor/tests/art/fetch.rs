//! Art fetch: the valid, nonzero art app id rule, runtime-only results
//! (never a draft edit), the offline and keyless cache notes, the Settings
//! hint, stale answers, Clear during an operation, and the open-profile and
//! art-field guards.

use super::*;
use crate::profile::editor::validation::{is_valid_art_app_id, is_valid_steam_app_id};

#[test]
fn fetch_needs_a_valid_nonzero_art_app_id_and_says_so() {
    let mut editor = Script::new(opened())
        .assert_state(|e| assert!(!e.can_fetch_art(COVER)))
        .step(Intent::FetchArt(COVER), [])
        .assert_state(|e| {
            assert_eq!(e.art_notice(COVER), error(ART_NEEDS_APP_ID).as_ref());
            assert_eq!(e.art_action(COVER), None);
        })
        .into_inner();
    assert_eq!(editor.take_signals(), [announce(ART_NEEDS_APP_ID, true)]);
    // "0" passes the Steam App ID rule but names no game.
    assert!(is_valid_steam_app_id("0"));
    for bad in ["0", "00", "12a", " 1234567890123 "] {
        editor.reduce(text(APP_ID, bad));
        assert!(!editor.can_fetch_art(COVER), "{bad:?}");
        assert!(editor.reduce(Intent::FetchArt(COVER)).is_empty(), "{bad:?}");
    }
    assert!(is_valid_art_app_id(" 570 "));
    assert!(!is_valid_art_app_id("0"));
    let editor = Script::new(editor)
        // The trimmed, nonzero id is what the effect carries.
        .step(text(APP_ID, " 440 "), [])
        .assert_state(|e| assert!(e.can_fetch_art(COVER)))
        .step(Intent::FetchArt(COVER), [fetch_effect(4, COVER, "440")])
        .assert_state(|e| assert_eq!(e.art_action(COVER), Some(ArtAction::Fetch)))
        // The Steam App ID of `steam_applaunch` wins over the runtime one.
        // The method change is also a commit of the metadata app id, which
        // resolves Steam-first and so is still the runtime id here.
        .step(
            Intent::SetLaunchMethod(LaunchMethod::SteamApplaunch),
            [metadata_effect(5, "440")],
        )
        .step(text(ProfileField::SteamAppId, "570"), [])
        .assert_state(|e| assert!(e.can_fetch_art(PORTRAIT)))
        .step(
            Intent::FetchArt(PORTRAIT),
            [fetch_effect(6, PORTRAIT, "570")],
        )
        // Switching back must not keep using the inactive Steam-only id;
        // the metadata app id keeps the Steam-first priority.
        .step(
            Intent::SetLaunchMethod(LaunchMethod::ProtonRun),
            [metadata_effect(7, "570")],
        )
        .step(
            Intent::FetchArt(BACKGROUND),
            [fetch_effect(8, BACKGROUND, "440")],
        )
        .into_inner();
    assert_eq!(editor.art_action(BACKGROUND), Some(ArtAction::Fetch));
}

#[test]
fn fetch_success_is_runtime_art_and_never_edits_the_draft() {
    let mut editor = Script::new(opened())
        .step(text(APP_ID, "440"), [])
        .step(
            Intent::FetchArt(BACKGROUND),
            [fetch_effect(4, BACKGROUND, "440")],
        )
        .assert_state(|e| {
            assert_eq!(e.art_action(BACKGROUND), Some(ArtAction::Fetch));
            assert!(!e.is_editable(BACKGROUND));
            assert!(!e.can_fetch_art(BACKGROUND));
        })
        // No duplicate fetch while one is in flight.
        .step(Intent::FetchArt(BACKGROUND), [])
        .step(
            fetched(4, BACKGROUND, Ok(Some("/cache/440/background.png"))),
            [],
        )
        .assert_state(|e| {
            assert_eq!(e.draft().media.background_art_path, "");
            assert!(e.form().is_dirty(APP_ID));
            assert!(!e.form().is_dirty(BACKGROUND));
            assert_eq!(e.art_action(BACKGROUND), None);
            assert!(e.is_editable(BACKGROUND));
            assert_eq!(
                e.art_notice(BACKGROUND),
                info("Background art fetched.").as_ref()
            );
            assert_eq!(e.art_api_key_hint(), None);
        })
        .into_inner();
    assert_eq!(
        editor.take_signals(),
        [
            EditorSignal::ArtChanged,
            announce("Background art fetched.", false),
        ]
    );
}

#[test]
fn fetch_offline_explains_the_cache_fallback() {
    let mut offline = context();
    offline.offline_mode = true;
    let mut editor = Script::new(opened_with(offline))
        .assert_state(|e| assert_eq!(e.art_api_key_hint(), None))
        .step(text(APP_ID, "440"), [])
        // Offline does not block fetch: the lookup is cache first.
        .assert_state(|e| assert!(e.can_fetch_art(COVER)))
        .step(Intent::FetchArt(COVER), [fetch_effect(4, COVER, "440")])
        .step(fetched(4, COVER, Ok(Some("/cache/440/cover.png"))), [])
        .assert_state(|e| {
            assert_eq!(
                e.art_notice(COVER),
                info("Offline: Cover art loaded from the local cache.").as_ref()
            );
        })
        .step(
            Intent::FetchArt(PORTRAIT),
            [fetch_effect(5, PORTRAIT, "440")],
        )
        .step(fetched(5, PORTRAIT, Ok(None)), [])
        .assert_state(|e| {
            assert_eq!(
                e.art_notice(PORTRAIT),
                info("Offline: no cached Portrait art. Connect, or import an image.").as_ref()
            );
            assert_eq!(e.draft().media.portrait_art_path, "");
        })
        .into_inner();
    assert_eq!(
        editor.take_signals(),
        [
            EditorSignal::ArtChanged,
            announce("Offline: Cover art loaded from the local cache.", false),
            announce(
                "Offline: no cached Portrait art. Connect, or import an image.",
                false
            ),
        ]
    );
}

#[test]
fn fetch_without_an_api_key_points_to_settings() {
    let mut keyless = context();
    keyless.has_steamgriddb_api_key = false;
    let mut editor = Script::new(opened_with(keyless.clone()))
        .assert_state(|e| assert_eq!(e.art_api_key_hint(), Some(ART_API_KEY_HINT)))
        .step(text(APP_ID, "440"), [])
        // Keyless does not block fetch either.
        .assert_state(|e| assert!(e.can_fetch_art(COVER)))
        .step(Intent::FetchArt(COVER), [fetch_effect(4, COVER, "440")])
        .step(fetched(4, COVER, Ok(Some("/cache/440/cover.png"))), [])
        .assert_state(|e| {
            assert_eq!(
                e.art_notice(COVER),
                info("No SteamGridDB API key: Cover art loaded from the local cache.").as_ref()
            );
        })
        .step(Intent::FetchArt(COVER), [fetch_effect(5, COVER, "440")])
        .step(fetched(5, COVER, Ok(None)), [])
        .assert_state(|e| {
            assert_eq!(
                e.art_notice(COVER),
                info(
                    "No SteamGridDB API key and no cached Cover art. Add one in Settings, or import an image."
                )
                .as_ref()
            );
            assert_eq!(e.art_api_key_hint(), Some(ART_API_KEY_HINT));
        })
        .into_inner();
    assert_eq!(
        editor.take_signals(),
        [
            EditorSignal::ArtChanged,
            announce(
                "No SteamGridDB API key: Cover art loaded from the local cache.",
                false
            ),
            announce(
                "No SteamGridDB API key and no cached Cover art. Add one in Settings, or import an image.",
                false
            ),
        ]
    );
    // Until the context loads the key is unknown: no hint, and a fetch is
    // answered like an online, keyed one.
    let mut editor = Editor::default();
    assert_eq!(editor.art_api_key_hint(), None);
    editor.reduce(Intent::Open(OpenTarget::New));
    assert_eq!(editor.art_api_key_hint(), None);
    editor.reduce(Intent::Loaded {
        request: rid(1),
        result: loaded(None, ProfileDraft::default()),
    });
    editor.reduce(text(APP_ID, "440"));
    editor.reduce(Intent::FetchArt(COVER));
    editor.reduce(fetched(2, COVER, Ok(None)));
    assert_eq!(
        editor.art_notice(COVER),
        info("No Cover art was found for this Steam App ID.").as_ref()
    );
    editor.reduce(Intent::ContextLoaded(Ok(keyless)));
    assert_eq!(editor.art_api_key_hint(), Some(ART_API_KEY_HINT));
}

#[test]
fn open_settings_is_a_host_signal_without_a_service_effect() {
    let mut editor = opened();
    assert!(editor.reduce(Intent::OpenSettings).is_empty());
    assert_eq!(editor.take_signals(), [EditorSignal::OpenSettings]);
}

#[test]
fn fetch_errors_show_the_sanitized_message_and_cancel_is_silent() {
    let mut editor = opened();
    editor.reduce(text(APP_ID, "440"));
    editor.reduce(Intent::FetchArt(COVER));
    // Stale: an older request id.
    editor.reduce(fetched(2, COVER, Ok(Some("/stale.png"))));
    assert_eq!(editor.art_action(COVER), Some(ArtAction::Fetch));
    assert!(editor.take_signals().is_empty());
    editor.reduce(fetched(
        4,
        COVER,
        Err(ServiceError::new(
            ServiceErrorKind::Internal,
            "art lookup failed",
        )),
    ));
    assert_eq!(
        editor.art_notice(COVER),
        error("art lookup failed").as_ref()
    );
    assert_eq!(editor.art_action(COVER), None);
    assert_eq!(editor.take_signals(), [announce("art lookup failed", true)]);
    editor.reduce(Intent::FetchArt(COVER));
    assert_eq!(
        editor.art_notice(COVER),
        None,
        "a new fetch drops the old notice"
    );
    editor.reduce(fetched(
        5,
        COVER,
        Err(ServiceError::new(ServiceErrorKind::Cancelled, "")),
    ));
    assert_eq!(editor.art_notice(COVER), None);
    assert_eq!(editor.art_action(COVER), None);
    assert!(editor.take_signals().is_empty());
}

#[test]
fn clear_waits_for_the_slots_operation() {
    let _ = Script::new(opened())
        .step(text(COVER, "/art/cover.png"), [])
        .step(text(APP_ID, "440"), [])
        .step(Intent::FetchArt(COVER), [fetch_effect(4, COVER, "440")])
        .step(text(COVER, ""), [])
        .assert_state(|e| {
            assert_eq!(e.draft().media.cover_art_path, "/art/cover.png");
            assert!(!e.is_editable(COVER));
        })
        .step(fetched(4, COVER, Ok(None)), [])
        .step(text(COVER, ""), [])
        .assert_state(|e| {
            assert_eq!(e.draft().media.cover_art_path, "");
            assert!(e.art_notice(COVER).is_none());
            // Only the app id edit is left dirty.
            assert!(!e.form().is_dirty(COVER));
            assert!(e.form().is_dirty(APP_ID));
        })
        .into_inner();
}

#[test]
fn media_operations_need_an_open_profile_and_an_art_field() {
    let mut editor = Editor::default();
    assert!(!editor.can_import_art(COVER));
    assert!(!editor.can_fetch_art(COVER));
    assert!(editor.reduce(Intent::ImportArt(COVER)).is_empty());
    assert!(editor.reduce(Intent::FetchArt(COVER)).is_empty());
    assert_eq!(editor.art_notice(COVER), None);
    // A failed open leaves nothing to operate on.
    editor.reduce(Intent::Open(OpenTarget::Existing("Gone".to_owned())));
    editor.reduce(Intent::Loaded {
        request: rid(1),
        result: Err(ServiceError::new(ServiceErrorKind::NotFound, "missing")),
    });
    assert!(editor.reduce(Intent::ImportArt(COVER)).is_empty());
    // Fields that are not art slots never start or answer a media operation.
    let mut editor = opened();
    let icon = ProfileField::LauncherIconPath;
    assert_eq!(icon.art_kind(), None);
    assert!(!editor.can_import_art(icon));
    assert!(editor
        .reduce(Intent::ImportArt(ProfileField::GameName))
        .is_empty());
    assert!(editor.reduce(Intent::FetchArt(icon)).is_empty());
    editor.reduce(text(APP_ID, "440"));
    assert!(editor.reduce(Intent::FetchArt(icon)).is_empty());
    assert!(editor
        .reduce(imported(4, ProfileField::GameName, Ok(Some("/x.png"))))
        .is_empty());
    assert!(editor
        .reduce(fetched(4, icon, Ok(Some("/x.png"))))
        .is_empty());
    assert_eq!(editor.art_notice(icon), None);
    assert!(editor.take_signals().is_empty());
}

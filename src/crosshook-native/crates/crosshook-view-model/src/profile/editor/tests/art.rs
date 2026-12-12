//! Art import (and the shared media helpers): the art kinds and their
//! picker, per-slot runtime state (one operation per slot, the field lock),
//! fixed path-free notices and stale answers. Fetch lives in `art::fetch`.

mod fetch;

use std::collections::HashSet;

use super::*;

const COVER: ProfileField = ProfileField::CoverArtPath;
const PORTRAIT: ProfileField = ProfileField::PortraitArtPath;
const BACKGROUND: ProfileField = ProfileField::BackgroundArtPath;
const APP_ID: ProfileField = ProfileField::RuntimeSteamAppId;

fn import_effect(request: u64, field: ProfileField) -> Effect {
    Effect::ImportArt {
        request: rid(request),
        field,
        spec: field.art_kind().unwrap().picker(),
    }
}

fn fetch_effect(request: u64, field: ProfileField, app_id: &str) -> Effect {
    Effect::FetchArt {
        request: rid(request),
        field,
        app_id: app_id.to_owned(),
    }
}

fn imported(
    request: u64,
    field: ProfileField,
    result: Result<Option<&str>, ServiceError>,
) -> Intent {
    Intent::ArtImported {
        request: rid(request),
        field,
        result: result.map(|path| path.map(str::to_owned)),
    }
}

fn fetched(
    request: u64,
    field: ProfileField,
    result: Result<Option<&str>, ServiceError>,
) -> Intent {
    Intent::ArtFetched {
        request: rid(request),
        field,
        result: result.map(|path| path.map(str::to_owned)),
    }
}

fn info(text: &str) -> Option<ArtNotice> {
    Some(ArtNotice::Info(text.to_owned()))
}

fn error(text: &str) -> Option<ArtNotice> {
    Some(ArtNotice::Error(text.to_owned()))
}

fn announce(message: &str, assertive: bool) -> EditorSignal {
    EditorSignal::Announce {
        message: message.to_owned(),
        assertive,
    }
}

fn unavailable() -> ServiceError {
    ServiceError::new(
        ServiceErrorKind::Unavailable,
        "The file chooser is unavailable.",
    )
}

#[test]
fn art_kinds_map_to_fields_and_backend_values() {
    let images = FileFilter {
        name: "Images",
        extensions: &["png", "jpg", "jpeg", "webp"],
        mime_types: &["image/png", "image/jpeg", "image/webp"],
    };
    for (kind, field, as_str, title) in [
        (ArtKind::Cover, COVER, "cover", "Select Cover Art"),
        (
            ArtKind::Portrait,
            PORTRAIT,
            "portrait",
            "Select Portrait Art",
        ),
        (
            ArtKind::Background,
            BACKGROUND,
            "background",
            "Select Background Art",
        ),
    ] {
        assert_eq!(kind.field(), field);
        assert_eq!(field.art_kind(), Some(kind));
        assert_eq!(kind.as_str(), as_str);
        assert_eq!(kind.label(), field.label());
        assert_eq!(
            kind.picker(),
            PickerSpec {
                title,
                target: PickerTarget::File {
                    filter: Some(images)
                },
                recent: None,
            }
        );
    }
    assert_eq!(
        ArtKind::ALL,
        [ArtKind::Cover, ArtKind::Portrait, ArtKind::Background]
    );
    let slots: HashSet<ArtKind> = ArtKind::ALL.iter().copied().collect();
    assert_eq!(slots.len(), 3, "ArtKind hashes by variant");
    // No other field is an art slot, and the other pickers are unchanged.
    for &field in ALL_FIELDS {
        assert_eq!(field.art_kind().is_some(), kind_of(field), "{field:?}");
    }
    assert_eq!(
        ProfileField::LauncherIconPath.picker(LaunchMethod::ProtonRun),
        Some(PickerSpec {
            title: "Select Launcher Icon",
            target: PickerTarget::File {
                filter: Some(FileFilter {
                    name: "Images",
                    extensions: &["png", "jpg", "jpeg"],
                    mime_types: &["image/png", "image/jpeg"],
                }),
            },
            recent: None,
        })
    );
    // Art fields keep no Browse picker of their own (import is its own intent).
    assert!(COVER.picker(LaunchMethod::ProtonRun).is_none());
}

fn kind_of(field: ProfileField) -> bool {
    matches!(
        field,
        ProfileField::CoverArtPath
            | ProfileField::PortraitArtPath
            | ProfileField::BackgroundArtPath
    )
}

#[test]
fn import_starts_once_per_slot_and_locks_the_field() {
    let editor = Script::new(opened())
        .assert_state(|e| assert!(e.can_import_art(COVER) && e.is_editable(COVER)))
        .step(Intent::ImportArt(COVER), [import_effect(4, COVER)])
        .assert_state(|e| {
            assert_eq!(e.art_action(COVER), Some(ArtAction::Import));
            assert!(e.art_busy(COVER));
            assert_eq!(ArtAction::Import.label(), "Importing\u{2026}");
            assert!(!e.is_editable(COVER));
            assert!(!e.can_import_art(COVER));
            assert!(!e.can_fetch_art(COVER));
            // Other slots are untouched.
            assert!(e.is_editable(PORTRAIT));
            assert!(e.can_import_art(PORTRAIT));
        })
        // No duplicate import, and no fetch either, on a busy slot.
        .step(Intent::ImportArt(COVER), [])
        .step(Intent::FetchArt(COVER), [])
        // A manual edit meanwhile is refused, so a completion can never
        // overwrite it.
        .step(text(COVER, "/typed/cover.png"), [])
        .assert_state(|e| assert_eq!(e.draft().media.cover_art_path, ""))
        // Another slot runs its own import at the same time.
        .step(
            Intent::ImportArt(BACKGROUND),
            [import_effect(5, BACKGROUND)],
        )
        .into_inner();
    assert_eq!(editor.art_action(BACKGROUND), Some(ArtAction::Import));
    assert_eq!(editor.art_action(PORTRAIT), None);
    assert_eq!(ArtAction::Fetch.label(), "Fetching\u{2026}");
}

#[test]
fn import_success_fills_the_draft_through_the_edit_path() {
    let mut editor = Script::new(opened())
        .step(Intent::ImportArt(COVER), [import_effect(4, COVER)])
        .step(
            imported(4, COVER, Ok(Some("/media/cover-imported.png"))),
            [],
        )
        .assert_state(|e| {
            assert_eq!(e.draft().media.cover_art_path, "/media/cover-imported.png");
            assert!(e.form().is_dirty(COVER));
            assert!(e.can_save());
            assert_eq!(e.art_source(COVER), ArtSource::Custom);
            assert_eq!(e.art_action(COVER), None);
            assert!(e.is_editable(COVER));
            assert_eq!(
                e.art_notice(COVER),
                info("Cover art imported. Save the profile to keep it.").as_ref()
            );
        })
        .into_inner();
    assert_eq!(
        editor.take_signals(),
        [
            EditorSignal::ArtChanged,
            announce("Cover art imported. Save the profile to keep it.", false),
        ]
    );
    // Clear is SetText with an empty value; it also drops the notice.
    editor.reduce(text(COVER, ""));
    assert_eq!(editor.draft().media.cover_art_path, "");
    assert!(!editor.is_dirty());
    assert_eq!(editor.art_notice(COVER), None);
}

#[test]
fn a_dismissed_art_chooser_changes_nothing() {
    let mut editor = Script::new(opened())
        .step(Intent::ImportArt(COVER), [import_effect(4, COVER)])
        .step(imported(4, COVER, Ok(None)), [])
        .assert_state(|e| {
            assert_eq!(e.art_action(COVER), None);
            assert!(e.is_editable(COVER));
            assert_eq!(e.art_notice(COVER), None);
            assert!(!e.is_dirty());
        })
        .into_inner();
    assert!(editor.take_signals().is_empty());
}

#[test]
fn import_failure_is_an_assertive_error_with_the_typed_fallback() {
    let mut editor = Script::new(opened())
        .step(Intent::ImportArt(COVER), [import_effect(4, COVER)])
        .step(imported(4, COVER, Err(unavailable())), [])
        .assert_state(|e| {
            let notice = "The file chooser is unavailable. Type the path instead.";
            assert_eq!(e.art_notice(COVER), error(notice).as_ref());
            assert!(e.art_notice(COVER).unwrap().is_error());
            assert_eq!(e.art_action(COVER), None);
            assert!(e.is_editable(COVER));
            assert_eq!(e.draft().media.cover_art_path, "");
        })
        .into_inner();
    assert_eq!(
        editor.take_signals(),
        [announce(
            "The file chooser is unavailable. Type the path instead.",
            true
        )]
    );
    // Typing a path is the fallback, and it clears the error.
    editor.reduce(text(COVER, "/typed.png"));
    assert_eq!(editor.art_notice(COVER), None);
}

#[test]
fn stale_art_answers_and_answers_after_another_open_are_dropped() {
    let mut editor = opened();
    editor.reduce(Intent::ImportArt(COVER));
    editor.reduce(Intent::ImportArt(PORTRAIT));
    // A stale request id never matches, even for the right field.
    editor.reduce(imported(2, COVER, Ok(Some("/stale.png"))));
    // The right request on another slot's field is dropped as well.
    editor.reduce(imported(5, COVER, Ok(Some("/wrong-slot.png"))));
    assert_eq!(editor.art_action(COVER), Some(ArtAction::Import));
    assert_eq!(editor.draft().media.cover_art_path, "");
    assert!(editor.take_signals().is_empty());
    // Opening another profile clears every slot; its pending answers go stale.
    editor.reduce(Intent::Open(OpenTarget::Existing("Beta".to_owned())));
    assert_eq!(editor.art_action(COVER), None);
    assert_eq!(editor.art_action(PORTRAIT), None);
    editor.reduce(imported(4, COVER, Ok(Some("/late.png"))));
    editor.reduce(imported(5, PORTRAIT, Ok(Some("/late-portrait.png"))));
    assert_eq!(editor.draft().media.cover_art_path, "");
    assert_eq!(editor.art_notice(COVER), None);
    assert!(editor.take_signals().is_empty());
}

//! YAN-2690 on the real editor, headless: the game metadata bar (exact
//! text, genres in store order, `Cached` for a stale lookup), the umu
//! coverage Info control and hint by the Runner select (through both ways a
//! host passes its overlay handle), the runtime suggestion banner
//! (missing-only, Dismiss, Install disabled from the selector, an install
//! failure and a success that reloads the Proton list) and the text
//! suggestions of the Profile Name and prefix dependency inputs.
//!
//! Plain text is not observable headlessly, so the exact texts the extras
//! show carry themselves as their debug selector (see `extras::text_line`).

use std::time::Duration;

use crosshook_view_model::launch::preview::CsvCoverage;
use crosshook_view_model::profile::editor::{
    runtime_suggestion_body, EditorSection, LoadState, OpenTarget, ProfileField,
    ProtonInstallOption, ProtonMatchStatus, ProtonSuggestion, SteamAppDetails, SteamGenre,
    SteamMetadataLookupResult, SteamMetadataLookupState, UmuPreference, METADATA_CACHED_LABEL,
    RUNTIME_SUGGESTION_DISMISS, RUNTIME_SUGGESTION_INSTALL, RUNTIME_SUGGESTION_INSTALLING,
    RUNTIME_SUGGESTION_TITLE, UMU_COVERAGE_HINT, UMU_COVERAGE_TOOLTIP,
};
use crosshook_view_model::ServiceError;
use crosshook_widgets::overlay::Politeness;
use gpui::{px, AppContext as _, Bounds, Pixels, TestAppContext};

use super::support::{
    blur, harness, id, leak, profile, replace_text, Harness, OverlaysHost, Script, APP_ID,
};
use crate::screens::profiles::editor::extras::{
    METADATA_BAR, METADATA_GENRE, SUGGESTION, SUGGESTION_DISMISS, SUGGESTION_ERROR,
    SUGGESTION_INSTALL, UMU_INFO, UMU_INFO_LABEL,
};
use crate::screens::profiles::editor::ProfileEditorView;

const VERSION: &str = "GE-Proton9-27";
const RUNNER: &str = "profile-editor.runtime.umu_preference";
const RUNNER_HINT: &str = "field-hint:profile-editor.runtime.umu_preference";
const RUNNER_HELP_LINE: &str = "field-help:profile-editor.runtime.umu_preference";
const RUNNER_HELP: &str = "Override the app-wide runner for this profile. Leave on \"Use global default\" to inherit the Settings value.";

/// The genre chip `index` showing `text` in the metadata bar.
fn genre(index: usize, text: &str) -> &'static str {
    leak(format!("{METADATA_GENRE}{index}:{text}"))
}

/// The rows the input `field` offers: its debug selector prefix.
fn rows(field: ProfileField) -> String {
    format!("text-input-suggestion:{}:", id(field))
}

/// The suggestion row `index` of `field`.
fn row(field: ProfileField, index: usize) -> &'static str {
    leak(format!("{}{index}", rows(field)))
}

/// A lookup with `name` and `genres` in that order, in `state`.
fn lookup(
    state: SteamMetadataLookupState,
    name: Option<&str>,
    genres: &[&str],
) -> SteamMetadataLookupResult {
    let stale = state == SteamMetadataLookupState::Stale;
    SteamMetadataLookupResult {
        app_id: APP_ID.to_owned(),
        state,
        app_details: name.map(|name| SteamAppDetails {
            name: Some(name.to_owned()),
            short_description: None,
            header_image: None,
            genres: genres
                .iter()
                .enumerate()
                .map(|(index, description)| SteamGenre {
                    id: (index + 1).to_string(),
                    description: (*description).to_owned(),
                })
                .collect(),
        }),
        from_cache: stale,
        is_stale: stale,
    }
}

/// A `Missing` suggestion requiring `version`.
fn missing(version: &str) -> ProtonSuggestion {
    ProtonSuggestion {
        status: ProtonMatchStatus::Missing,
        community_version: Some(version.to_owned()),
        matched_install_name: None,
        recommended_version: Some(version.to_owned()),
    }
}

fn unavailable(message: &str) -> ServiceError {
    ServiceError::new(crosshook_view_model::ServiceErrorKind::Unavailable, message)
}

/// The detected install a successful install leaves behind.
fn installed() -> Vec<ProtonInstallOption> {
    vec![ProtonInstallOption {
        name: VERSION.to_owned(),
        path: "/steam/compatibilitytools.d/GE-Proton9-27/proton".to_owned(),
        is_official: false,
    }]
}

/// Bounds of a debug selector in the last frame; panics when not painted.
fn drawn(h: &Harness, cx: &mut TestAppContext, selector: &'static str) -> Bounds<Pixels> {
    h.drawn(cx, selector)
        .unwrap_or_else(|| panic!("{selector:?} drawn"))
}

/// `(top, bottom)` of a painted element with a debug selector, in window pixels.
fn span(h: &Harness, cx: &mut TestAppContext, selector: &'static str) -> (f32, f32) {
    let bounds = drawn(h, cx, selector);
    (
        f32::from(bounds.origin.y),
        f32::from(bounds.origin.y) + f32::from(bounds.size.height),
    )
}

/// `(top, bottom)` of an observed control (an ElementId), in window pixels.
fn span_of(h: &Harness, cx: &mut TestAppContext, id: &'static str) -> (f32, f32) {
    let bounds = h.sim.find(cx, id).bounds();
    (
        f32::from(bounds.origin.y),
        f32::from(bounds.origin.y) + f32::from(bounds.size.height),
    )
}

/// Nothing pending: the profile is ready and every hint answered.
fn settled(view: &ProfileEditorView) -> bool {
    view.editor().load_state() == &LoadState::Ready && !view.editor().hints_in_flight()
}

/// Every service call the port logged, counted.
fn total_calls(h: &Harness) -> usize {
    let log = h.log.borrow();
    log.imports.len()
        + log.fetches.len()
        + log.saves
        + log.coverage.len()
        + log.metadata.len()
        + log.suggestions.len()
        + log.installs.len()
        + log.proton_lists
}

#[gpui::test]
fn the_metadata_bar_shows_the_store_name_and_genres_in_order_and_cached_when_stale(
    cx: &mut TestAppContext,
) {
    // Fresh details: the name and every genre, in store order, no `Cached`.
    let h = harness(
        cx,
        Script::new(profile(APP_ID, "")).metadata(lookup(
            SteamMetadataLookupState::Ready,
            Some("Elden Ring"),
            &["Action", "RPG", "Adventure"],
        )),
    );
    h.open(cx);
    assert!(h.drawn(cx, METADATA_BAR).is_some());
    assert!(h.drawn(cx, "Elden Ring").is_some(), "the exact store name");
    // The genre chips show the exact descriptions, in store order.
    let first = drawn(&h, cx, genre(0, "Action"));
    let second = drawn(&h, cx, genre(1, "RPG"));
    let third = drawn(&h, cx, genre(2, "Adventure"));
    assert_eq!(first.origin.y, second.origin.y, "the chips share a row");
    assert!(first.origin.x < second.origin.x && second.origin.x < third.origin.x);
    assert!(h.drawn(cx, METADATA_CACHED_LABEL).is_none());
    // A named group between the header and the section tabs.
    let group = h.sim.find(cx, METADATA_BAR);
    assert_eq!(group.role(), Some(gpui::Role::Group));
    assert_eq!(group.label(), Some("Game metadata"));
    let title = span(&h, cx, "profile-editor.title");
    let bar = span(&h, cx, METADATA_BAR);
    let tabs = span_of(&h, cx, "profile-editor.section.0");
    assert!(
        title.1 <= bar.0 && bar.1 <= tabs.0,
        "{title:?} {bar:?} {tabs:?}"
    );
    // Asked once, for the profile's app id, on load; nothing saved.
    assert_eq!(h.log.borrow().metadata, [APP_ID.to_owned()]);
    assert_eq!(h.log.borrow().saves, 0);

    // A stale lookup keeps its details and adds the `Cached` chip.
    let h = harness(
        cx,
        Script::new(profile(APP_ID, "")).metadata(lookup(
            SteamMetadataLookupState::Stale,
            Some("Elden Ring"),
            &["Action"],
        )),
    );
    h.open(cx);
    assert!(h.drawn(cx, "Elden Ring").is_some() && h.drawn(cx, genre(0, "Action")).is_some());
    assert!(
        h.drawn(cx, METADATA_CACHED_LABEL).is_some(),
        "the exact `Cached` chip"
    );

    // Stale with no details: the bar still shows, with only `Cached`.
    let h = harness(
        cx,
        Script::new(profile(APP_ID, "")).metadata(lookup(
            SteamMetadataLookupState::Stale,
            None,
            &[],
        )),
    );
    h.open(cx);
    assert!(h.drawn(cx, METADATA_BAR).is_some());
    assert!(h.drawn(cx, METADATA_CACHED_LABEL).is_some());
    assert!(
        h.read(cx, |view| {
            view.editor()
                .game_metadata_bar()
                .is_some_and(|bar| bar.name.is_none() && bar.genres.is_empty() && bar.cached)
        }),
        "only the `Cached` chip"
    );

    // Unavailable, or ready with nothing to show: no bar.
    for hidden in [
        lookup(SteamMetadataLookupState::Unavailable, None, &[]),
        lookup(SteamMetadataLookupState::Ready, None, &[]),
        lookup(SteamMetadataLookupState::Ready, Some(""), &[]),
    ] {
        let h = harness(cx, Script::new(profile(APP_ID, "")).metadata(hidden));
        h.open(cx);
        assert!(h.drawn(cx, METADATA_BAR).is_none(), "hidden");
        assert!(h.read(cx, |view| view.editor().game_metadata_bar().is_none()));
    }
}

/// Opens the profile with the `umu` global runner and `coverage` answered,
/// on the Runtime section where the Runner select lives.
fn open_with_runner(cx: &mut TestAppContext, coverage: CsvCoverage, host: OverlaysHost) -> Harness {
    let h = harness(
        cx,
        Script::new(profile(APP_ID, ""))
            .global_runner(UmuPreference::Umu)
            .coverage(coverage)
            .overlays(host),
    );
    h.open(cx);
    h.select(cx, EditorSection::Runtime);
    h
}

#[gpui::test]
fn the_umu_coverage_note_shows_an_info_control_with_the_tooltip_and_a_second_help_line(
    cx: &mut TestAppContext,
) {
    let tooltip = UMU_COVERAGE_TOOLTIP.replace("{id}", APP_ID);
    for (host, attached) in [
        (OverlaysHost::Standalone, true),
        (OverlaysHost::Embedded, true),
        (OverlaysHost::None, false),
    ] {
        let h = open_with_runner(cx, CsvCoverage::Missing, host);
        assert_eq!(
            h.log.borrow().coverage,
            [APP_ID.to_owned()],
            "asked once on load"
        );
        // Classic's `InfoTooltip`: a focusable Info control whose accessible
        // description is the exact tooltip, beside the Runner select.
        let info = h.sim.find(cx, UMU_INFO);
        assert_eq!(info.role(), Some(gpui::Role::Button));
        assert_eq!(info.label(), Some(UMU_INFO_LABEL));
        assert_eq!(info.description(), Some(tooltip.as_str()));
        let select = h.sim.find(cx, RUNNER).bounds();
        let at = info.bounds();
        assert!(
            at.origin.y >= select.origin.y
                && at.origin.y + at.size.height <= select.origin.y + select.size.height + px(2.),
            "the icon sits within the select's row: {at:?} vs {select:?}"
        );
        assert!(
            at.origin.x >= select.origin.x + select.size.width,
            "after the select"
        );
        // The host's handle reached the view, or did not: either way the
        // description is there.
        assert_eq!(h.read(cx, |view| view.overlays.is_some()), attached);
        // The hint line sits under the field's own help, which stays (the
        // `Field` widget's `field-help` line) with Classic's help text.
        assert!(h.drawn(cx, RUNNER_HINT).is_some(), "the coverage hint line");
        assert!(
            h.drawn(cx, RUNNER_HELP_LINE).is_some(),
            "the normal help stays"
        );
        assert_eq!(ProfileField::UmuPreference.help(), Some(RUNNER_HELP));
        assert_eq!(
            h.read(cx, |view| view
                .editor()
                .umu_coverage_note()
                .map(|note| note.hint)),
            Some(UMU_COVERAGE_HINT)
        );
        // Hovering the control runs the tooltip path without disturbing the
        // editor; the bubble itself belongs to the widgets' overlay layer
        // and is covered by its own suite (not observable from here).
        h.hover(cx, UMU_INFO);
        h.advance(cx, Duration::from_millis(501));
        assert_eq!(
            h.sim.find(cx, UMU_INFO).description(),
            Some(tooltip.as_str())
        );
        assert!(h.read(cx, |view| view.editor().umu_coverage_note().is_some()));
    }

    // A covered app id shows nothing and asks nothing more.
    let h = open_with_runner(cx, CsvCoverage::Found, OverlaysHost::Standalone);
    assert!(h.sim.try_find(cx, UMU_INFO).is_none());
    assert!(h.drawn(cx, RUNNER_HINT).is_none());
    assert!(h.read(cx, |view| view.editor().umu_coverage_note().is_none()));
    assert!(h.drawn(cx, RUNNER_HELP_LINE).is_some());

    // A runner that is not umu never asks, so nothing shows.
    let h = harness(
        cx,
        Script::new(profile(APP_ID, "")).coverage(CsvCoverage::Missing),
    );
    h.open(cx);
    h.select(cx, EditorSection::Runtime);
    assert!(h.log.borrow().coverage.is_empty(), "Auto never asks");
    assert!(h.sim.try_find(cx, UMU_INFO).is_none());
    assert!(h.drawn(cx, RUNNER_HINT).is_none());
}

/// Opens the profile with `suggestion` as the runtime suggestion answer.
fn open_with_suggestion(cx: &mut TestAppContext, suggestion: ProtonSuggestion) -> Harness {
    let h = harness(cx, Script::new(profile(APP_ID, "")).suggestion(suggestion));
    h.open(cx);
    h
}

#[gpui::test]
fn grouped_sections_draw_one_suggestion_and_one_of_each_action(cx: &mut TestAppContext) {
    let h = harness(
        cx,
        Script::new(profile(APP_ID, ""))
            .suggestion(missing(VERSION))
            .overlays(OverlaysHost::SectionGroup),
    );
    h.open(cx);
    assert!(h.drawn(cx, SUGGESTION).is_some());
    let first_field_top = h
        .sim
        .find(cx, id(ProfileField::ProfileName))
        .bounds()
        .origin
        .y;
    cx.update_window(h.window, |_, window, _| {
        let controls = gpui_base::test_support::snapshots(window);
        for id in [SUGGESTION, SUGGESTION_INSTALL, SUGGESTION_DISMISS] {
            let id = gpui::ElementId::Name(id.into());
            let matching: Vec<_> = controls
                .iter()
                .filter(|control| control.path().last() == Some(&id))
                .collect();
            assert_eq!(matching.len(), 1, "{id:?} has one registered element");
            let bounds = matching[0].bounds();
            assert!(
                bounds.origin.y + bounds.size.height <= first_field_top,
                "{id:?} belongs to the notice above the sections"
            );
        }
    })
    .unwrap();
}

#[gpui::test]
fn the_suggestion_banner_only_shows_for_a_missing_undismissed_suggestion(cx: &mut TestAppContext) {
    // Matched or Unknown: nothing.
    for suggestion in [
        ProtonSuggestion::default(),
        ProtonSuggestion {
            status: ProtonMatchStatus::Matched,
            community_version: Some(VERSION.to_owned()),
            matched_install_name: Some("Proton 9.0 (Steam)".to_owned()),
            recommended_version: None,
        },
    ] {
        let h = open_with_suggestion(cx, suggestion);
        assert!(h.drawn(cx, SUGGESTION).is_none());
    }
    // A failed lookup (nothing scripted): nothing either.
    let h = harness(cx, Script::new(profile(APP_ID, "")));
    h.open(cx);
    assert!(h.drawn(cx, SUGGESTION).is_none());
    assert!(h.read(cx, |view| view
        .editor()
        .runtime_suggestion_banner()
        .is_none()));

    // Missing: the banner with Classic's title, body and buttons.
    let h = open_with_suggestion(cx, missing(VERSION));
    assert_eq!(
        h.log.borrow().suggestions,
        [("Alpha Quest".to_owned(), Some("/steam".to_owned()))],
        "asked for the game under the context's root"
    );
    let banner = h.sim.find(cx, SUGGESTION);
    assert_eq!(banner.role(), Some(gpui::Role::Status));
    assert_eq!(banner.label(), Some(RUNTIME_SUGGESTION_TITLE));
    assert!(
        h.drawn(cx, RUNTIME_SUGGESTION_TITLE).is_some(),
        "the exact title"
    );
    let body = leak(runtime_suggestion_body(VERSION));
    assert!(h.drawn(cx, body).is_some(), "the exact body");
    let install = h.sim.find(cx, SUGGESTION_INSTALL);
    assert_eq!(install.label(), Some(RUNTIME_SUGGESTION_INSTALL));
    assert!(h.read(cx, |view| {
        view.editor()
            .runtime_suggestion_banner()
            .expect("banner")
            .can_install
    }));
    assert_eq!(
        h.sim.find(cx, SUGGESTION_DISMISS).label(),
        Some(RUNTIME_SUGGESTION_DISMISS)
    );
    assert!(h.drawn(cx, SUGGESTION_ERROR).is_none());
    // Between the header and the section tabs.
    let title = span(&h, cx, "profile-editor.title");
    let bar = span(&h, cx, SUGGESTION);
    let tabs = span_of(&h, cx, "profile-editor.section.0");
    assert!(
        title.1 <= bar.0 && bar.1 <= tabs.0,
        "{title:?} {bar:?} {tabs:?}"
    );
    assert!(h.drawn(cx, METADATA_BAR).is_none(), "no metadata scripted");

    // Dismiss hides it with no service call; the same query is not asked
    // again, so it stays hidden...
    let before = total_calls(&h);
    h.sim.click(cx, SUGGESTION_DISMISS);
    assert!(h.drawn(cx, SUGGESTION).is_none());
    assert_eq!(total_calls(&h), before, "dismiss calls nothing");
    blur(&h, cx, ProfileField::GameName);
    assert!(h.drawn(cx, SUGGESTION).is_none());
    assert_eq!(total_calls(&h), before, "memoized");
    // ...until the game name changes and is committed: a new query, and
    // the answer shows the banner again (typing alone calls nothing).
    replace_text(&h, cx, ProfileField::GameName, "Beta Quest");
    assert_eq!(total_calls(&h), before, "typing calls nothing");
    blur(&h, cx, ProfileField::GameName);
    h.settle(cx, |cx| h.read(cx, settled));
    assert_eq!(
        *h.log.borrow().suggestions,
        [
            ("Alpha Quest".to_owned(), Some("/steam".to_owned())),
            ("Beta Quest".to_owned(), Some("/steam".to_owned())),
        ]
    );
    assert!(h.drawn(cx, SUGGESTION).is_some());
}

/// Whether the view-model lets the banner's Install start.
fn can_install(h: &Harness, cx: &mut TestAppContext) -> bool {
    h.read(cx, |view| {
        view.editor()
            .runtime_suggestion_banner()
            .expect("banner")
            .can_install
    })
}

/// Whether keyboard focus is on `id`.
fn focused(h: &Harness, cx: &mut TestAppContext, id: &str) -> bool {
    h.read(cx, |view| {
        view.focused().is_some_and(|focused| focused.as_str() == id)
    })
}

#[gpui::test]
fn install_is_disabled_without_a_recommended_version_or_writable_root(cx: &mut TestAppContext) {
    // A Missing suggestion with no version to install: the selector keeps
    // Install disabled; pressing it starts nothing and takes no focus.
    let h = open_with_suggestion(
        cx,
        ProtonSuggestion {
            status: ProtonMatchStatus::Missing,
            community_version: Some(VERSION.to_owned()),
            matched_install_name: None,
            recommended_version: None,
        },
    );
    assert!(!can_install(&h, cx));
    assert_eq!(
        h.sim.find(cx, SUGGESTION_INSTALL).label(),
        Some(RUNTIME_SUGGESTION_INSTALL)
    );
    h.sim.click(cx, SUGGESTION_INSTALL);
    assert!(h.log.borrow().installs.is_empty());
    assert!(
        !focused(&h, cx, SUGGESTION_INSTALL),
        "a disabled control takes no focus"
    );

    // A Steam path does not make the install available when the backend has
    // no writable trusted root. The button and the banner explain why.
    let h = harness(
        cx,
        Script::new(profile(APP_ID, ""))
            .suggestion(missing(VERSION))
            .no_writable_install_root(),
    );
    h.open(cx);
    assert!(h.drawn(cx, SUGGESTION).is_some());
    let reason = "No writable trusted Proton install location is available.";
    let install = h.sim.find(cx, SUGGESTION_INSTALL);
    assert_eq!(install.label(), Some(RUNTIME_SUGGESTION_INSTALL));
    assert_eq!(install.description(), Some(reason));
    assert!(h.drawn(cx, reason).is_some());
    assert!(!can_install(&h, cx));
    h.sim.click(cx, SUGGESTION_INSTALL);
    assert!(h.log.borrow().installs.is_empty());
    assert!(!focused(&h, cx, SUGGESTION_INSTALL));
}

#[gpui::test]
fn writable_trusted_root_allows_install_without_a_steam_path(cx: &mut TestAppContext) {
    let h = harness(
        cx,
        Script::new(profile(APP_ID, ""))
            .suggestion(missing(VERSION))
            .no_steam_root(),
    );
    h.open(cx);
    assert_eq!(
        h.log.borrow().suggestions,
        [("Alpha Quest".to_owned(), None)]
    );
    assert!(can_install(&h, cx));
    assert_eq!(h.sim.find(cx, SUGGESTION_INSTALL).description(), None);
    h.sim.click(cx, SUGGESTION_INSTALL);
    h.settle(cx, |cx| h.read(cx, settled));
    assert_eq!(h.log.borrow().installs, [VERSION.to_owned()]);
}

#[gpui::test]
fn a_failed_install_keeps_the_banner_with_its_error_and_a_successful_one_reloads_the_list(
    cx: &mut TestAppContext,
) {
    // Failure: the error shows in the banner, as an alert, announced, and
    // Install can be pressed again.
    let h = harness(
        cx,
        Script::new(profile(APP_ID, ""))
            .suggestion(missing(VERSION))
            .install(Err(unavailable("offline mode is enabled"))),
    );
    h.open(cx);
    assert!(h.drawn(cx, SUGGESTION_ERROR).is_none());
    h.sim.click(cx, SUGGESTION_INSTALL);
    h.settle(cx, |cx| h.read(cx, settled));
    assert_eq!(h.log.borrow().installs, [VERSION.to_owned()]);
    let error = h.sim.find(cx, SUGGESTION_ERROR);
    assert_eq!(error.role(), Some(gpui::Role::Alert));
    assert_eq!(
        error.label(),
        Some("offline mode is enabled"),
        "the exact message"
    );
    assert_eq!(
        h.announce(cx, Politeness::Assertive).as_deref(),
        Some("offline mode is enabled")
    );
    assert!(h.drawn(cx, SUGGESTION).is_some(), "the banner stays");
    assert!(can_install(&h, cx), "a retry is possible");
    assert_eq!(
        h.sim.find(cx, SUGGESTION_INSTALL).label(),
        Some(RUNTIME_SUGGESTION_INSTALL)
    );
    // The Proton list is not reloaded for a failure.
    assert_eq!(h.log.borrow().proton_lists, 1);
    assert_eq!(h.log.borrow().saves, 0);

    // Success: held while it runs, then the banner goes away and the Proton
    // install list is listed again (the forced refresh).
    let h = harness(
        cx,
        Script::new(profile(APP_ID, ""))
            .suggestion(missing(VERSION))
            .installs(installed()),
    );
    h.open(cx);
    let lists_before = h.log.borrow().proton_lists;
    assert!(h.drawn(cx, SUGGESTION).is_some());
    h.install_gate.hold(true);
    h.sim.click(cx, SUGGESTION_INSTALL);
    h.settle(cx, |_| h.install_gate.pending() == 1);
    assert_eq!(
        h.sim.find(cx, SUGGESTION_INSTALL).label(),
        Some(RUNTIME_SUGGESTION_INSTALLING)
    );
    assert!(!can_install(&h, cx), "disabled while installing");
    assert_eq!(
        h.sim.find(cx, SUGGESTION_DISMISS).label(),
        Some(RUNTIME_SUGGESTION_DISMISS)
    );
    h.sim.click(cx, SUGGESTION_INSTALL);
    assert_eq!(h.log.borrow().installs.len(), 1, "one install at a time");
    assert_eq!(
        h.log.borrow().proton_lists,
        lists_before,
        "no reload before the outcome"
    );
    h.install_gate.hold(false);
    h.install_gate.release();
    h.settle(cx, |cx| h.read(cx, settled));
    assert!(h.drawn(cx, SUGGESTION).is_none());
    assert!(h.sim.try_find(cx, SUGGESTION_INSTALL).is_none());
    assert_eq!(h.log.borrow().installs.len(), 1);
    assert_eq!(
        h.log.borrow().proton_lists,
        lists_before + 1,
        "the list reloaded"
    );
    h.read(cx, |view| {
        let (installs, labels, _selected) = view.editor().proton_options();
        assert_eq!(installs.len(), 1);
        assert_eq!(installs[0].name, VERSION);
        assert_eq!(labels, [VERSION.to_owned()]);
    });
    assert_eq!(
        h.log.borrow().saves,
        0,
        "an install never saves the profile"
    );
}

#[gpui::test]
fn profile_name_suggestions_come_from_the_context_and_accepting_one_only_edits(
    cx: &mut TestAppContext,
) {
    let h = harness(
        cx,
        Script::new(profile(APP_ID, "")).names(&["Alpha", "Beta", "Alpine"]),
    );
    h.view.update(cx, |view, cx| view.open(OpenTarget::New, cx));
    h.settle(cx, |cx| {
        h.read(cx, |view| {
            settled(view) && !view.editor().profile_name_suggestions().is_empty()
        })
    });
    // The rows are the context's names, in the backend's order, and they
    // arrived with the context: no call of their own.
    let before = total_calls(&h);
    h.view.read_with(cx, |view, cx| {
        assert_eq!(view.name_suggestions.len(cx), 3);
        assert_eq!(
            view.editor().profile_name_suggestions(),
            ["Alpha", "Beta", "Alpine"]
        );
    });
    assert_eq!(total_calls(&h), before);
    assert_eq!(h.log.borrow().saves, 0);
    // Typing offers the matching rows; Down, Enter accepts one, which is an
    // ordinary edit: no save.
    h.activate(cx);
    h.sim.click(cx, id(ProfileField::ProfileName));
    h.sim.type_text(cx, "al");
    assert!(
        h.drawn(cx, row(ProfileField::ProfileName, 0)).is_some(),
        "Alpha"
    );
    assert!(
        h.drawn(cx, row(ProfileField::ProfileName, 1)).is_none(),
        "Beta does not match"
    );
    assert!(
        h.drawn(cx, row(ProfileField::ProfileName, 2)).is_some(),
        "Alpine"
    );
    h.sim.tap_key(cx, "down");
    h.sim.tap_key(cx, "enter");
    h.view.read_with(cx, |view, _| {
        assert_eq!(view.editor().draft().identity.name, "Alpha");
    });
    assert!(
        h.drawn(cx, row(ProfileField::ProfileName, 0)).is_none(),
        "the rows closed"
    );
    assert_eq!(h.log.borrow().saves, 0, "accepting a row is not a save");
    assert!(h.read(cx, |view| view.editor().saved_name().is_none()));
    // Other text inputs offer nothing: the Game Name has no rows.
    h.select(cx, EditorSection::Identity);
    h.sim.click(cx, id(ProfileField::GameName));
    h.sim.type_text(cx, "a");
    assert!(h.drawn(cx, row(ProfileField::GameName, 0)).is_none());

    // A saved profile's name is read-only: the disabled field offers none.
    let h = harness(
        cx,
        Script::new(profile(APP_ID, "")).names(&["Alpha", "Beta"]),
    );
    h.open(cx);
    assert!(!h.read(cx, |view| view
        .editor()
        .is_editable(ProfileField::ProfileName)));
    assert_eq!(
        h.read(cx, |view| view.editor().profile_name_suggestions().to_vec()),
        ["Alpha", "Beta"]
    );
    assert!(h.drawn(cx, row(ProfileField::ProfileName, 0)).is_none());
}

#[gpui::test]
fn the_dependency_input_offers_the_known_verbs_and_accepting_one_does_not_add(
    cx: &mut TestAppContext,
) {
    let h = harness(cx, Script::new(profile(APP_ID, "")));
    h.open(cx);
    h.select(cx, EditorSection::Trainer);
    // The rows are Classic's static verbs, in Classic's order.
    let options = h.read(cx, |view| {
        view.editor()
            .prefix_dependency_suggestions()
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
    });
    assert_eq!(options.len(), 12);
    assert_eq!(options[..3], ["dotnet48", "dotnet40", "dotnet35"]);
    h.view.read_with(cx, |view, cx| {
        assert_eq!(view.dependency_suggestions.len(cx), 12);
    });
    let before = total_calls(&h);
    h.activate(cx);
    h.sim.click(cx, id(ProfileField::PrefixDependencies));
    h.sim.type_text(cx, "dotnet4");
    // Case-insensitive substring matches in order: dotnet48, dotnet40.
    assert!(
        h.drawn(cx, row(ProfileField::PrefixDependencies, 0))
            .is_some(),
        "dotnet48"
    );
    assert!(
        h.drawn(cx, row(ProfileField::PrefixDependencies, 1))
            .is_some(),
        "dotnet40"
    );
    assert!(
        h.drawn(cx, row(ProfileField::PrefixDependencies, 2))
            .is_none(),
        "dotnet35 does not match"
    );
    for key in ["down", "down", "enter"] {
        h.sim.tap_key(cx, key);
    }
    h.view.read_with(cx, |view, _| {
        assert_eq!(view.editor().dependency_input(), "dotnet40");
        assert!(
            view.editor()
                .draft()
                .trainer
                .required_protontricks
                .is_empty(),
            "not added"
        );
    });
    assert_eq!(total_calls(&h), before, "suggestions call nothing");
    assert_eq!(h.log.borrow().saves, 0);
    // Enter on the typed text then adds it, as before; still no save.
    h.sim.tap_key(cx, "enter");
    h.view.read_with(cx, |view, _| {
        assert_eq!(
            view.editor().draft().trainer.required_protontricks,
            ["dotnet40"]
        );
        assert_eq!(view.editor().dependency_input(), "");
    });
    assert_eq!(h.log.borrow().saves, 0, "adding never saves by itself");
}

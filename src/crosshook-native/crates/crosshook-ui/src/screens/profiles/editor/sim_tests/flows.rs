//! The YAN-819 flows on the real editor: import, fetch (online, offline and
//! keyless), clear, and the art snapshot boundary (typing loads nothing until
//! blur). The draft changes only through the editor's edit path and nothing
//! saves on its own.

use crosshook_view_model::profile::editor::{
    ArtAction, ArtKind, ArtNotice, ArtSource, EditorSection, ProfileField, ART_API_KEY_HINT,
};
use crosshook_widgets::overlay::Politeness;
use gpui::TestAppContext;

use super::support::{
    action_id, blur, harness, keyed, persist_current, profile, replace_text, Harness, Script,
    APP_ID, AUTO, COVER, CUSTOM,
};
use crate::media::{CoverState, TextureSize};
use crate::screens::profiles::editor::art::preview_dimensions;

const IMPORTED: &str = "Cover art imported. Save the profile to keep it.";
const FETCHED: &str = "Cover art fetched.";
const OFFLINE_HIT: &str = "Offline: Cover art loaded from the local cache.";
const OFFLINE_MISS: &str = "Offline: no cached Cover art. Connect, or import an image.";
const KEYLESS_HIT: &str = "No SteamGridDB API key: Cover art loaded from the local cache.";
const NOTICE: &str = "profile-editor.art-notice.game.custom_cover_art_path";

/// A saved profile with `app_id` and a custom `cover` path, online and keyed.
fn script(app_id: &str, cover: &str) -> Script {
    Script::new(profile(app_id, cover))
}

#[gpui::test]
fn import_writes_the_managed_path_into_the_dirty_draft_without_saving(cx: &mut TestAppContext) {
    let h = harness(cx, script(APP_ID, ""));
    h.open_media(cx);
    let before = h.covers.loads();

    // Import opens the art chooser and locks the slot meanwhile; pressing the
    // busy slot again starts no second operation.
    h.sim.click(cx, action_id(COVER, "import"));
    assert_eq!(h.chooser.specs(), [ArtKind::Cover.picker()]);
    let importing = h.sim.find(cx, action_id(COVER, "import"));
    assert_eq!(importing.label(), Some(ArtAction::Import.label()));
    assert_eq!(
        h.sim.find(cx, action_id(COVER, "fetch")).label(),
        Some("Fetch")
    );
    assert!(h.read(cx, |view| {
        !view.editor().can_import_art(COVER) && !view.editor().can_fetch_art(COVER)
    }));
    h.sim.click(cx, action_id(COVER, "fetch"));
    h.sim.click(cx, action_id(COVER, "import"));
    assert_eq!(h.chooser.specs().len(), 1);
    assert!(h.log.borrow().imports.is_empty() && h.log.borrow().fetches.is_empty());

    // The picked host path reaches import_art; the managed path lands in the draft.
    h.chooser.pick("/run/host/home/deck/picked.png");
    h.settle(cx, |cx| h.backdrop(cx) && h.settled(cx, COVER));
    let log = h.log.borrow();
    assert_eq!(
        log.imports,
        [("/run/host/home/deck/picked.png".to_owned(), ArtKind::Cover)]
    );
    assert_eq!(log.saves, 0, "import never saves on its own");
    drop(log);
    h.read(cx, |view| {
        let editor = view.editor();
        assert_eq!(
            editor.draft().media.cover_art_path,
            "/managed/media/cover.png"
        );
        assert!(editor.form().is_dirty(COVER) && editor.is_dirty());
        assert_eq!(editor.art_source(COVER), ArtSource::Custom);
        assert_eq!(
            editor.art_notice(COVER),
            Some(&ArtNotice::Info(IMPORTED.to_owned()))
        );
    });
    assert_eq!(
        h.announce(cx, Politeness::Polite).as_deref(),
        Some(IMPORTED)
    );
    assert!(h.drawn(cx, NOTICE).is_some());

    // Every art input was invalidated: the custom file now backs the cover
    // preview and the tabs, with its own dominant colour.
    let since = h.covers.loads()[before.len()..].to_vec();
    let custom = since.iter().filter(|key| key.custom_path.is_some()).count();
    assert_eq!(custom, 2, "backdrop and cover preview: {since:?}");
    assert!(since
        .iter()
        .filter(|key| key.custom_path.is_some())
        .all(|key| key.kind == ArtKind::Cover));
    assert_eq!(h.colour(cx), Some(CUSTOM));
    assert!(matches!(
        h.preview(cx, COVER, ArtKind::Cover),
        Some(CoverState::Ready(cover)) if cover.colour == Some(CUSTOM)
    ));
}

/// A finished fetch left the draft untouched, saved nothing and shows `text`.
fn assert_fetched(h: &Harness, cx: &mut TestAppContext, field: ProfileField, text: &str) {
    h.read(cx, |view| {
        let editor = view.editor();
        assert_eq!(
            editor.art_notice(field),
            Some(&ArtNotice::Info(text.to_owned()))
        );
        let media = &editor.draft().media;
        assert!(
            media.cover_art_path.is_empty()
                && media.portrait_art_path.is_empty()
                && media.background_art_path.is_empty(),
            "fetch never writes a path into the draft"
        );
        assert!(!editor.is_dirty());
    });
    assert_eq!(h.log.borrow().saves, 0);
    assert_eq!(h.announce(cx, Politeness::Polite).as_deref(), Some(text));
    assert!(h.drawn(cx, NOTICE).is_some());
}

#[gpui::test]
fn fetch_reloads_automatic_art_and_explains_offline_and_keyless_without_editing(
    cx: &mut TestAppContext,
) {
    // Online with a key: the service answers with art and every input reloads once.
    let h = harness(cx, script(APP_ID, "").context(false, true));
    h.open_media(cx);
    assert_eq!(h.read(cx, |view| view.editor().art_api_key_hint()), None);
    assert!(h.drawn(cx, "profile-editor.media-api-key-hint").is_none());
    let before = h.covers.loads();
    h.sim.click(cx, action_id(COVER, "fetch"));
    h.settle(cx, |cx| {
        h.backdrop(cx) && h.previews(cx) && h.settled(cx, COVER)
    });
    assert_eq!(
        h.log.borrow().fetches,
        [(APP_ID.to_owned(), ArtKind::Cover)]
    );
    assert_eq!(keyed(&h.covers.loads()[before.len()..]), keyed(&before));
    assert_fetched(&h, cx, COVER, FETCHED);

    // Offline: a cache hit says so and reloads like online.
    let h = harness(cx, script(APP_ID, "").context(true, true));
    h.open_media(cx);
    let before = h.covers.loads();
    h.sim.click(cx, action_id(COVER, "fetch"));
    h.settle(cx, |cx| {
        h.backdrop(cx) && h.previews(cx) && h.settled(cx, COVER)
    });
    assert_eq!(keyed(&h.covers.loads()[before.len()..]), keyed(&before));
    assert_fetched(&h, cx, COVER, OFFLINE_HIT);

    // Offline with nothing cached: the notice explains and nothing reloads.
    let h = harness(cx, script(APP_ID, "").context(true, true).fetch_miss());
    h.open_media(cx);
    let before = h.covers.loads();
    h.sim.click(cx, action_id(COVER, "fetch"));
    h.settle(cx, |cx| h.settled(cx, COVER));
    assert_eq!(
        h.covers.loads().len(),
        before.len(),
        "a miss invalidates nothing"
    );
    let miss = ArtNotice::Info(OFFLINE_MISS.to_owned());
    assert!(h.read(cx, |view| view.editor().art_notice(COVER) == Some(&miss)));
    assert_eq!(h.log.borrow().saves, 0);
    assert!(h.backdrop(cx) && h.previews(cx), "the shown art stays");

    // Keyless and online: the Settings hint shows and the lookup stays cache-only.
    let h = harness(cx, script(APP_ID, "").context(false, false));
    h.open_media(cx);
    assert_eq!(
        h.read(cx, |view| view.editor().art_api_key_hint()),
        Some(ART_API_KEY_HINT)
    );
    assert!(h.drawn(cx, "profile-editor.media-api-key-hint").is_some());
    h.sim.click(cx, action_id(COVER, "fetch"));
    h.settle(cx, |cx| h.settled(cx, COVER));
    assert_fetched(&h, cx, COVER, KEYLESS_HIT);
}

#[gpui::test]
fn clear_empties_the_custom_field_through_the_edit_path_and_resumes_the_other_source(
    cx: &mut TestAppContext,
) {
    // With an app id, automatic art resumes.
    let h = harness(cx, script(APP_ID, "/art/custom.png"));
    h.open_media(cx);
    assert_eq!(h.colour(cx), Some(CUSTOM));
    let before = h.covers.loads();
    h.sim.click(cx, action_id(COVER, "clear"));
    h.settle(cx, |cx| h.colour(cx) == Some(AUTO) && h.previews(cx));
    h.read(cx, |view| {
        let editor = view.editor();
        assert!(editor.draft().media.cover_art_path.is_empty());
        assert!(editor.form().is_dirty(COVER) && editor.art_notice(COVER).is_none());
        assert_eq!(editor.art_source(COVER), ArtSource::Auto);
    });
    assert!(h.sim.try_find(cx, action_id(COVER, "clear")).is_none());
    let since = h.covers.loads()[before.len()..].to_vec();
    assert!(
        since.iter().all(|key| key.custom_path.is_none()),
        "{since:?}"
    );
    let log = h.log.borrow();
    assert!(log.imports.is_empty() && log.fetches.is_empty() && log.saves == 0);
    drop(log);

    // Without one, the placeholder resumes. The typed path was never saved,
    // so Clear returns the field to its loaded value and the form is clean.
    let h = harness(cx, script("", ""));
    h.open(cx);
    h.select(cx, EditorSection::Media);
    replace_text(&h, cx, COVER, "/art/typed.png");
    assert!(h.read(cx, |view| view.editor().form().is_dirty(COVER)));
    blur(&h, cx, COVER);
    h.settle(cx, |cx| h.backdrop(cx));
    h.sim.click(cx, action_id(COVER, "clear"));
    h.settle(cx, |cx| h.read(cx, |view| view.backdrop_image().is_none()));
    assert_eq!(
        h.read(cx, |view| view.editor().art_source(COVER)),
        ArtSource::NotSet
    );
    assert!(h.read(cx, |view| !view.editor().form().is_dirty(COVER)));
    assert!(h.preview(cx, COVER, ArtKind::Cover).is_none());
    assert!(h.drawn(cx, "profile-editor.backdrop").is_none());
    assert_eq!(h.log.borrow().saves, 0);
}

#[gpui::test]
fn typing_art_inputs_loads_nothing_until_blur(cx: &mut TestAppContext) {
    let h = harness(cx, script("", ""));
    h.open(cx);
    h.select(cx, EditorSection::Runtime);
    h.covers.reset();
    replace_text(&h, cx, ProfileField::RuntimeSteamAppId, APP_ID);
    assert!(h.covers.loads().is_empty(), "typing an app id loads no art");
    persist_current(&h, cx);
    assert!(
        h.covers.loads().is_empty(),
        "an ordinary autosave acknowledgement must not refresh the focused app id"
    );
    blur(&h, cx, ProfileField::RuntimeSteamAppId);
    h.settle(cx, |cx| h.backdrop(cx));
    let loads = h.covers.loads();
    assert_eq!(loads.len(), 1, "blur loads the backdrop once: {loads:?}");
    let load = &loads[0];
    assert_eq!(
        (load.app_id.as_str(), load.custom_path.as_ref(), load.kind),
        (APP_ID, None, ArtKind::Cover)
    );

    h.select(cx, EditorSection::Media);
    h.settle(cx, |cx| h.previews(cx));
    h.covers.reset();
    replace_text(&h, cx, COVER, "/art/typed.png");
    assert!(
        h.covers.loads().is_empty(),
        "typing an art path loads no art"
    );
    persist_current(&h, cx);
    assert!(
        h.covers.loads().is_empty(),
        "an ordinary autosave acknowledgement must not refresh the focused art path"
    );
    blur(&h, cx, COVER);
    h.settle(cx, |cx| h.backdrop(cx) && h.colour(cx) == Some(CUSTOM));
    let loads = h.covers.loads();
    assert_eq!(
        loads.len(),
        2,
        "the cover preview and the backdrop: {loads:?}"
    );
    assert!(loads
        .iter()
        .all(|key| key.kind == ArtKind::Cover
            && key.custom_path.as_deref() == Some("/art/typed.png")));
    let (width, height) = preview_dimensions(ArtKind::Cover);
    let preview = TextureSize::from_layout(width, height, h.scale(cx));
    assert!(loads.iter().any(|key| key.size == preview), "cover preview");
}

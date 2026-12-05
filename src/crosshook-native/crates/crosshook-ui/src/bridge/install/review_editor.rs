//! The install review's embedded profile editor (Classic `ProfileFormSections`
//! in review mode): a reviewing editor seeded with the review base, and the
//! replay of its edits onto the live review base when the review saves.
//!
//! The editor holds a snapshot taken when the review opens. The save replays
//! only the fields the user changed in it (`apply_draft_onto`) on the live
//! base (form, launch draft and install result), so page edits made after the
//! review opened still apply to every field the editor left alone.

use std::rc::Rc;

use crosshook_view_model::profile::editor::{apply_draft_onto, LoadedProfile, ProfileDraft};
use gpui::App;

use super::super::{
    AppProfileEditor, PortalFileChooser, ProfileBase, ProfileEditorEffects, ProfileEditorPort,
    ProfileEditorRuntime, Session,
};
use super::ReviewProfile;
use crate::bridge::FileChooser;

/// Builds the review's editor runtime, seeded with a review base and the
/// name the review shows.
pub type ReviewEditorFactory =
    Rc<dyn Fn(&ReviewProfile, &str, &App) -> Rc<dyn ProfileEditorRuntime>>;

/// The production factory: the profile editor port and the portal chooser.
pub fn review_editor_factory(session: &Session) -> ReviewEditorFactory {
    let session = session.clone();
    Rc::new(move |profile, name, cx| {
        seeded(
            AppProfileEditor::new(&session),
            Rc::new(PortalFileChooser::new(&session, cx)),
            profile,
            name,
        )
    })
}

/// A reviewing runtime over `port` whose new-profile load is `profile`.
pub(crate) fn seeded<P: ProfileEditorPort>(
    port: P,
    chooser: Rc<dyn FileChooser>,
    profile: &ReviewProfile,
    name: &str,
) -> Rc<dyn ProfileEditorRuntime> {
    ProfileEditorEffects::reviewing_runner(
        port,
        chooser,
        LoadedProfile {
            name: None,
            base: ProfileBase(profile.0.clone()),
            draft: ProfileDraft::from_profile(&profile.0, name),
        },
    )
}

/// `live` with the editor's edits (its `draft` against the `base` it was
/// seeded with) replayed on it.
pub fn review_with_edits(
    live: &ReviewProfile,
    base: &ProfileBase,
    draft: &ProfileDraft,
) -> ReviewProfile {
    ReviewProfile(apply_draft_onto(&live.0, &base.0, draft))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::GeneratedProfile;

    #[test]
    fn only_the_fields_edited_in_the_editor_override_the_live_base() {
        let seed = GeneratedProfile::for_test("/pfx/Game.exe", "/pfx").0;
        let base = ProfileBase(seed.clone());
        let mut draft = ProfileDraft::from_profile(&seed, "game");
        draft.trainer.path = "/trainers/t.exe".to_owned();
        // After the review opened, the page changed the cover art.
        let mut live = seed;
        live.game.custom_cover_art_path = "/art/live.png".to_owned();
        let saved = review_with_edits(&ReviewProfile(live), &base, &draft).0;
        assert_eq!(saved.trainer.path, "/trainers/t.exe");
        assert_eq!(saved.game.custom_cover_art_path, "/art/live.png");
        assert_eq!(saved.game.executable_path, "/pfx/Game.exe");
    }
}

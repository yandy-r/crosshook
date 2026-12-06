//! Revisions: an unedited draft hashes like its base, and the writer's
//! normalization does not change the revision.

use crosshook_core::profile::normalize_profile;
use crosshook_view_model::profile::editor::empty_profile;

use super::*;

fn base() -> ProfileBase {
    let mut profile = empty_profile();
    profile.game.name = "Alpha".to_owned();
    profile.game.executable_path = "/games/alpha/alpha.exe".to_owned();
    profile.runtime.prefix_path = "/pfx".to_owned();
    ProfileBase(normalize_profile(profile))
}

#[test]
fn an_unedited_draft_has_the_base_revision() {
    let base = base();
    let draft = ProfileDraft::from_profile(&base.0, "Alpha");
    assert_eq!(draft_revision(&base, &draft), loaded_revision(&base));
}

#[test]
fn normalization_the_writer_applies_does_not_change_the_revision() {
    let base = base();
    let mut draft = ProfileDraft::from_profile(&base.0, "Alpha");
    draft.runtime.prefix_path = "  /pfx  ".to_owned();
    assert_eq!(draft_revision(&base, &draft), loaded_revision(&base));
}

#[test]
fn an_edit_changes_the_revision() {
    let base = base();
    let mut draft = ProfileDraft::from_profile(&base.0, "Alpha");
    draft.runtime.prefix_path = "/other".to_owned();
    assert_ne!(draft_revision(&base, &draft), loaded_revision(&base));
}

#[test]
fn changed_fields_lists_differences_without_the_name() {
    let base = base();
    let a = ProfileDraft::from_profile(&base.0, "Alpha");
    let mut b = ProfileDraft::from_profile(&base.0, "Renamed");
    b.identity.game_name = "Other".to_owned();
    assert_eq!(changed_fields(&a, &b), vec![ProfileField::GameName]);
}

#[cfg(feature = "test-support")]
mod concurrent_save;

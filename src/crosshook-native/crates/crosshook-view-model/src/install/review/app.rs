//! Classic's install-result merge and the review seed over
//! `crosshook_core::profile::GameProfile` (`app` feature).
//!
//! Every struct deconstruction is exhaustive on purpose: a new profile
//! section must fail to compile here instead of silently being dropped from
//! the merge.

use crosshook_core::profile::GameProfile;

use super::ReviewDraft;

/// Classic `mergeInstallGameResultIntoDraft`.
///
/// The install result (`next`) is taken wholesale, except:
///
/// - the draft's (`current`) `launch`, `injection` and `local_override`
///   sections are kept (the user's launch tuning and machine-local paths are
///   not the installer's to replace);
/// - a non-blank current game name and custom cover, portrait and background
///   art win over the result's (user-edited identity and art are respected);
/// - the trainer section is the draft's, with the result's trainer path when
///   that is non-blank, else the draft's.
pub fn merge_install_game_result_into_draft(
    current: &GameProfile,
    next: &GameProfile,
) -> GameProfile {
    let mut merged = next.clone();
    merged.launch = current.launch.clone();
    merged.injection = current.injection.clone();
    merged.local_override = current.local_override.clone();
    merged.game.name = non_blank_or(&current.game.name, &next.game.name);
    merged.game.custom_cover_art_path = non_blank_or(
        &current.game.custom_cover_art_path,
        &next.game.custom_cover_art_path,
    );
    merged.game.custom_portrait_art_path = non_blank_or(
        &current.game.custom_portrait_art_path,
        &next.game.custom_portrait_art_path,
    );
    merged.game.custom_background_art_path = non_blank_or(
        &current.game.custom_background_art_path,
        &next.game.custom_background_art_path,
    );
    merged.trainer = current.trainer.clone();
    merged.trainer.path = non_blank_or(&next.trainer.path, &current.trainer.path);
    merged
}

/// `first` when it holds something other than whitespace, else `second`
/// (Classic's `a.trim() ? a : b`).
fn non_blank_or(first: &str, second: &str) -> String {
    if first.trim().is_empty() {
        second.to_owned()
    } else {
        first.to_owned()
    }
}

/// The review draft a profile holds: its final executable and working
/// directory.
#[must_use]
pub fn review_draft(profile: &GameProfile) -> ReviewDraft {
    ReviewDraft {
        executable_path: profile.game.executable_path.clone(),
        working_directory: profile.runtime.working_directory.clone(),
    }
}

/// `profile` with the review draft written back onto the two fields it edits,
/// for the save handoff.
#[must_use]
pub fn apply_review_draft(profile: &GameProfile, draft: &ReviewDraft) -> GameProfile {
    let mut profile = profile.clone();
    profile.game.executable_path = draft.executable_path.clone();
    profile.runtime.working_directory = draft.working_directory.clone();
    profile
}

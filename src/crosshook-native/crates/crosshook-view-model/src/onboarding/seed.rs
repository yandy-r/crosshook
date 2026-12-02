//! Seeding a new wizard draft from the game the user came from.
//!
//! Port of Classic `profileCreateSeed.ts` (`applyCreateSeed`) and its test
//! `profileCreateSeed.test.ts`. The wizard reads the seed once, when it
//! opens, after the draft was reset.
//!
//! # Draft mapping
//!
//! | Seed field         | Classic target                                    | Native [`ProfileDraft`] field                                 |
//! | ------------------ | ------------------------------------------------- | ------------------------------------------------------------- |
//! | `suggested_name`   | wizard profile name (applied by the wizard)       | `identity.name`                                               |
//! | `game_name`        | `game.name`                                       | `identity.game_name`                                          |
//! | `executable_path`  | `game.executable_path`                            | `identity.executable_path`                                    |
//! | `cover_art_path`   | `game.custom_cover_art_path`                      | `media.cover_art_path`                                        |
//! | `portrait_art_path`| `game.custom_portrait_art_path`                   | `media.portrait_art_path`                                     |
//! | `steam_app_id`     | `steam.app_id`, `runtime.steam_app_id`, `steam.enabled = true` | `runtime.steam_app_id`, `runtime.runtime_steam_app_id` |
//!
//! The draft has no `steam.enabled` flag: the editor derives it from the
//! runner method when it saves (`steam.enabled` is true exactly for
//! `steam_applaunch`), so a seeded app id does not touch the method.

use crate::profile::editor::state::ProfileDraft;
use crate::profile::editor::validation::is_valid_steam_app_id;

/// What a new profile starts with. Empty values are skipped.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ProfileCreateSeed {
    /// Pre-fills the profile name (not a game field).
    pub suggested_name: String,
    /// Pre-fills the game name.
    pub game_name: String,
    /// Pre-fills the game executable.
    pub executable_path: String,
    /// Pre-fills the custom cover art path.
    pub cover_art_path: String,
    /// Pre-fills the custom portrait art path.
    pub portrait_art_path: String,
    /// Pre-fills both Steam App IDs; ignored unless 1 to 12 ASCII digits.
    pub steam_app_id: Option<String>,
}

/// Whether `value` is a Steam App ID the seed accepts: non-empty and valid
/// for the editor (1 to 12 ASCII digits).
fn is_seedable_app_id(value: &str) -> bool {
    !value.is_empty() && is_valid_steam_app_id(value)
}

/// Sets `target` to `value` when `value` is not empty.
fn set_if_present(target: &mut String, value: &str) {
    if !value.is_empty() {
        value.clone_into(target);
    }
}

/// Merges `seed` into `draft`: only non-empty values are applied, and the
/// Steam App ID only when it is numeric. Anything the seed leaves out keeps
/// the draft's value.
pub fn apply_seed(draft: &mut ProfileDraft, seed: &ProfileCreateSeed) {
    set_if_present(&mut draft.identity.name, &seed.suggested_name);
    set_if_present(&mut draft.identity.game_name, &seed.game_name);
    set_if_present(&mut draft.identity.executable_path, &seed.executable_path);
    set_if_present(&mut draft.media.cover_art_path, &seed.cover_art_path);
    set_if_present(&mut draft.media.portrait_art_path, &seed.portrait_art_path);
    if let Some(app_id) = seed
        .steam_app_id
        .as_deref()
        .filter(|id| is_seedable_app_id(id))
    {
        app_id.clone_into(&mut draft.runtime.steam_app_id);
        app_id.clone_into(&mut draft.runtime.runtime_steam_app_id);
    }
}

#[cfg(test)]
#[path = "seed_tests.rs"]
mod tests;

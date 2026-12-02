//! The merge baseline for trainer edits made while a load ran (see `super::TrainerTab`).

use crosshook_view_model::hero::TrainerDraft;

/// `loaded` with only the fields `edited` changed against `snapshot`
/// applied: unedited fields take the disk values, so a later "Keep my
/// changes" cannot mistake them for local edits and overwrite an outside
/// change.
pub(super) fn replay_changes(
    snapshot: &TrainerDraft,
    edited: &TrainerDraft,
    loaded: TrainerDraft,
) -> TrainerDraft {
    let mut merged = loaded;
    if edited.trainer_path != snapshot.trainer_path {
        merged.trainer_path.clone_from(&edited.trainer_path);
    }
    if edited.trainer_type != snapshot.trainer_type {
        merged.trainer_type.clone_from(&edited.trainer_type);
    }
    if edited.loading_mode != snapshot.loading_mode {
        merged.loading_mode = edited.loading_mode;
    }
    if edited.gamescope_enabled != snapshot.gamescope_enabled {
        merged.gamescope_enabled = edited.gamescope_enabled;
        merged.gamescope_from_game = edited.gamescope_from_game;
    }
    let (before, after) = (&snapshot.injection, &edited.injection);
    if after.loaded_hooks != before.loaded_hooks {
        merged
            .injection
            .loaded_hooks
            .clone_from(&after.loaded_hooks);
    }
    if after.method != before.method {
        merged.injection.method = after.method;
    }
    if after.stage != before.stage {
        merged.injection.stage = after.stage;
    }
    if after.timeout_ms != before.timeout_ms {
        merged.injection.timeout_ms = after.timeout_ms;
    }
    if after.fallback != before.fallback {
        merged.injection.fallback = after.fallback;
    }
    merged
}

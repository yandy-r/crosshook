//! Runs core's custom environment gate ([`gate_custom_env`]) inside profile
//! commits, before the TOML is written (YAN-1581).
//!
//! A write may not add or change a reserved or invalid
//! `launch.custom_env_vars` entry (`Validation { field: "custom_env_vars" }`,
//! nothing written). Entries the stored profile already holds unchanged are
//! preserved and logged as warnings, so a profile saved before this rule
//! still saves; the launch then drops its reserved keys with a warning.

use crosshook_core::profile::{gate_custom_env, CustomEnvIssue, GameProfile};

use crate::AppError;

/// Gates the custom environment `candidate` would write over `stored` (the
/// profile as it is on disk; `None` for a new profile).
///
/// # Errors
/// `Validation { field: "custom_env_vars" }` naming the first problem entry
/// the write would add or change.
pub(super) fn enforce_custom_env(
    name: &str,
    candidate: &GameProfile,
    stored: Option<&GameProfile>,
) -> Result<(), AppError> {
    let empty = Default::default();
    let preserved = stored.map_or(&empty, |stored| &stored.launch.custom_env_vars);
    let kept = gate_custom_env(&candidate.launch.custom_env_vars, preserved)
        .map_err(|issue| AppError::validation("custom_env_vars", issue.to_string()))?;
    warn_kept(name, &kept);
    Ok(())
}

/// Logs the problem entries of a profile restored from its own history
/// (rollback): the profile already held them, so all are preserved.
pub(super) fn warn_restored_custom_env(name: &str, restored: &GameProfile) {
    let env = &restored.launch.custom_env_vars;
    // Every entry is in `preserved` with its own value, so this cannot fail.
    if let Ok(kept) = gate_custom_env(env, env) {
        warn_kept(name, &kept);
    }
}

fn warn_kept(name: &str, kept: &[CustomEnvIssue]) {
    for issue in kept {
        tracing::warn!(
            profile_name = %name,
            %issue,
            "profile keeps a stored custom env entry a new write may not add"
        );
    }
}

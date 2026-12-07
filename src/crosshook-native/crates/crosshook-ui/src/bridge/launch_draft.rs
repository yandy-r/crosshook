//! Writes a launch draft edited before a profile's first save
//! ([`LaunchDraft`]: the preset picker and the custom environment variables)
//! onto the profile's launch section. Shared by the install review's save and
//! the profile editor's new-profile save (the onboarding wizard), so both
//! stamp the same fields the same way Classic's create-mode draft does.

use crosshook_core::profile::{GameProfile, LaunchOptimizationsSection};
use crosshook_view_model::profile::launch_draft::LaunchDraft;

/// Writes `launch` onto `profile`'s launch section: the active preset, the
/// enabled optimization ids, the stored presets and the custom environment
/// variables. Every other launch field is left as it is.
pub(super) fn stamp_launch_draft(profile: &mut GameProfile, launch: &LaunchDraft) {
    let section = &mut profile.launch;
    section.active_preset = launch.active_preset.clone();
    section.optimizations.enabled_option_ids = launch.enabled_option_ids.clone();
    section.presets = launch
        .presets
        .iter()
        .map(|(key, ids)| {
            (
                key.clone(),
                LaunchOptimizationsSection {
                    enabled_option_ids: ids.clone(),
                    ..LaunchOptimizationsSection::default()
                },
            )
        })
        .collect();
    section.custom_env_vars = launch.custom_env_vars.clone();
}

//! The review step's required-field list.
//!
//! Port of Classic `wizardValidation.ts` (`evaluateWizardRequiredFields`).
//! Every rule is blocking and there are no warning-level rules. A value is
//! satisfied when it is non-blank after trimming; the runner method is
//! always satisfied because the native [`LaunchMethod`] is never unset.
//!
//! # Draft mapping
//!
//! Classic reads a `GameProfile` plus the wizard's profile name; the native
//! wizard reads the profile editor's [`ProfileDraft`]:
//!
//! | Rule id                 | Classic path                  | Native [`ProfileField`] (draft field)                   |
//! | ----------------------- | ----------------------------- | ------------------------------------------------------- |
//! | `profile-name`          | wizard `profileName`          | `ProfileName` (`identity.name`)                         |
//! | `game-name`             | `game.name`                   | `GameName` (`identity.game_name`)                       |
//! | `game-executable-path`  | `game.executable_path`        | `ExecutablePath` (`identity.executable_path`)           |
//! | `steam-app-id`          | `steam.app_id`                | `SteamAppId` (`runtime.steam_app_id`)                   |
//! | `steam-compatdata-path` | `steam.compatdata_path`       | `SteamCompatdataPath` (`runtime.steam_compatdata_path`) |
//! | `steam-proton-path`     | `steam.proton_path`           | `SteamProtonPath` (`runtime.steam_proton_path`)         |
//! | `runtime-prefix-path`   | `runtime.prefix_path`         | `RuntimePrefixPath` (`runtime.prefix_path`)             |
//! | `runtime-proton-path`   | `runtime.proton_path`         | `RuntimeProtonPath` (`runtime.runtime_proton_path`)     |

use crate::launch::LaunchMethod;
use crate::profile::editor::state::ProfileDraft;
use crate::profile::editor::ProfileField;

use super::readiness::{GLYPH_CHECK, GLYPH_CROSS};

/// One required-field row of the review step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequiredField {
    /// Stable id (`profile-name`, `game-name`, ...), Classic's row id suffix.
    pub id: &'static str,
    /// Row label, verbatim from Classic.
    pub label: &'static str,
    /// The editor field the row is about; a host jumps to it from a missing
    /// row (the runner method row is about [`ProfileField::LaunchMethod`]).
    pub field: ProfileField,
    /// Whether the value is filled in.
    pub satisfied: bool,
}

impl RequiredField {
    /// The row badge glyph: `✓` ready, `✗` missing.
    pub fn glyph(&self) -> &'static str {
        if self.satisfied {
            GLYPH_CHECK
        } else {
            GLYPH_CROSS
        }
    }

    /// The badge's accessible name: `Ready` or `Missing`.
    pub fn status_label(&self) -> &'static str {
        if self.satisfied {
            "Ready"
        } else {
            "Missing"
        }
    }
}

/// Whether `value` holds something other than whitespace.
fn not_blank(value: &str) -> bool {
    !value.trim().is_empty()
}

/// The required fields of `draft` for `method`, in Classic's order (which
/// also decides [`first_missing`]).
///
/// Always: profile name, game name, game executable path, runner method.
/// `steam_applaunch` adds the Steam App ID, compatdata path and Proton path;
/// `proton_run` adds the prefix path and Proton path (its Steam App ID is
/// optional); `native` adds nothing.
pub fn required_fields(draft: &ProfileDraft, method: LaunchMethod) -> Vec<RequiredField> {
    let filled = |field: ProfileField| draft.text(field).is_some_and(not_blank);
    let row = |id, label, field| RequiredField {
        id,
        label,
        field,
        satisfied: filled(field),
    };
    let mut fields = vec![
        row("profile-name", "Profile name", ProfileField::ProfileName),
        row("game-name", "Game name", ProfileField::GameName),
        row(
            "game-executable-path",
            "Game executable path",
            ProfileField::ExecutablePath,
        ),
        RequiredField {
            id: "runner-method",
            label: "Runner method",
            field: ProfileField::LaunchMethod,
            satisfied: true,
        },
    ];
    match method {
        LaunchMethod::SteamApplaunch => fields.extend([
            row("steam-app-id", "Steam App ID", ProfileField::SteamAppId),
            row(
                "steam-compatdata-path",
                "Steam prefix (compatdata) path",
                ProfileField::SteamCompatdataPath,
            ),
            row(
                "steam-proton-path",
                "Proton path",
                ProfileField::SteamProtonPath,
            ),
        ]),
        LaunchMethod::ProtonRun => fields.extend([
            row(
                "runtime-prefix-path",
                "Proton prefix path",
                ProfileField::RuntimePrefixPath,
            ),
            row(
                "runtime-proton-path",
                "Proton path",
                ProfileField::RuntimeProtonPath,
            ),
        ]),
        LaunchMethod::Native => {}
    }
    fields
}

/// The id of the first unsatisfied field in list order (Classic's
/// `firstMissingId`, the target of the disabled Save's description).
pub fn first_missing(fields: &[RequiredField]) -> Option<&'static str> {
    fields
        .iter()
        .find(|field| !field.satisfied)
        .map(|field| field.id)
}

/// Whether every required field is satisfied (Classic's `isReady`).
pub fn all_satisfied(fields: &[RequiredField]) -> bool {
    fields.iter().all(|field| field.satisfied)
}

#[cfg(test)]
#[path = "validation_tests.rs"]
mod tests;

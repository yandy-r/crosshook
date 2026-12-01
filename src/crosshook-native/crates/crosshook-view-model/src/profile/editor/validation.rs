//! Validation rules and messages, copied verbatim from Classic
//! (`profileValidation.ts`, `useProfileCrud.ts`, `RuntimeSection.tsx`,
//! `PrefixDependencyEditor.tsx`).
//!
//! - **Blocking (on save):** a blank profile name or game path keeps the save
//!   from starting ([`blocking_errors`]). Classic shows both in a banner; the
//!   native editor shows them on their fields.
//! - **Inline (as you type, non-blocking):** the `proton_run` Steam App ID
//!   ([`inline_error`]). Classic saves anyway and the backend rejects a
//!   malformed id as `Validation { field: "runtime.steam_app_id" }`, which
//!   the editor maps onto the field.
//! - **Prefix dependency add:** checked when a verb is added
//!   ([`check_prefix_dependency`]).

use super::fields::ProfileField;
use super::state::ProfileDraft;
use crate::launch::LaunchMethod;

/// Save with a blank profile name.
pub const PROFILE_NAME_REQUIRED: &str = "Profile name is required.";
/// Save with a blank game path.
pub const EXECUTABLE_REQUIRED: &str = "Game executable path is required before saving a profile.";
/// Malformed `proton_run` Steam App ID (shown while typing).
pub const STEAM_APP_ID_DIGITS: &str = "App ID must contain digits only";
/// Prefix dependency verb that is not a plain lowercase verb.
pub const PREFIX_DEPENDENCY_INVALID: &str =
    "Use lowercase letters, numbers, underscores, or hyphens; do not start with a flag.";

/// Longest Steam App ID, in digits (`MAX_STEAM_APP_ID_DIGITS` in core).
pub const MAX_STEAM_APP_ID_DIGITS: usize = 12;

/// Prefix dependency verbs Classic suggests while typing.
pub const KNOWN_PREFIX_DEPENDENCIES: &[&str] = &[
    "dotnet48",
    "dotnet40",
    "dotnet35",
    "vcrun2022",
    "vcrun2019",
    "d3dcompiler_47",
    "d3dx9",
    "corefonts",
    "allfonts",
    "dxvk",
    "xact",
    "xinput",
];

/// Whether `value` is a valid Steam App ID: empty, or 1 to 12 ASCII digits.
///
/// Mirrors `crosshook_core::steam::validate_steam_app_id` (which this crate
/// cannot call without the `app` feature); a test under that feature checks
/// both agree.
pub fn is_valid_steam_app_id(value: &str) -> bool {
    value.is_empty()
        || (value.len() <= MAX_STEAM_APP_ID_DIGITS && value.bytes().all(|b| b.is_ascii_digit()))
}

/// Whether the trimmed `value` names a game whose art can be looked up: 1 to
/// 12 ASCII digits with at least one nonzero digit. `"0"` is unset, as in
/// the art cache keys.
pub fn is_valid_art_app_id(value: &str) -> bool {
    let value = value.trim();
    is_valid_steam_app_id(value) && value.bytes().any(|b| b != b'0')
}

/// Errors that block a save, in field display order.
pub fn blocking_errors(draft: &ProfileDraft) -> Vec<(ProfileField, &'static str)> {
    let mut errors = Vec::new();
    if draft.identity.name.trim().is_empty() {
        errors.push((ProfileField::ProfileName, PROFILE_NAME_REQUIRED));
    }
    if draft.identity.executable_path.trim().is_empty() {
        errors.push((ProfileField::ExecutablePath, EXECUTABLE_REQUIRED));
    }
    errors
}

/// Non-blocking error shown on `field` while typing. Classic checks the
/// untrimmed `proton_run` Steam App ID only.
pub fn inline_error(draft: &ProfileDraft, field: ProfileField) -> Option<&'static str> {
    match field {
        ProfileField::RuntimeSteamAppId
            if draft.runtime.launch_method == LaunchMethod::ProtonRun
                && !is_valid_steam_app_id(&draft.runtime.runtime_steam_app_id) =>
        {
            Some(STEAM_APP_ID_DIGITS)
        }
        _ => None,
    }
}

/// Why a prefix dependency verb cannot be added.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrefixDependencyError {
    /// Not `[a-z0-9][a-z0-9_-]{0,63}`.
    Invalid,
    /// Already declared (holds the trimmed verb).
    Duplicate(String),
}

impl PrefixDependencyError {
    /// Message shown under the input.
    pub fn message(&self) -> String {
        match self {
            Self::Invalid => PREFIX_DEPENDENCY_INVALID.to_owned(),
            Self::Duplicate(verb) => format!("{verb} is already declared."),
        }
    }
}

/// Checks a typed verb against the declared `existing` ones and returns the
/// trimmed verb to add.
pub fn check_prefix_dependency(
    typed: &str,
    existing: &[String],
) -> Result<String, PrefixDependencyError> {
    let verb = typed.trim();
    if !is_valid_prefix_dependency(verb) {
        return Err(PrefixDependencyError::Invalid);
    }
    if existing.iter().any(|entry| entry == verb) {
        return Err(PrefixDependencyError::Duplicate(verb.to_owned()));
    }
    Ok(verb.to_owned())
}

/// `^[a-z0-9][a-z0-9_-]{0,63}$`.
fn is_valid_prefix_dependency(verb: &str) -> bool {
    let bytes = verb.as_bytes();
    let first_ok = bytes
        .first()
        .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit());
    first_ok
        && bytes.len() <= 64
        && bytes[1..]
            .iter()
            .all(|&b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

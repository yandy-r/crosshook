//! The write gate for a profile's `launch.custom_env_vars` (YAN-1581).
//!
//! Every profile write that can change the custom environment runs it before
//! the TOML is written: full saves (editor, autosave, Environment section),
//! rollback, ProtonDB env-suggestion accept, and the community and Lutris
//! imports. An entry is a problem when its key is runtime-reserved
//! ([`is_reserved_env_key`]) or it fails the launch's entry rules (empty key,
//! `=` or NUL in the key, a key that is not a shell identifier, NUL in the
//! value).
//!
//! Existing profiles are preserved: a problem entry the profile already
//! stores, with the same value, is kept and reported as a warning (the launch
//! drops reserved keys with its own warning, YAN-2822). A problem entry the
//! write would add or change is rejected, and nothing is written.

use std::collections::BTreeMap;
use std::fmt;

use crate::launch::request::{check_custom_env_entry, ValidationError};
use crate::protondb::is_reserved_env_key;

/// Why one custom environment entry may not be newly written to a profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CustomEnvIssue {
    /// The key (trimmed) is managed by CrossHook's launch runtime.
    ReservedKey(String),
    /// The entry fails the launch's custom environment rules.
    InvalidEntry(ValidationError),
}

impl CustomEnvIssue {
    /// The problem with entry `key=value`, if any.
    pub fn of(key: &str, value: &str) -> Option<Self> {
        if is_reserved_env_key(key) {
            return Some(Self::ReservedKey(key.trim().to_string()));
        }
        check_custom_env_entry(key, value)
            .err()
            .map(Self::InvalidEntry)
    }
}

impl fmt::Display for CustomEnvIssue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ReservedKey(key) => write!(
                f,
                "The environment variable '{}' is reserved for CrossHook's launch runtime and cannot be added to a profile.",
                key.escape_debug()
            ),
            Self::InvalidEntry(error) => f.write_str(&error.message()),
        }
    }
}

impl std::error::Error for CustomEnvIssue {}

/// Checks the custom environment a profile write would store.
///
/// `preserved` is what the profile already holds (empty for a new profile or
/// an import). Returns the problem entries kept because `preserved` holds
/// them with the same value, in key order, for the caller to log.
///
/// # Errors
/// The first problem entry (in key order) that is not preserved unchanged.
pub fn gate_custom_env(
    candidate: &BTreeMap<String, String>,
    preserved: &BTreeMap<String, String>,
) -> Result<Vec<CustomEnvIssue>, CustomEnvIssue> {
    let mut kept = Vec::new();
    for (key, value) in candidate {
        let Some(issue) = CustomEnvIssue::of(key, value) else {
            continue;
        };
        if preserved.get(key) == Some(value) {
            kept.push(issue);
        } else {
            return Err(issue);
        }
    }
    Ok(kept)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect()
    }

    #[test]
    fn valid_entries_pass_without_warnings() {
        let candidate = env(&[("DXVK_HUD", "fps"), ("PROTON_LOG", "1")]);
        assert_eq!(gate_custom_env(&candidate, &BTreeMap::new()), Ok(vec![]));
    }

    #[test]
    fn a_new_reserved_key_is_rejected() {
        for key in ["LD_PRELOAD", "ld_preload", "STEAM_COMPAT_DATA_PATH", "PATH"] {
            let candidate = env(&[(key, "/tmp/x"), ("DXVK_HUD", "fps")]);
            assert_eq!(
                gate_custom_env(&candidate, &BTreeMap::new()),
                Err(CustomEnvIssue::ReservedKey(key.to_string())),
                "{key}"
            );
        }
    }

    #[test]
    fn an_unsafe_new_value_is_rejected() {
        let candidate = env(&[("DXVK_HUD", "fps\0x")]);
        assert_eq!(
            gate_custom_env(&candidate, &BTreeMap::new()),
            Err(CustomEnvIssue::InvalidEntry(
                ValidationError::CustomEnvVarValueContainsNul
            ))
        );
    }

    #[test]
    fn an_invalid_new_key_is_rejected() {
        let candidate = env(&[("MY-VAR", "1")]);
        assert_eq!(
            gate_custom_env(&candidate, &BTreeMap::new()),
            Err(CustomEnvIssue::InvalidEntry(
                ValidationError::CustomEnvVarKeyInvalidName("MY-VAR".to_string())
            ))
        );
    }

    #[test]
    fn stored_problem_entries_are_kept_as_warnings() {
        let stored = env(&[("LD_PRELOAD", "/lib/x.so"), ("BAD", "a\0b")]);
        let candidate = env(&[
            ("LD_PRELOAD", "/lib/x.so"),
            ("BAD", "a\0b"),
            ("DXVK_HUD", "fps"),
        ]);
        assert_eq!(
            gate_custom_env(&candidate, &stored),
            Ok(vec![
                CustomEnvIssue::InvalidEntry(ValidationError::CustomEnvVarValueContainsNul),
                CustomEnvIssue::ReservedKey("LD_PRELOAD".to_string()),
            ])
        );
    }

    #[test]
    fn changing_a_stored_problem_entry_is_rejected() {
        let stored = env(&[("LD_PRELOAD", "/lib/x.so")]);
        let candidate = env(&[("LD_PRELOAD", "/lib/other.so")]);
        assert_eq!(
            gate_custom_env(&candidate, &stored),
            Err(CustomEnvIssue::ReservedKey("LD_PRELOAD".to_string()))
        );
    }

    #[test]
    fn reserved_key_message_names_the_key_and_the_profile() {
        let message = CustomEnvIssue::ReservedKey("LD_PRELOAD".to_string()).to_string();
        assert!(message.contains("'LD_PRELOAD'"), "{message}");
        assert!(
            message.contains("cannot be added to a profile"),
            "{message}"
        );
    }
}

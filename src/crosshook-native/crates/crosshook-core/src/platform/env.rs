//! Environment-variable indirection for platform code.
//!
//! Defines [`EnvSink`] — a read/write abstraction over the process environment
//! — and [`SystemEnv`], the production implementation backed by
//! `std::env`. Unit tests can supply an in-memory fake instead of touching
//! the real process environment.

use std::ffi::OsString;

/// Indirection for env-var access so unit tests can observe writes and inject
/// reads without mutating the real process environment.
pub(crate) trait EnvSink {
    /// Write an environment variable.
    fn set(&mut self, key: &str, value: &OsString);
    /// Read an environment variable. Returns `None` when the variable is unset.
    fn get(&self, key: &str) -> Option<OsString>;
}

pub(crate) struct SystemEnv;

impl EnvSink for SystemEnv {
    fn set(&mut self, key: &str, value: &OsString) {
        super::trace::env_mutation(key);
        // SAFETY: called by `crosshook_app::bootstrap::pre_runtime` after its
        // single-thread check, before any runtime or UI builder. Unit tests
        // use a mock EnvSink and never mutate the real process environment.
        unsafe { std::env::set_var(key, value) };
    }

    fn get(&self, key: &str) -> Option<OsString> {
        std::env::var_os(key)
    }
}

/// Whether `key` is a POSIX shell identifier: ASCII letters, digits and `_`,
/// not starting with a digit.
///
/// Custom environment variable names must be identifiers: the Flatpak launch
/// hands them to the host through a file that `bash` sources, which cannot
/// assign any other name, and Steam launch options write them into shell
/// text.
pub(crate) fn is_shell_identifier(key: &str) -> bool {
    let mut chars = key.chars();
    chars
        .next()
        .is_some_and(|first| first == '_' || first.is_ascii_alphabetic())
        && chars.all(|c| c == '_' || c.is_ascii_alphanumeric())
}

#[cfg(test)]
mod tests {
    use super::is_shell_identifier;

    #[test]
    fn shell_identifiers_start_with_a_letter_or_underscore() {
        for key in ["DXVK_HUD", "_X", "a1", "PROTON_LOG"] {
            assert!(is_shell_identifier(key), "{key}");
        }
        for key in [
            "", "1ABC", "DXVK-HUD", "FOO.BAR", " FOO", "FOO ", "FÖO", "A=B",
        ] {
            assert!(!is_shell_identifier(key), "{key:?}");
        }
    }
}

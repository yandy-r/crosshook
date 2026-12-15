//! Per-row validation of the Environment table: the reserved keys, the key
//! field's errors, duplicate keys, and which error wins.

use std::collections::{HashMap, HashSet};

use super::{EnvRowId, EnvVarRow};

/// Environment keys the launch runtime owns and a profile cannot override
/// (`RESERVED_ENV_KEYS` in core `protondb/aggregation.rs`).
pub const RESERVED_ENV_KEYS: &[&str] = &[
    "WINEPREFIX",
    "STEAM_COMPAT_DATA_PATH",
    "STEAM_COMPAT_CLIENT_INSTALL_PATH",
    "LD_PRELOAD",
    "LD_LIBRARY_PATH",
    "LD_AUDIT",
    "LD_DEBUG",
    "PATH",
    "HOME",
    "SHELL",
    "NODE_OPTIONS",
    "PYTHONPATH",
];

/// Key prefixes reserved the same way (`BLOCKED_ENV_KEY_PREFIXES` in core).
pub const BLOCKED_ENV_KEY_PREFIXES: &[&str] = &["STEAM_COMPAT_", "LD_"];

/// Whether `c` is whitespace to JavaScript's `String.prototype.trim`, which
/// the checks use: Unicode `White_Space` without U+0085 (NEL), plus U+FEFF
/// (ZWNBSP). Rust's `str::trim` differs on exactly those two.
const fn is_classic_whitespace(c: char) -> bool {
    match c {
        '\u{FEFF}' => true,
        '\u{0085}' => false,
        c => c.is_whitespace(),
    }
}

/// `text` trimmed as JavaScript's `trim()` does (see
/// [`is_classic_whitespace`]). Blank checks, duplicate detection and the
/// reserved-key check use it; keys are still saved as typed.
#[must_use]
pub fn classic_trim(text: &str) -> &str {
    text.trim_matches(is_classic_whitespace)
}

/// Whether `key` names a variable CrossHook's runtime manages: once trimmed
/// and uppercased, it is one of [`RESERVED_ENV_KEYS`] or starts with one of
/// [`BLOCKED_ENV_KEY_PREFIXES`].
///
/// Mirrors `crosshook_core::protondb::is_reserved_env_key` (which this crate
/// cannot call without the `app` feature); a test under that feature checks
/// both agree.
pub fn is_reserved_env_key(key: &str) -> bool {
    let normalized = classic_trim(key).to_uppercase();
    RESERVED_ENV_KEYS.contains(&normalized.as_str())
        || BLOCKED_ENV_KEY_PREFIXES
            .iter()
            .any(|prefix| normalized.starts_with(prefix))
}

/// Why one row of the table is invalid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EnvRowError {
    /// The trimmed key is also the trimmed key of another row.
    DuplicateKey,
    /// The key contains `=`.
    KeyEquals,
    /// The key contains a NUL character.
    KeyNul,
    /// The trimmed key is not a shell identifier ([`is_shell_identifier`]).
    KeyInvalidName,
    /// The key is managed by the runtime ([`is_reserved_env_key`]).
    KeyReserved,
    /// The value contains a NUL character.
    ValueNul,
    /// The row has a value but no variable name.
    EmptyKeyWithValue,
}

impl EnvRowError {
    /// The message shown under the row.
    #[must_use]
    pub const fn message(self) -> &'static str {
        match self {
            Self::DuplicateKey => "This key already exists in the table.",
            Self::KeyEquals => "Use a non-empty key without \"=\" characters.",
            Self::KeyNul => "Key cannot contain NUL characters.",
            Self::KeyInvalidName => {
                "Use letters, digits and underscores, not starting with a digit."
            }
            Self::KeyReserved => {
                "This key is managed by CrossHook runtime and cannot be overridden."
            }
            Self::ValueNul => "Value cannot contain NUL characters.",
            Self::EmptyKeyWithValue => "Enter a variable name for this row.",
        }
    }
}

/// The rows whose trimmed key is the trimmed key of more than one row. Blank
/// keys never count.
pub(super) fn duplicate_row_ids(rows: &[EnvVarRow]) -> HashSet<EnvRowId> {
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for row in rows {
        let trimmed = classic_trim(&row.key);
        if !trimmed.is_empty() {
            *counts.entry(trimmed).or_insert(0) += 1;
        }
    }
    rows.iter()
        .filter(|row| {
            let trimmed = classic_trim(&row.key);
            counts.get(trimmed).is_some_and(|count| *count > 1)
        })
        .map(|row| row.id)
        .collect()
}

/// Whether `key` is a POSIX shell identifier: ASCII letters, digits and `_`,
/// not starting with a digit. Mirrors core's `platform::is_shell_identifier`:
/// the Flatpak launch hands custom variables to the host through a file
/// `bash` sources, which cannot assign any other name.
#[must_use]
pub fn is_shell_identifier(key: &str) -> bool {
    let mut chars = key.chars();
    chars
        .next()
        .is_some_and(|first| first == '_' || first.is_ascii_alphabetic())
        && chars.all(|c| c == '_' || c.is_ascii_alphanumeric())
}

/// The key field's own error: `None` for a blank key, otherwise the first of
/// `=`, NUL, not an identifier, reserved.
fn key_field_error(key: &str) -> Option<EnvRowError> {
    let trimmed = classic_trim(key);
    if trimmed.is_empty() {
        return None;
    }
    if key.contains('=') {
        return Some(EnvRowError::KeyEquals);
    }
    if key.contains('\0') {
        return Some(EnvRowError::KeyNul);
    }
    if !is_shell_identifier(trimmed) {
        return Some(EnvRowError::KeyInvalidName);
    }
    is_reserved_env_key(trimmed).then_some(EnvRowError::KeyReserved)
}

/// Why `row` is invalid, in this order: a duplicate key, then the key field,
/// then a NUL in the value, then a value without a name. A fully blank row
/// is valid.
pub(super) fn row_error(row: &EnvVarRow, duplicates: &HashSet<EnvRowId>) -> Option<EnvRowError> {
    if duplicates.contains(&row.id) {
        return Some(EnvRowError::DuplicateKey);
    }
    if let Some(error) = key_field_error(&row.key) {
        return Some(error);
    }
    if row.value.contains('\0') {
        return Some(EnvRowError::ValueNul);
    }
    (classic_trim(&row.key).is_empty() && !classic_trim(&row.value).is_empty())
        .then_some(EnvRowError::EmptyKeyWithValue)
}

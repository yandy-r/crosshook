//! Canonical custom environment variable keys.
//!
//! A key typed with surrounding whitespace (`"DXVK_ASYNC "`) used to pass
//! validation, which checks the trimmed key, and then reach the launch
//! untrimmed: a native launch set a variable whose name held the space, the
//! Flatpak env file skipped it, and only the Steam launch options trimmed it
//! (YAN-1520). Every map of custom env vars that crosses a boundary (a profile
//! read from disk, a request or profile sent over IPC) is deserialized through
//! [`deserialize_trimmed_env_keys`], so each launch path sees the same keys.

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer};

/// Returns `vars` with every key trimmed.
///
/// When two keys trim to the same name, the key that was already trimmed
/// wins; otherwise the first in key order does. The editors flag such
/// duplicates, so only a hand-edited or imported profile can hold them.
#[must_use]
pub(crate) fn trim_env_keys(vars: BTreeMap<String, String>) -> BTreeMap<String, String> {
    let mut trimmed = BTreeMap::new();
    for (key, value) in vars {
        let name = key.trim();
        if name.len() == key.len() {
            trimmed.insert(key, value);
        } else {
            trimmed.entry(name.to_owned()).or_insert(value);
        }
    }
    trimmed
}

/// Serde `deserialize_with` for custom env var maps: see [`trim_env_keys`].
pub(crate) fn deserialize_trimmed_env_keys<'de, D>(
    deserializer: D,
) -> Result<BTreeMap<String, String>, D::Error>
where
    D: Deserializer<'de>,
{
    BTreeMap::deserialize(deserializer).map(trim_env_keys)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    #[test]
    fn trims_leading_and_trailing_whitespace_from_keys_only() {
        let trimmed = trim_env_keys(vars(&[("DXVK_ASYNC ", " 1 "), ("\tFOO", "bar")]));
        assert_eq!(trimmed, vars(&[("DXVK_ASYNC", " 1 "), ("FOO", "bar")]));
    }

    #[test]
    fn an_already_trimmed_key_wins_over_padded_spellings() {
        let trimmed = trim_env_keys(vars(&[(" KEY", "a"), ("KEY", "exact"), ("KEY ", "b")]));
        assert_eq!(trimmed, vars(&[("KEY", "exact")]));
    }

    #[test]
    fn the_first_padded_key_in_order_wins_without_an_exact_one() {
        let trimmed = trim_env_keys(vars(&[(" KEY", "first"), ("KEY ", "second")]));
        assert_eq!(trimmed, vars(&[("KEY", "first")]));
    }

    #[test]
    fn a_blank_key_trims_to_empty_so_validation_still_rejects_it() {
        assert_eq!(trim_env_keys(vars(&[("  ", "x")])), vars(&[("", "x")]));
    }
}

//! Shared profile-name helpers: slugifying display names into profile names and
//! deriving collision-free names against a set of already-taken ones.
//!
//! Slugs are Unicode-aware: non-ASCII letters are kept and lowercased, so a
//! community profile for "Ünï Game" is now named `ünï-game`. The older
//! community slugger lowercased ASCII only and kept non-ASCII capitals as
//! they were; this behaviour change is accepted.

use std::collections::HashSet;

/// Highest numeric suffix tried for each of the `base-N` and `base-copy-N` series.
const MAX_UNIQUE_NAME_ATTEMPTS: u32 = 1000;

/// Turns a display name into a lowercase, dash-separated profile name.
///
/// Alphanumeric characters are kept and lowercased (Unicode-aware); every run of
/// any other character collapses into a single `-`, and leading/trailing dashes
/// are trimmed. Characters a lowercase mapping adds that are not alphanumeric
/// (for example the combining dot `\u{307}` from `İ`) are dropped. When nothing
/// remains, `fallback` is returned.
pub fn slugify_profile_name(name: &str, fallback: &str) -> String {
    let mut slug = String::with_capacity(name.len());
    let mut last_was_separator = false;

    for ch in name.trim().chars() {
        if ch.is_alphanumeric() {
            slug.extend(ch.to_lowercase().filter(|lower| lower.is_alphanumeric()));
            last_was_separator = false;
        } else if !last_was_separator {
            slug.push('-');
            last_was_separator = true;
        }
    }

    let slug = slug.trim_matches('-');
    if slug.is_empty() {
        fallback.to_string()
    } else {
        slug.to_string()
    }
}

/// Returns a profile name derived from `base` that is not in `taken`.
///
/// Tries `base`, then `base-2` through `base-1000`, then `base-copy`, then
/// `base-copy-2` through `base-copy-1000`, and finally `base-copy-1001`.
pub fn derive_unique_profile_name<'a>(
    base: &str,
    taken: impl IntoIterator<Item = &'a str>,
) -> String {
    let taken: HashSet<&str> = taken.into_iter().collect();

    if !taken.contains(base) {
        return base.to_string();
    }

    for index in 2..=MAX_UNIQUE_NAME_ATTEMPTS {
        let candidate = format!("{base}-{index}");
        if !taken.contains(candidate.as_str()) {
            return candidate;
        }
    }

    let copy = format!("{base}-copy");
    if !taken.contains(copy.as_str()) {
        return copy;
    }

    for index in 2..=MAX_UNIQUE_NAME_ATTEMPTS {
        let candidate = format!("{base}-copy-{index}");
        if !taken.contains(candidate.as_str()) {
            return candidate;
        }
    }

    format!("{base}-copy-{}", MAX_UNIQUE_NAME_ATTEMPTS + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugify_collapses_punctuation_and_lowercases() {
        assert_eq!(
            slugify_profile_name("Elden Ring: Nightreign", "fallback"),
            "elden-ring-nightreign"
        );
    }

    #[test]
    fn slugify_lowercases_unicode_uppercase() {
        assert_eq!(
            slugify_profile_name("  ÉCLAIR Ünï  ", "fallback"),
            "éclair-ünï"
        );
    }

    #[test]
    fn slugify_drops_non_alphanumeric_lowercase_expansions() {
        assert_eq!(slugify_profile_name("İstanbul", "fallback"), "istanbul");
    }

    #[test]
    fn slugify_all_symbols_uses_fallback() {
        assert_eq!(slugify_profile_name("  !!! ---  ", "fallback"), "fallback");
        assert_eq!(slugify_profile_name("", "fallback"), "fallback");
    }

    #[test]
    fn unique_returns_base_when_free() {
        assert_eq!(derive_unique_profile_name("game", ["other"]), "game");
    }

    #[test]
    fn unique_appends_numeric_suffix_when_base_taken() {
        assert_eq!(derive_unique_profile_name("game", ["game"]), "game-2");
        assert_eq!(
            derive_unique_profile_name("game", ["game", "game-2"]),
            "game-3"
        );
    }

    #[test]
    fn unique_falls_back_to_copy_when_numbered_names_exhausted() {
        let mut taken: Vec<String> = vec!["game".to_string()];
        taken.extend((2..=MAX_UNIQUE_NAME_ATTEMPTS).map(|index| format!("game-{index}")));

        assert_eq!(
            derive_unique_profile_name("game", taken.iter().map(String::as_str)),
            "game-copy"
        );
    }
}

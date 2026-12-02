use crate::metadata::CommunityProfileRow;
use crate::protonup::{ProtonUpMatchStatus, ProtonUpSuggestion};
use crate::steam::proton::normalize_alias;
use crate::steam::ProtonInstall;

/// The Proton version the indexed community profiles recommend for `game_name`.
///
/// A pure selection over the rows as given (no ordering is applied): the first
/// row whose `game_name` equals `game_name` once both are trimmed like
/// JavaScript's `trim()` (`trim_like_ecmascript`) and lowercased with
/// Unicode lowercase mapping (JavaScript's `toLowerCase()`, which Classic
/// used; not full Unicode case folding), and whose `proton_version` is
/// non-blank, wins; its trimmed `proton_version` is returned. A blank
/// `game_name`, or no such row, has no recommendation. Advisory only.
pub fn recommended_proton_version_for_game(
    rows: &[CommunityProfileRow],
    game_name: &str,
) -> Option<String> {
    let game = trim_like_ecmascript(game_name).to_lowercase();
    if game.is_empty() {
        return None;
    }
    rows.iter().find_map(|row| {
        if trim_like_ecmascript(row.game_name.as_deref()?).to_lowercase() != game {
            return None;
        }
        let version = trim_like_ecmascript(row.proton_version.as_deref()?);
        (!version.is_empty()).then(|| version.to_string())
    })
}

/// Whether `character` is removed by ECMAScript's `String.prototype.trim`,
/// whose `WhiteSpace` and `LineTerminator` productions are exactly Unicode
/// `White_Space` minus U+0085 (NEL: a control neither production lists) plus
/// U+FEFF (ZWNBSP: listed explicitly although not `White_Space`).
fn is_ecmascript_trim_char(character: char) -> bool {
    (character.is_whitespace() && character != '\u{0085}') || character == '\u{FEFF}'
}

/// `value` without its leading and trailing ECMAScript trim characters, so a
/// Classic frontend and the backend agree on what "trimmed" means.
fn trim_like_ecmascript(value: &str) -> &str {
    value.trim_matches(is_ecmascript_trim_char)
}

/// Compare a community-recommended Proton version against installed runtimes.
///
/// Returns an advisory suggestion — never a launch-blocking decision.
pub fn match_community_version(
    community_version: &str,
    installed: &[ProtonInstall],
) -> ProtonUpSuggestion {
    let trimmed = community_version.trim();

    if trimmed.is_empty() {
        return ProtonUpSuggestion {
            status: ProtonUpMatchStatus::Unknown,
            community_version: None,
            matched_install_name: None,
            recommended_version: None,
        };
    }

    // Exact match: case-insensitive alias comparison.
    let exact_match = installed.iter().find(|install| {
        install
            .aliases
            .iter()
            .any(|alias: &String| alias.eq_ignore_ascii_case(trimmed))
    });

    if let Some(install) = exact_match {
        return ProtonUpSuggestion {
            status: ProtonUpMatchStatus::Matched,
            community_version: Some(trimmed.to_string()),
            matched_install_name: Some(install.name.clone()),
            recommended_version: None,
        };
    }

    // Normalized match: strip non-alphanumeric, lowercase.
    if let Some(normalized_community) = normalize_alias(trimmed) {
        let normalized_match = installed
            .iter()
            .find(|install| install.normalized_aliases.contains(&normalized_community));

        if let Some(install) = normalized_match {
            return ProtonUpSuggestion {
                status: ProtonUpMatchStatus::Matched,
                community_version: Some(trimmed.to_string()),
                matched_install_name: Some(install.name.clone()),
                recommended_version: None,
            };
        }
    }

    // No match found.
    ProtonUpSuggestion {
        status: ProtonUpMatchStatus::Missing,
        community_version: Some(trimmed.to_string()),
        matched_install_name: None,
        recommended_version: Some(trimmed.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use std::path::PathBuf;

    fn test_install(name: &str, aliases: &[&str]) -> ProtonInstall {
        let aliases_vec: Vec<String> = aliases
            .iter()
            .map(std::string::ToString::to_string)
            .collect();
        let normalized = aliases_vec
            .iter()
            .filter_map(|a| normalize_alias(a))
            .collect::<BTreeSet<_>>();
        ProtonInstall {
            name: name.to_string(),
            path: PathBuf::from(format!("/test/{name}/proton")),
            is_official: false,
            aliases: aliases_vec,
            normalized_aliases: normalized,
        }
    }

    /// An indexed community profile row; only the game and Proton names matter.
    fn indexed_row(game_name: Option<&str>, proton_version: Option<&str>) -> CommunityProfileRow {
        CommunityProfileRow {
            id: 0,
            tap_id: String::new(),
            tap_url: String::new(),
            relative_path: String::new(),
            manifest_path: String::new(),
            game_name: game_name.map(str::to_string),
            game_version: None,
            trainer_name: None,
            trainer_version: None,
            proton_version: proton_version.map(str::to_string),
            compatibility_rating: None,
            author: None,
            description: None,
            platform_tags: None,
            trainer_loading_mode: None,
            schema_version: 1,
            created_at: String::new(),
        }
    }

    #[test]
    fn blank_game_name_has_no_recommendation() {
        let rows = vec![indexed_row(Some("Any Game"), Some("GE-Proton9-21"))];
        assert_eq!(recommended_proton_version_for_game(&rows, ""), None);
        assert_eq!(recommended_proton_version_for_game(&rows, "  \t"), None);
        assert_eq!(recommended_proton_version_for_game(&[], "Any Game"), None);
    }

    #[test]
    fn first_matching_row_wins_and_the_version_is_trimmed() {
        let rows = vec![
            indexed_row(Some("Other Game"), Some("GE-Proton8-32")),
            indexed_row(Some("Synthetic Quest"), Some(" GE-Proton9-21 ")),
            indexed_row(Some("Synthetic Quest"), Some("GE-Proton10-1")),
        ];
        assert_eq!(
            recommended_proton_version_for_game(&rows, "Synthetic Quest"),
            Some("GE-Proton9-21".to_string())
        );
    }

    #[test]
    fn rows_with_null_or_blank_fields_are_skipped() {
        let rows = vec![
            indexed_row(None, Some("GE-Proton9-21")),
            indexed_row(Some("  "), Some("GE-Proton9-21")),
            indexed_row(Some("Synthetic Quest"), None),
            indexed_row(Some("Synthetic Quest"), Some("   ")),
            indexed_row(Some("Synthetic Quest"), Some("GE-Proton9-21")),
        ];
        assert_eq!(
            recommended_proton_version_for_game(&rows, "Synthetic Quest"),
            Some("GE-Proton9-21".to_string())
        );
        let only_blank = vec![
            indexed_row(Some("Synthetic Quest"), None),
            indexed_row(Some("Synthetic Quest"), Some("")),
        ];
        assert_eq!(
            recommended_proton_version_for_game(&only_blank, "Synthetic Quest"),
            None
        );
    }

    #[test]
    fn game_name_matches_trimmed_and_case_insensitively() {
        let rows = vec![indexed_row(
            Some("  Synthetic Quest  "),
            Some("GE-Proton9-21"),
        )];
        for query in [
            "Synthetic Quest",
            "synthetic quest",
            "SYNTHETIC QUEST",
            " Synthetic Quest ",
        ] {
            assert_eq!(
                recommended_proton_version_for_game(&rows, query),
                Some("GE-Proton9-21".to_string()),
                "query {query:?} must match"
            );
        }
        assert_eq!(
            recommended_proton_version_for_game(&rows, "Synthetic"),
            None,
            "an exact match is required"
        );
    }

    #[test]
    fn non_ascii_game_names_fold_case_and_trim_unicode_whitespace() {
        // U+00A0 (no-break space) is trimmed and É (U+00C9) lowercases to é
        // (U+00E9) on both sides, exactly like Classic's trim().toLowerCase();
        // an ASCII-only comparison would not match.
        let rows = vec![indexed_row(
            Some("\u{00a0}ÉLDEN RING\u{00a0}"),
            Some("GE-Proton9-21"),
        )];
        assert_eq!(
            recommended_proton_version_for_game(&rows, "élden ring"),
            Some("GE-Proton9-21".to_string())
        );
        assert_eq!(
            recommended_proton_version_for_game(&rows, " ÉLDEN RING "),
            Some("GE-Proton9-21".to_string())
        );
    }

    /// Every character ECMAScript `trim()` removes: TAB, VT, FF, SP, NBSP,
    /// ZWNBSP, LF, CR, LS, PS and every `Zs` code point.
    const ECMASCRIPT_TRIM_SET: [char; 25] = [
        '\u{0009}', '\u{000B}', '\u{000C}', '\u{0020}', '\u{00A0}', '\u{FEFF}', '\u{000A}',
        '\u{000D}', '\u{2028}', '\u{2029}', '\u{1680}', '\u{2000}', '\u{2001}', '\u{2002}',
        '\u{2003}', '\u{2004}', '\u{2005}', '\u{2006}', '\u{2007}', '\u{2008}', '\u{2009}',
        '\u{200A}', '\u{202F}', '\u{205F}', '\u{3000}',
    ];

    #[test]
    fn trims_exactly_the_ecmascript_set() {
        for character in ECMASCRIPT_TRIM_SET {
            assert_eq!(
                trim_like_ecmascript(&format!("{character} a {character}")),
                "a",
                "U+{:04X} must be trimmed",
                character as u32
            );
        }
        // Neither a `White_Space` control the productions omit (NEL) nor a
        // format character they do not list is trimmed.
        for character in ['\u{0085}', '\u{200B}', '\u{180E}', '\u{2060}'] {
            assert_eq!(
                trim_like_ecmascript(&format!("{character}a{character}")),
                format!("{character}a{character}"),
                "U+{:04X} must be kept",
                character as u32
            );
        }
        assert_eq!(
            trim_like_ecmascript("\u{FEFF}\u{0085} a \u{0085}\u{FEFF}"),
            "\u{0085} a \u{0085}"
        );
    }

    #[test]
    fn zero_width_no_break_space_is_trimmed_like_javascript() {
        let rows = vec![indexed_row(
            Some("\u{FEFF}Synthetic Quest\u{FEFF}"),
            Some("\u{FEFF}GE-Proton9-21\u{FEFF}"),
        )];
        assert_eq!(
            recommended_proton_version_for_game(&rows, "\u{FEFF} synthetic QUEST \u{FEFF}"),
            Some("GE-Proton9-21".to_string())
        );
        // A ZWNBSP-only value is blank: such a version is skipped and such a
        // game name has no recommendation.
        let rows = vec![
            indexed_row(Some("Synthetic Quest"), Some("\u{FEFF}")),
            indexed_row(Some("Synthetic Quest"), Some("GE-Proton9-20")),
        ];
        assert_eq!(
            recommended_proton_version_for_game(&rows, "Synthetic Quest"),
            Some("GE-Proton9-20".to_string())
        );
        assert_eq!(recommended_proton_version_for_game(&rows, "\u{FEFF}"), None);
    }

    #[test]
    fn next_line_is_not_trimmed_like_javascript() {
        // U+0085 is part of the name, so the row and the clean query differ.
        let rows = vec![indexed_row(
            Some("\u{0085}Synthetic Quest"),
            Some("GE-Proton9-21"),
        )];
        assert_eq!(
            recommended_proton_version_for_game(&rows, "Synthetic Quest"),
            None
        );
        let rows = vec![indexed_row(Some("Synthetic Quest"), Some("GE-Proton9-21"))];
        assert_eq!(
            recommended_proton_version_for_game(&rows, "\u{0085}Synthetic Quest"),
            None
        );
        // It is kept on the version, and a U+0085-only value is not blank.
        let rows = vec![indexed_row(
            Some("Synthetic Quest"),
            Some("\u{0085}GE-Proton9-21"),
        )];
        assert_eq!(
            recommended_proton_version_for_game(&rows, "Synthetic Quest"),
            Some("\u{0085}GE-Proton9-21".to_string())
        );
        let rows = vec![indexed_row(Some("\u{0085}"), Some("\u{0085}"))];
        assert_eq!(
            recommended_proton_version_for_game(&rows, "\u{0085}"),
            Some("\u{0085}".to_string())
        );
    }

    #[test]
    fn empty_community_version_returns_unknown() {
        let result = match_community_version("", &[]);
        assert_eq!(result.status, ProtonUpMatchStatus::Unknown);
        assert!(result.community_version.is_none());
        assert!(result.matched_install_name.is_none());
        assert!(result.recommended_version.is_none());
    }

    #[test]
    fn whitespace_only_community_version_returns_unknown() {
        let result = match_community_version("   ", &[]);
        assert_eq!(result.status, ProtonUpMatchStatus::Unknown);
        assert!(result.community_version.is_none());
        assert!(result.matched_install_name.is_none());
        assert!(result.recommended_version.is_none());
    }

    #[test]
    fn exact_alias_match_returns_matched() {
        let installs = vec![test_install(
            "GE-Proton9-4",
            &["GE-Proton9-4", "GE Proton 9-4"],
        )];
        let result = match_community_version("GE-Proton9-4", &installs);
        assert_eq!(result.status, ProtonUpMatchStatus::Matched);
        assert_eq!(result.matched_install_name.as_deref(), Some("GE-Proton9-4"));
        assert_eq!(result.community_version.as_deref(), Some("GE-Proton9-4"));
        assert!(result.recommended_version.is_none());
    }

    #[test]
    fn normalized_match_returns_matched() {
        // "GE-Proton 9-4" normalizes to "geproton94", which matches "GE-Proton9-4"
        let installs = vec![test_install("GE-Proton9-4", &["GE-Proton9-4"])];
        let result = match_community_version("GE-Proton 9-4", &installs);
        assert_eq!(result.status, ProtonUpMatchStatus::Matched);
        assert_eq!(result.matched_install_name.as_deref(), Some("GE-Proton9-4"));
        assert_eq!(result.community_version.as_deref(), Some("GE-Proton 9-4"));
        assert!(result.recommended_version.is_none());
    }

    #[test]
    fn no_match_returns_missing() {
        let installs = vec![test_install("GE-Proton9-4", &["GE-Proton9-4"])];
        let result = match_community_version("Proton Experimental", &installs);
        assert_eq!(result.status, ProtonUpMatchStatus::Missing);
        assert!(result.matched_install_name.is_none());
        assert_eq!(
            result.community_version.as_deref(),
            Some("Proton Experimental")
        );
        assert_eq!(
            result.recommended_version.as_deref(),
            Some("Proton Experimental")
        );
    }

    #[test]
    fn case_insensitive_matching() {
        let installs = vec![test_install("GE-Proton9-4", &["GE-Proton9-4"])];
        let result = match_community_version("ge-proton9-4", &installs);
        assert_eq!(result.status, ProtonUpMatchStatus::Matched);
        assert_eq!(result.matched_install_name.as_deref(), Some("GE-Proton9-4"));
    }

    #[test]
    fn multiple_installs_first_match_wins() {
        // Both installs have aliases that normalize to the same value.
        // The first one in the slice is returned.
        let installs = vec![
            test_install("GE-Proton9-21", &["GE-Proton9-21"]),
            test_install("GE-Proton9-21-Alt", &["GE-Proton9-21"]),
        ];
        // Exact alias match — finds the first install that has "GE-Proton9-21" as an alias.
        let result = match_community_version("GE-Proton9-21", &installs);
        assert_eq!(result.status, ProtonUpMatchStatus::Matched);
        assert_eq!(
            result.matched_install_name.as_deref(),
            Some("GE-Proton9-21")
        );
    }

    #[test]
    fn community_version_with_special_characters_normalizes_correctly() {
        // The parenthetical and space characters are stripped during normalization.
        // "GE-Proton9-21 (beta)" normalizes to "geproton921beta".
        // We install a version whose alias also normalizes to "geproton921beta".
        let installs = vec![test_install(
            "GE-Proton9-21-beta",
            &["GE-Proton9-21-beta", "GEProton921beta"],
        )];
        let result = match_community_version("GE-Proton9-21 (beta)", &installs);
        assert_eq!(result.status, ProtonUpMatchStatus::Matched);
        assert_eq!(
            result.matched_install_name.as_deref(),
            Some("GE-Proton9-21-beta")
        );
    }

    #[test]
    fn numeric_only_version_does_not_match_unrelated_installs() {
        // A bare number like "9" normalizes to "9".
        // It should NOT match "GE-Proton9-21" whose normalized form is "geproton921".
        let installs = vec![test_install("GE-Proton9-21", &["GE-Proton9-21"])];
        let result = match_community_version("9", &installs);
        assert_eq!(result.status, ProtonUpMatchStatus::Missing);
        assert_eq!(result.community_version.as_deref(), Some("9"));
    }

    #[test]
    fn partial_version_does_not_match_longer_version() {
        // "GE-Proton9" normalizes to "geproton9".
        // "GE-Proton9-21" normalizes to "geproton921".
        // They are distinct normalized strings — no match expected.
        // (Normalization strips punctuation but not digits, so "9" != "921".)
        let installs = vec![test_install("GE-Proton9-21", &["GE-Proton9-21"])];
        let result = match_community_version("GE-Proton9", &installs);
        assert_eq!(result.status, ProtonUpMatchStatus::Missing);
        assert_eq!(result.community_version.as_deref(), Some("GE-Proton9"));
        assert_eq!(result.recommended_version.as_deref(), Some("GE-Proton9"));
    }

    #[test]
    fn x86_64_install_dir_matches_its_release_tag() {
        // Discovery adds the bare tag as an alias for `<tag>-x86_64` directories.
        let installs = vec![test_install(
            "GE-Proton11-5-x86_64",
            &["GE-Proton11-5-x86_64", "GE-Proton11-5"],
        )];
        let result = match_community_version("GE-Proton11-5", &installs);
        assert_eq!(result.status, ProtonUpMatchStatus::Matched);
        assert_eq!(
            result.matched_install_name.as_deref(),
            Some("GE-Proton11-5-x86_64")
        );
    }
}

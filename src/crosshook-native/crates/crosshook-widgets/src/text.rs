//! Untrusted text (driver messages, env values, error strings) made safe to
//! show on one line, in a log record or an overlay.
//!
//! Control characters and invisible Unicode (bidi overrides, zero-width and
//! format characters, variation selectors, tag characters, the Hangul fillers,
//! blank-looking and private-use code points) become spaces, runs of whitespace
//! collapse to one space, and the result is bounded in length. Runs of stacked
//! combining marks are cut to [`MAX_COMBINING_RUN`], so one character cannot
//! paint far outside its line. Std only and walked once: reading stops once
//! `max` characters are kept, though a long run of dropped characters is still
//! scanned (without allocating).

/// The most combining marks kept on one base character; the rest are dropped.
pub const MAX_COMBINING_RUN: usize = 2;

/// Flattens `raw` to one line: control characters and invisible Unicode become
/// spaces, whitespace runs collapse to a single space, surrounding whitespace
/// is trimmed, stacked combining marks are capped, and the result is cut to
/// `max` characters (with `…` when cut).
pub fn one_line(raw: &str, max: usize) -> String {
    let mut out = String::new();
    let mut kept = 0usize;
    let mut pending_space = false;
    let mut marks = 0usize;
    for c in raw.chars() {
        if is_unsafe(c) || c.is_whitespace() {
            pending_space = kept > 0;
            marks = 0;
            continue;
        }
        if is_combining_mark(c) {
            // A mark with no base, or past the cap, is dropped.
            if kept == 0 || pending_space || marks >= MAX_COMBINING_RUN {
                continue;
            }
            marks += 1;
        } else {
            marks = 0;
        }
        if pending_space {
            if kept >= max {
                out.push('…');
                return out;
            }
            out.push(' ');
            kept += 1;
            pending_space = false;
        }
        if kept >= max {
            out.push('…');
            return out;
        }
        out.push(c);
        kept += 1;
    }
    out
}

/// Like [`one_line`] but keeps the spacing: control characters and invisible Unicode each
/// become one space and nothing is collapsed or trimmed, so token boundaries (a command's
/// separators) survive. Stacked combining marks are capped and the result is cut to `max`
/// characters (with `…` when cut).
pub fn visible(raw: &str, max: usize) -> String {
    let mut out = String::new();
    let mut kept = 0usize;
    let mut marks = 0usize;
    for c in raw.chars() {
        let c = if is_unsafe(c) { ' ' } else { c };
        if is_combining_mark(c) {
            if kept == 0 || marks >= MAX_COMBINING_RUN {
                continue;
            }
            marks += 1;
        } else {
            marks = 0;
        }
        if kept >= max {
            out.push('…');
            return out;
        }
        out.push(c);
        kept += 1;
    }
    out
}

/// [`one_line`], or `placeholder` when nothing printable is left.
pub fn sanitize(raw: &str, max: usize, placeholder: &str) -> String {
    let flat = one_line(raw, max);
    if flat.is_empty() {
        placeholder.to_owned()
    } else {
        flat
    }
}

/// Catches filesystem paths accidentally passed into user-facing overlay text in debug builds.
pub(crate) fn debug_assert_path_free(text: &str) {
    debug_assert!(
        !text.split(|ch: char| ch.is_whitespace() || matches!(ch, '"' | '\'' | '`' | '(' | '[' | '<' | '='))
            .any(|word| {
                let bytes = word.as_bytes();
                (word.starts_with('/') && word.len() > 1)
                    || word.starts_with("~/")
                    || word.starts_with("./")
                    || word.starts_with("../")
                    || word.starts_with("\\\\")
                    || matches!(bytes, [drive, b':', b'/' | b'\\', ..] if drive.is_ascii_alphabetic())
            }),
        "use path-free wording in alerts and toasts"
    );
}

/// The generic combining-mark blocks (diacritics that stack on any base).
/// Script-specific marks (Devanagari vowel signs and the like) are left alone.
fn is_combining_mark(c: char) -> bool {
    matches!(
        c,
        '\u{0300}'..='\u{036F}'
            | '\u{1AB0}'..='\u{1AFF}'
            | '\u{1DC0}'..='\u{1DFF}'
            | '\u{20D0}'..='\u{20FF}'
            | '\u{FE20}'..='\u{FE2F}'
    )
}

fn is_unsafe(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            // Default-ignorable and format code points.
            '\u{00AD}'
                | '\u{034F}'
                | '\u{0600}'..='\u{0605}'
                | '\u{061C}'
                | '\u{06DD}'
                | '\u{070F}'
                | '\u{08E2}'
                | '\u{115F}'..='\u{1160}'
                | '\u{17B4}'..='\u{17B5}'
                | '\u{180B}'..='\u{180F}'
                | '\u{200B}'..='\u{200F}'
                | '\u{2028}'..='\u{202E}'
                | '\u{2060}'..='\u{206F}'
                | '\u{3164}'
                | '\u{FE00}'..='\u{FE0F}'
                | '\u{FEFF}'
                | '\u{FFA0}'
                | '\u{FFF0}'..='\u{FFFB}'
                | '\u{1BCA0}'..='\u{1BCA3}'
                | '\u{1D173}'..='\u{1D17A}'
                | '\u{E0000}'..='\u{E0FFF}'
                // Blank-looking: Braille blank, object replacement.
                | '\u{2800}'
                | '\u{FFFC}'
                // Private use: spoofable glyphs, meaningless outside one font.
                | '\u{E000}'..='\u{F8FF}'
                | '\u{F0000}'..='\u{FFFFD}'
                | '\u{100000}'..='\u{10FFFD}'
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visible_keeps_spacing_but_drops_invisible_and_control_characters() {
        assert_eq!(visible(" run ", 10), " run ");
        assert_eq!(visible("a\u{202E}b\u{200B}c\nd", 20), "a b c d");
        assert_eq!(visible("abcdef", 3), "abc…");
    }

    #[test]
    fn overlay_copy_catches_local_paths_in_debug_builds() {
        for path in [
            "/home/user/example",
            "~/example",
            "../example",
            "C:\\example",
            "\\\\host\\example",
        ] {
            let rejected = std::panic::catch_unwind(|| {
                debug_assert_path_free(&format!("Could not open `{path}`"));
            });
            assert_eq!(rejected.is_err(), cfg!(debug_assertions), "{path}");
        }
        debug_assert_path_free("Could not open the profile. Check read/write permissions.");
    }

    #[test]
    fn stacked_combining_marks_are_capped() {
        let zalgo = format!("a{}b", "\u{0301}".repeat(500));
        let flat = one_line(&zalgo, 100);
        assert_eq!(flat, format!("a{}b", "\u{0301}".repeat(MAX_COMBINING_RUN)));
        assert_eq!(
            one_line("\u{0301}\u{0301}x", 10),
            "x",
            "a mark with no base is dropped"
        );
        assert_eq!(
            one_line("e\u{0301}", 10),
            "e\u{0301}",
            "a single accent is kept"
        );
    }

    #[test]
    fn blank_looking_and_private_use_characters_become_spaces() {
        for c in [
            '\u{2800}',
            '\u{FFFC}',
            '\u{E000}',
            '\u{F0000}',
            '\u{0600}',
            '\u{17B4}',
            '\u{2065}',
        ] {
            assert_eq!(one_line(&format!("a{c}b"), 10), "a b", "U+{:04X}", c as u32);
        }
    }

    #[test]
    fn default_ignorable_characters_become_spaces() {
        for c in [
            '\u{00AD}',
            '\u{034F}',
            '\u{115F}',
            '\u{1160}',
            '\u{180E}',
            '\u{206A}',
            '\u{FE0F}',
            '\u{FFA0}',
            '\u{FFF9}',
            '\u{E0100}',
        ] {
            assert_eq!(one_line(&format!("a{c}b"), 10), "a b", "U+{:04X}", c as u32);
        }
    }

    #[test]
    fn flattens_controls_and_bidi_overrides_and_bounds_length() {
        assert_eq!(one_line(" gl: no\nsurface\t", 100), "gl: no surface");
        assert_eq!(one_line("a\u{202E}b\u{2066}c", 100), "a b c");
        let long = one_line(&"x".repeat(50), 10);
        assert_eq!(long, format!("{}…", "x".repeat(10)));
        assert_eq!(one_line("short", 10), "short");
    }

    #[test]
    fn each_extended_range_becomes_a_space() {
        for (name, c) in [
            ("arabic letter mark", '\u{061C}'),
            ("line separator", '\u{2028}'),
            ("paragraph separator", '\u{2029}'),
            ("word joiner", '\u{2060}'),
            ("invisible plus", '\u{2064}'),
            ("byte order mark", '\u{FEFF}'),
            ("hangul filler", '\u{3164}'),
            ("tag latin a", '\u{E0041}'),
            ("tag cancel", '\u{E007F}'),
        ] {
            assert_eq!(one_line(&format!("a{c}b"), 100), "a b", "{name}");
        }
    }

    #[test]
    fn whitespace_runs_collapse_to_one_space() {
        assert_eq!(one_line("a  \t\n \u{3164}\u{200B} b", 100), "a b");
        assert_eq!(
            one_line("\u{FEFF}  lead and trail \u{2029}", 100),
            "lead and trail"
        );
    }

    #[test]
    fn length_bound_counts_the_collapsed_text() {
        assert_eq!(one_line("ab    cd", 4), "ab c…");
        assert_eq!(one_line("ab    cd", 5), "ab cd");
        assert_eq!(one_line("abcd   ", 4), "abcd");
        assert_eq!(one_line("abcd   e", 4), "abcd…");
        assert_eq!(one_line("abc", 0), "…");
        assert_eq!(one_line("", 0), "");
    }

    #[test]
    fn one_line_is_idempotent() {
        let raw = " a\u{202E}\u{200B}b \n\n c\u{E0041}d\u{3164} ";
        let once = one_line(raw, 100);
        assert_eq!(one_line(&once, 100), once);
    }

    #[test]
    fn a_one_megabyte_input_is_bounded() {
        let raw = "x \u{200B}\n".repeat(250_000);
        assert!(raw.len() >= 1_000_000);
        let out = one_line(&raw, 64);
        assert_eq!(out.chars().count(), 65);
        assert!(out.ends_with('…'));
    }

    #[test]
    fn sanitize_falls_back_to_the_placeholder_when_nothing_is_left() {
        assert_eq!(sanitize("", 10, "unknown"), "unknown");
        assert_eq!(sanitize(" \n\u{202E}\u{3164} ", 10, "unknown"), "unknown");
        assert_eq!(sanitize(" ok\n", 10, "unknown"), "ok");
        assert_eq!(sanitize("x".repeat(20).as_str(), 5, "unknown"), "xxxxx…");
    }
}

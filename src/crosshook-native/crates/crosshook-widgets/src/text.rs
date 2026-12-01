//! Untrusted text (driver messages, env values, error strings) made safe to
//! show on one line, in a log record or an overlay.
//!
//! Control characters and invisible Unicode (bidi overrides, zero-width and
//! format characters, variation selectors, tag characters, the Hangul fillers)
//! become spaces, runs
//! of whitespace collapse to one space, and the result is bounded in length.
//! Std only; the input is walked once and stops being read once the bound is
//! passed, so a very large input costs no more than its first `max` characters.

/// Flattens `raw` to one line: control characters and invisible Unicode become
/// spaces, whitespace runs collapse to a single space, surrounding whitespace
/// is trimmed, and the result is cut to `max` characters (with `…` when cut).
pub fn one_line(raw: &str, max: usize) -> String {
    let mut out = String::new();
    let mut kept = 0usize;
    let mut pending_space = false;
    for c in raw.chars() {
        if is_unsafe(c) || c.is_whitespace() {
            pending_space = kept > 0;
            continue;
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

/// [`one_line`], or `placeholder` when nothing printable is left.
pub fn sanitize(raw: &str, max: usize, placeholder: &str) -> String {
    let flat = one_line(raw, max);
    if flat.is_empty() {
        placeholder.to_owned()
    } else {
        flat
    }
}

fn is_unsafe(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{00AD}'
                | '\u{034F}'
                | '\u{061C}'
                | '\u{115F}'..='\u{1160}'
                | '\u{180B}'..='\u{180E}'
                | '\u{200B}'..='\u{200F}'
                | '\u{2028}'..='\u{2029}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2060}'..='\u{2064}'
                | '\u{2066}'..='\u{206F}'
                | '\u{3164}'
                | '\u{FE00}'..='\u{FE0F}'
                | '\u{FEFF}'
                | '\u{FFA0}'
                | '\u{FFF9}'..='\u{FFFB}'
                | '\u{E0000}'..='\u{E007F}'
                | '\u{E0100}'..='\u{E01EF}'
        )
}

#[cfg(test)]
mod tests {
    use super::*;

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

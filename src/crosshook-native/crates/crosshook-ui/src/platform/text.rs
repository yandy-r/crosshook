//! Untrusted text (driver messages, env values) made safe for one log line.

/// Flattens `raw` to one line: control characters and Unicode bidi/format
/// overrides become spaces, surrounding whitespace is trimmed, and the result
/// is cut to `max` characters (with `…` when cut).
pub fn one_line(raw: &str, max: usize) -> String {
    let flat: String = raw
        .chars()
        .map(|c| if is_unsafe(c) { ' ' } else { c })
        .collect();
    let flat = flat.trim();
    let mut out: String = flat.chars().take(max).collect();
    if flat.chars().count() > max {
        out.push('…');
    }
    out
}

fn is_unsafe(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flattens_controls_and_bidi_overrides_and_bounds_length() {
        assert_eq!(one_line(" gl: no\nsurface\t", 100), "gl: no surface");
        assert_eq!(one_line("a\u{202E}b\u{2066}c", 100), "a b c");
        let long = one_line(&"x".repeat(50), 10);
        assert_eq!(long, format!("{}…", "x".repeat(10)));
        assert_eq!(one_line("short", 10), "short");
    }
}

//! Characters that untrusted text must not show: the one list the view-models
//! and the widgets sanitizer share, so a fix to it covers both.

/// A character that must never reach a shell or a single-line label: a
/// control character, a line or paragraph separator, or an invisible
/// default-ignorable or format character (zero-width, direction marks and
/// overrides, isolates, the Arabic letter mark, word joiners, variation
/// selectors, tags, the Hangul fillers, the byte-order mark) that can make
/// text read differently from what it is.
///
/// The widgets sanitizer (`crosshook_widgets::text`) flattens these and also
/// the blank-looking and private-use code points on top.
pub fn is_unsafe_display_char(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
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
        )
}

#[cfg(test)]
mod tests {
    use super::is_unsafe_display_char;

    #[test]
    fn flags_control_bidi_and_invisible_format_characters() {
        for c in [
            '\n',
            '\t',
            '\u{7F}',
            '\u{00AD}',
            '\u{061C}',
            '\u{200B}',
            '\u{200E}',
            '\u{2028}',
            '\u{202E}',
            '\u{2066}',
            '\u{3164}',
            '\u{FE0F}',
            '\u{FEFF}',
            '\u{E0001}',
        ] {
            assert!(is_unsafe_display_char(c), "{c:?} should be unsafe");
        }
    }

    #[test]
    fn keeps_visible_text_and_ordinary_spaces() {
        for c in [
            'a', 'Z', '0', ' ', '-', 'é', 'ж', '日', '\u{2800}', '\u{E000}',
        ] {
            assert!(!is_unsafe_display_char(c), "{c:?} should be safe");
        }
    }
}

//! The max-length rule of [`super::MultilineField`], as pure text arithmetic.

/// The text to keep after an edit turned `before` into `after` while at most `max` characters
/// (Unicode scalar values, not bytes) are allowed, and the caret (a byte offset into the kept
/// text) to put after it. `None` when `after` fits.
///
/// Only the edit's inserted text is cut, from its end: typing at the limit adds nothing wherever
/// the caret is, a long paste keeps its first characters, and the text around the edit stays as
/// it was. The caret lands after what was kept of the insertion.
///
/// `caret` is where the caret is in `after` (a byte offset), if known. The editor leaves it at
/// the end of the inserted text, which pins down the edit where a text diff alone is ambiguous
/// (pasting `ab` before `abcd`). A caret that cannot end the edit falls back to the diff.
///
/// Existing text is never cut. When the text around the edit is already over the limit (a value
/// set from outside), an insertion adds nothing, and a deletion is kept as it is (`None`) even
/// though the text is still too long.
pub(super) fn clip_edit(
    before: &str,
    after: &str,
    max: usize,
    caret: Option<usize>,
) -> Option<(String, usize)> {
    let total = after.chars().count();
    if total <= max {
        return None;
    }
    // The edit is the middle of `after` that differs from `before`; prefix and suffix are the
    // unchanged text around it (they never overlap).
    let (prefix, suffix) = caret
        .and_then(|caret| edit_ending_at(before, after, caret))
        .unwrap_or_else(|| {
            let prefix = common_prefix(before, after);
            (prefix, common_suffix(&before[prefix..], &after[prefix..]))
        });
    let inserted = &after[prefix..after.len() - suffix];
    let around = total - inserted.chars().count();
    let room = max.saturating_sub(around);
    let kept_end = inserted
        .char_indices()
        .nth(room)
        .map_or(inserted.len(), |(i, _)| i);
    if kept_end == inserted.len() {
        // Nothing inserted to cut: a deletion from a value that was already over the limit.
        return None;
    }
    let mut text = String::with_capacity(after.len());
    text.push_str(&after[..prefix]);
    text.push_str(&inserted[..kept_end]);
    let caret = text.len();
    text.push_str(&after[after.len() - suffix..]);
    Some((text, caret))
}

/// The `(prefix, suffix)` byte lengths of an edit whose inserted text ends at `caret`, or `None`
/// when `after[caret..]` is not unchanged text from the end of `before`.
fn edit_ending_at(before: &str, after: &str, caret: usize) -> Option<(usize, usize)> {
    let tail = after.get(caret..)?;
    if !before.ends_with(tail) {
        return None;
    }
    let suffix = tail.len();
    let prefix = common_prefix(&before[..before.len() - suffix], &after[..caret]);
    Some((prefix, suffix))
}

/// Byte length of the longest common prefix of `a` and `b`, on a char boundary.
fn common_prefix(a: &str, b: &str) -> usize {
    a.char_indices()
        .zip(b.chars())
        .find(|((_, x), y)| x != y)
        .map_or_else(|| a.len().min(b.len()), |((i, _), _)| i)
}

/// Byte length of the longest common suffix of `a` and `b`, on a char boundary.
fn common_suffix(a: &str, b: &str) -> usize {
    a.chars()
        .rev()
        .zip(b.chars().rev())
        .take_while(|(x, y)| x == y)
        .map(|(x, _)| x.len_utf8())
        .sum()
}

#[cfg(test)]
mod tests {
    use super::clip_edit;

    #[test]
    fn text_within_the_limit_is_kept() {
        assert_eq!(clip_edit("abc", "abcd", 4, None), None);
        assert_eq!(clip_edit("", "", 0, None), None);
    }

    #[test]
    fn typing_at_the_limit_adds_nothing_wherever_the_caret_is() {
        assert_eq!(
            clip_edit("abcd", "abcde", 4, None),
            Some(("abcd".into(), 4))
        );
        assert_eq!(
            clip_edit("abcd", "aXbcd", 4, None),
            Some(("abcd".into(), 1))
        );
        assert_eq!(
            clip_edit("abcd", "Xabcd", 4, None),
            Some(("abcd".into(), 0))
        );
    }

    #[test]
    fn a_long_paste_keeps_its_first_characters() {
        assert_eq!(
            clip_edit("ab", "ab123456", 5, None),
            Some(("ab123".into(), 5))
        );
        assert_eq!(
            clip_edit("ab", "a12345b", 5, None),
            Some(("a123b".into(), 4))
        );
    }

    #[test]
    fn replacing_a_selection_counts_only_what_remains() {
        // "bc" selected and replaced by "XYZ": "a" and "d" kept around it, room
        // for 2 of the 3.
        assert_eq!(
            clip_edit("abcd", "aXYZd", 4, None),
            Some(("aXYd".into(), 3))
        );
    }

    #[test]
    fn limits_count_characters_not_bytes() {
        assert_eq!(clip_edit("éé", "éééé", 3, None), Some(("ééé".into(), 6)));
        assert_eq!(
            clip_edit("", "日本語テキスト", 3, None),
            Some(("日本語".into(), 9))
        );
    }

    #[test]
    fn repeated_characters_around_the_edit_are_handled() {
        assert_eq!(
            clip_edit("aaaa", "aaaaa", 4, None),
            Some(("aaaa".into(), 4))
        );
        assert_eq!(clip_edit("a\n", "a\n\n", 2, None), Some(("a\n".into(), 2)));
    }

    #[test]
    fn an_insertion_into_an_outside_value_over_the_limit_adds_nothing() {
        assert_eq!(
            clip_edit("abcdef", "abcdefg", 4, None),
            Some(("abcdef".into(), 6))
        );
        assert_eq!(
            clip_edit("abcdef", "abXYcdef", 4, None),
            Some(("abcdef".into(), 2))
        );
    }

    #[test]
    fn deleting_from_an_outside_value_over_the_limit_is_always_allowed() {
        assert_eq!(clip_edit("abcdef", "abcde", 4, None), None);
        assert_eq!(clip_edit("abcdef", "bcdef", 4, None), None);
        // Replacing a selection keeps the deletion and drops what does not fit of the
        // insertion: "bcdefg" replaced by "XY", with only "a" and "h" around it.
        assert_eq!(
            clip_edit("abcdefgh", "aXYh", 3, None),
            Some(("aXh".into(), 2))
        );
        assert_eq!(
            clip_edit("abcdefgh", "aXh", 1, None),
            Some(("ah".into(), 1))
        );
    }

    #[test]
    fn the_caret_pins_down_an_ambiguous_paste() {
        // Pasting `ab` before `abcd` with room for one character keeps the first `a` of the
        // paste, not text from the middle.
        assert_eq!(
            clip_edit("abcd", "ababcd", 5, Some(2)),
            Some(("aabcd".into(), 1))
        );
        // A caret that cannot end the edit falls back to the diff.
        assert_eq!(
            clip_edit("abcd", "abcde", 4, Some(1)),
            Some(("abcd".into(), 4))
        );
    }
}

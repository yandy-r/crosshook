//! [`TextSelection`]: the toolkit-free selection model of [`super::SelectableText`].

use std::ops::Range;

/// A selection in one string: an anchor (where it started) and a head (where it was extended
/// to), as UTF-8 byte offsets that always sit on `char` boundaries. Empty when they are equal.
///
/// Every operation takes the text, so a selection made against older text is clamped to the
/// current one instead of slicing out of bounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TextSelection {
    anchor: usize,
    head: usize,
}

/// A keyboard step for [`TextSelection::extend`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// One `char` back (Shift+Left).
    Left,
    /// One `char` forward (Shift+Right).
    Right,
    /// To the start of the text (Shift+Home, Shift+Up on the first line).
    Start,
    /// To the end of the text (Shift+End, Shift+Down on the last line).
    End,
}

impl TextSelection {
    /// A selection from `anchor` to `head` in `text` (either order), clamped to its boundaries.
    pub fn new(anchor: usize, head: usize, text: &str) -> Self {
        Self {
            anchor: floor_boundary(text, anchor),
            head: floor_boundary(text, head),
        }
    }

    /// All of `text`.
    pub fn all(text: &str) -> Self {
        Self {
            anchor: 0,
            head: text.len(),
        }
    }

    /// The anchor offset.
    pub fn anchor(&self) -> usize {
        self.anchor
    }

    /// The head offset (where extension continues from).
    pub fn head(&self) -> usize {
        self.head
    }

    /// The selected byte range, start before end.
    pub fn range(&self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }

    /// Whether nothing is selected.
    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }

    /// Collapses the selection to a caret at `offset` (a plain click).
    pub fn collapse_to(&mut self, offset: usize, text: &str) {
        let offset = floor_boundary(text, offset);
        self.anchor = offset;
        self.head = offset;
    }

    /// Moves the head to `offset`, keeping the anchor (a drag or Shift+click).
    pub fn extend_to(&mut self, offset: usize, text: &str) {
        self.clamp(text);
        self.head = floor_boundary(text, offset);
    }

    /// Moves the head by one keyboard step.
    pub fn extend(&mut self, step: Step, text: &str) {
        self.clamp(text);
        self.head = match step {
            Step::Left => text[..self.head]
                .char_indices()
                .next_back()
                .map_or(0, |(i, _)| i),
            Step::Right => text[self.head..]
                .chars()
                .next()
                .map_or(text.len(), |c| self.head + c.len_utf8()),
            Step::Start => 0,
            Step::End => text.len(),
        };
    }

    /// Pulls both ends onto `text`'s boundaries, e.g. after the text changed.
    pub fn clamp(&mut self, text: &str) {
        self.anchor = floor_boundary(text, self.anchor);
        self.head = floor_boundary(text, self.head);
    }

    /// The selected part of `text` (empty when nothing is selected). Exact: no trimming, line
    /// endings kept as they are.
    pub fn selected<'a>(&self, text: &'a str) -> &'a str {
        let mut clamped = *self;
        clamped.clamp(text);
        &text[clamped.range()]
    }
}

/// The largest `char` boundary of `text` at or below `offset`.
fn floor_boundary(text: &str, offset: usize) -> usize {
    let mut offset = offset.min(text.len());
    while !text.is_char_boundary(offset) {
        offset -= 1;
    }
    offset
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_is_ordered_and_exact_in_either_direction() {
        let text = "Proton 9.0\nwine 8";
        let forward = TextSelection::new(0, 10, text);
        let backward = TextSelection::new(10, 0, text);
        assert_eq!(forward.selected(text), "Proton 9.0");
        assert_eq!(backward.selected(text), "Proton 9.0");
        assert_eq!(TextSelection::new(7, 13, text).selected(text), "9.0\nwi");
    }

    #[test]
    fn select_all_keeps_every_byte_including_trailing_newlines() {
        let text = "line 1\r\nline 2\n\n";
        assert_eq!(TextSelection::all(text).selected(text), text);
    }

    #[test]
    fn steps_move_by_whole_chars() {
        let text = "aé日🎮b";
        let mut selection = TextSelection::default();
        let mut seen = Vec::new();
        for _ in 0..6 {
            selection.extend(Step::Right, text);
            seen.push(selection.selected(text).to_owned());
        }
        assert_eq!(seen, ["a", "aé", "aé日", "aé日🎮", "aé日🎮b", "aé日🎮b"]);
        selection.extend(Step::Left, text);
        selection.extend(Step::Left, text);
        assert_eq!(selection.selected(text), "aé日");
        selection.extend(Step::Start, text);
        assert!(selection.is_empty());
        selection.extend(Step::End, text);
        assert_eq!(selection.selected(text), text);
    }

    #[test]
    fn offsets_inside_a_char_round_down() {
        let text = "日本";
        // 1 and 2 are inside the first three-byte char.
        assert_eq!(TextSelection::new(1, 5, text).selected(text), "日");
    }

    #[test]
    fn a_selection_survives_shorter_text() {
        let mut selection = TextSelection::all("a long line");
        assert_eq!(selection.selected("short"), "short");
        selection.extend(Step::Left, "short");
        assert_eq!(selection.range(), 0..4);
    }

    #[test]
    fn collapse_and_extend_follow_a_drag() {
        let text = "0123456789";
        let mut selection = TextSelection::default();
        selection.collapse_to(6, text);
        assert!(selection.is_empty());
        selection.extend_to(2, text);
        assert_eq!(selection.selected(text), "2345");
        selection.extend_to(99, text);
        assert_eq!(selection.selected(text), "6789");
    }
}

//! [`TypedTexts`]: what the user last typed into the text fields of a record
//! panel (the MangoHud FPS limit, the gamescope numbers and extra arguments).
//!
//! A typed field shows its text, and the field error when the text did not
//! parse, for as long as the draft is still what it was right after the
//! typing. Any other change to the draft (a preset, another field, a load, a
//! rollback) drops back to the record's own text. Runtime-only.

/// One field's typed text and the draft right after it was typed.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Typed<R> {
    text: String,
    error: Option<&'static str>,
    draft: Option<R>,
}

/// The typed text of each field `K` of a record `R`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypedTexts<K, R> {
    entries: Vec<(K, Typed<R>)>,
}

impl<K, R> Default for TypedTexts<K, R> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
        }
    }
}

impl<K: Copy + PartialEq, R: Clone + PartialEq> TypedTexts<K, R> {
    /// The user typed `text` into `field`; `error` when it did not parse, and
    /// `draft` as it is after the edit (unchanged when nothing was saved).
    pub fn typed(&mut self, field: K, text: String, error: Option<&'static str>, draft: Option<R>) {
        let typed = Typed { text, error, draft };
        match self.entries.iter_mut().find(|(key, _)| *key == field) {
            Some((_, slot)) => *slot = typed,
            None => self.entries.push((field, typed)),
        }
    }

    /// `field`'s typed text and error while `draft` is still what it was
    /// after the typing; `None` when the record's own text shows.
    #[must_use]
    pub fn get(&self, field: K, draft: Option<&R>) -> Option<(String, Option<&'static str>)> {
        self.entries
            .iter()
            .find(|(key, _)| *key == field)
            .map(|(_, typed)| typed)
            .filter(|typed| typed.draft.as_ref() == draft)
            .map(|typed| (typed.text.clone(), typed.error))
    }

    /// `field`'s text: the typed one (see [`Self::get`]), else `own()` with no error.
    #[must_use]
    pub fn field(
        &self,
        field: K,
        draft: Option<&R>,
        own: impl FnOnce() -> String,
    ) -> (String, Option<&'static str>) {
        self.get(field, draft).unwrap_or_else(|| (own(), None))
    }

    /// Forgets every typed text (another profile is shown).
    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_text_shows_while_the_draft_is_unchanged() {
        let mut typed: TypedTexts<u8, u32> = TypedTexts::default();
        assert_eq!(typed.get(0, Some(&1)), None);
        typed.typed(0, "01".into(), None, Some(1));
        typed.typed(1, "x".into(), Some("bad"), Some(1));
        assert_eq!(typed.get(0, Some(&1)), Some(("01".into(), None)));
        assert_eq!(typed.get(1, Some(&1)), Some(("x".into(), Some("bad"))));
        // Another change to the draft drops both.
        assert_eq!(typed.get(0, Some(&2)), None);
        assert_eq!(typed.field(1, Some(&2), || "2".into()), ("2".into(), None));
        // Typing again replaces the field's entry.
        typed.typed(0, "2".into(), None, Some(2));
        assert_eq!(typed.get(0, Some(&2)), Some(("2".into(), None)));
        typed.clear();
        assert_eq!(typed.get(0, Some(&2)), None);
    }
}

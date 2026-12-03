//! [`Optimistic`]: the optimistic edit of one autosaved launch section (the
//! Optimizations, MangoHud, Gamescope and Trainer gamescope panels).
//!
//! A control changes the draft on the same frame and the write runs in the
//! background. When that write fails and the draft still shows what it sent,
//! the draft rolls back to the saved record and the failure is kept for the
//! chip ("Failed to save" with the error) and for Retry, which puts the
//! failed record back so it is written again. The next edit drops the
//! failure. Runtime-only: nothing here persists.

use crate::profile::autosave::AutosaveStatus;

/// A write that failed and was rolled back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RolledBack<R> {
    /// The record the write sent; Retry restores it.
    pub record: R,
    /// The sanitized error message.
    pub error: String,
}

/// The saved record, the draft being edited and the last rolled-back write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Optimistic<R> {
    saved: Option<R>,
    draft: Option<R>,
    rolled_back: Option<RolledBack<R>>,
}

impl<R> Default for Optimistic<R> {
    fn default() -> Self {
        Self {
            saved: None,
            draft: None,
            rolled_back: None,
        }
    }
}

impl<R: Clone + PartialEq> Optimistic<R> {
    /// The record as last loaded or committed.
    #[must_use]
    pub fn saved(&self) -> Option<&R> {
        self.saved.as_ref()
    }

    /// The record the controls show.
    #[must_use]
    pub fn draft(&self) -> Option<&R> {
        self.draft.as_ref()
    }

    /// The last rolled-back write, until the next edit or Retry.
    #[must_use]
    pub fn rolled_back(&self) -> Option<&RolledBack<R>> {
        self.rolled_back.as_ref()
    }

    /// Whether the draft differs from the saved record.
    #[must_use]
    pub fn is_edited(&self) -> bool {
        self.draft != self.saved
    }

    /// A load landed. The draft follows it when `adopt` (the first load, a
    /// chosen reload, or a draft with no edits); otherwise the edits stay. A
    /// rolled-back write stays for Retry either way.
    pub fn load(&mut self, saved: R, adopt: bool) {
        if adopt || self.draft.is_none() {
            self.draft = Some(saved.clone());
        }
        self.saved = Some(saved);
    }

    /// The user changed the draft to `next`. Returns whether it changed.
    pub fn edit(&mut self, next: R) -> bool {
        if self.saved.is_none() {
            return false;
        }
        self.rolled_back = None;
        if self.draft.as_ref() == Some(&next) {
            return false;
        }
        self.draft = Some(next);
        true
    }

    /// The write of `written` committed and the file now holds `saved`. The
    /// draft follows the file unless an edit was made meanwhile.
    pub fn commit(&mut self, saved: R, written: &R) {
        if self.draft.as_ref() == Some(written) {
            self.draft = Some(saved.clone());
        }
        self.saved = Some(saved);
    }

    /// The write of `written` failed with `error`. Returns `true` when the
    /// draft rolled back (it still showed `written`); an edit made since
    /// stays and is written next.
    pub fn fail(&mut self, written: R, error: String) -> bool {
        if self.draft.as_ref() != Some(&written) || self.saved.is_none() {
            return false;
        }
        self.draft = self.saved.clone();
        self.rolled_back = Some(RolledBack {
            record: written,
            error,
        });
        true
    }

    /// Retry of a rolled-back write: the failed record becomes the draft
    /// again and is returned, to be written.
    pub fn retry(&mut self) -> Option<R> {
        let rolled_back = self.rolled_back.take()?;
        self.draft = Some(rolled_back.record.clone());
        Some(rolled_back.record)
    }

    /// Drops a rolled-back write without retrying it (another write replaces
    /// the section). Returns `true` when there was one.
    pub fn dismiss_failure(&mut self) -> bool {
        self.rolled_back.take().is_some()
    }

    /// Forgets everything (no profile shown, or another one).
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// The chip status of a rolled-back write, Classic's "Failed to save".
    #[must_use]
    pub fn status(&self) -> Option<AutosaveStatus> {
        self.rolled_back
            .as_ref()
            .map(|failed| AutosaveStatus::error("Failed to save", Some(failed.error.clone())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::autosave::AutosaveTone;

    fn loaded(saved: u8) -> Optimistic<u8> {
        let mut state = Optimistic::default();
        state.load(saved, true);
        state
    }

    #[test]
    fn an_edit_needs_a_load_and_a_change() {
        let mut state = Optimistic::default();
        assert!(!state.edit(1));
        state.load(1, false);
        assert_eq!(state.draft(), Some(&1));
        assert!(!state.edit(1));
        assert!(state.edit(2));
        assert!(state.is_edited());
    }

    #[test]
    fn a_failed_write_rolls_back_and_retry_restores_it() {
        let mut state = loaded(1);
        state.edit(2);
        assert!(state.fail(2, "disk full".into()));
        assert_eq!(state.draft(), Some(&1));
        let status = state.status().expect("error chip");
        assert_eq!(status.tone, AutosaveTone::Error);
        assert_eq!(status.label, "Failed to save");
        assert_eq!(status.detail.as_deref(), Some("disk full"));
        assert_eq!(state.retry(), Some(2));
        assert_eq!(state.draft(), Some(&2));
        assert_eq!(state.status(), None);
    }

    #[test]
    fn a_newer_edit_survives_a_failed_write() {
        let mut state = loaded(1);
        state.edit(2);
        state.edit(3);
        assert!(!state.fail(2, "disk full".into()));
        assert_eq!(state.draft(), Some(&3));
        assert_eq!(state.status(), None);
    }

    #[test]
    fn the_next_edit_drops_the_failure() {
        let mut state = loaded(1);
        state.edit(2);
        state.fail(2, "disk full".into());
        assert!(state.edit(4));
        assert_eq!(state.rolled_back(), None);
    }

    #[test]
    fn a_commit_adopts_the_file_unless_edited_meanwhile() {
        let mut state = loaded(1);
        state.edit(2);
        state.commit(2, &2);
        assert!(!state.is_edited());
        state.edit(3);
        state.edit(4);
        state.commit(3, &3);
        assert_eq!(state.saved(), Some(&3));
        assert_eq!(state.draft(), Some(&4));
    }

    #[test]
    fn a_load_keeps_edits_unless_adopted() {
        let mut state = loaded(1);
        state.edit(2);
        state.load(5, false);
        assert_eq!(state.draft(), Some(&2));
        state.load(6, true);
        assert_eq!(state.draft(), Some(&6));
        state.clear();
        assert_eq!(state.saved(), None);
    }

    #[test]
    fn a_dismissed_failure_is_not_retried() {
        let mut state = loaded(1);
        assert!(state.edit(2));
        assert!(state.fail(2, "boom".to_owned()));
        assert!(state.dismiss_failure());
        assert!(!state.dismiss_failure());
        assert_eq!(state.status(), None);
        assert_eq!(state.retry(), None);
        assert_eq!(state.draft(), Some(&1));
    }
}

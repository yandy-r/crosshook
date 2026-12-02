//! Autosave support for [`ProfileEditor`]: adopting a profile an autosave
//! wrote (`EditorIntent::Persisted`) and the read-only selectors the
//! autosave driver needs (the loaded base and client validation).

use std::fmt::Debug;

use super::fields::{ProfileField, ALL_FIELDS};
use super::intents::{EditorSignal, LoadedProfile};
use super::reduce::{LoadState, Opened, ProfileEditor};
use super::state::ProfileDraft;
use super::validation;
use crate::form::FormModel as _;

impl<B: Clone + Debug + PartialEq> ProfileEditor<B> {
    /// Applies an autosave's result. Ignored unless `name` (or, for a write
    /// that followed a rename made elsewhere, `renamed_from`) is still the
    /// open profile and no load or explicit save is replacing it.
    pub(super) fn persisted(
        &mut self,
        name: &str,
        renamed_from: Option<&str>,
        saved: &ProfileDraft,
        loaded: LoadedProfile<B>,
    ) {
        let current = self.saved_name() == Some(name)
            || (renamed_from.is_some() && self.saved_name() == renamed_from);
        if !current || self.load != LoadState::Ready || self.is_saving() {
            return;
        }
        let before = self.form.value().clone();
        self.opened = Some(Opened {
            name: Some(name.to_owned()),
            base: loaded.base,
        });
        if self.form.value() == saved {
            // Nothing changed since the snapshot: show what the writer
            // normalized, as Classic's post-save reload does.
            self.form.reset(loaded.draft);
        } else {
            // Edits made while the write ran stay dirty against disk
            // (Classic `keepDraftEditedSince`); every other field shows what
            // was written, which may include an outside change the write
            // merged ("Keep my changes").
            let mut merged = loaded.draft.clone();
            for &field in ALL_FIELDS {
                if saved.field_changed(self.form.value(), field) {
                    merged.copy_field(self.form.value(), field);
                }
            }
            self.form.rebase_with(loaded.draft, merged);
        }
        let after = self.form.value();
        if before.media != after.media || before.runtime.art_app_id() != after.runtime.art_app_id()
        {
            self.signal(EditorSignal::ArtChanged);
        }
        // The write may have merged another side's game name or prefix path.
        self.proton_suggestion_edited();
    }

    /// The backend profile the draft applies to; `None` when nothing is open.
    pub fn base(&self) -> Option<&B> {
        self.opened.as_ref().map(|opened| &opened.base)
    }

    /// The draft's blocking client errors (no state change, nothing shown).
    pub fn draft_errors(&self) -> Vec<(ProfileField, &'static str)> {
        validation::blocking_errors(self.draft())
    }
}

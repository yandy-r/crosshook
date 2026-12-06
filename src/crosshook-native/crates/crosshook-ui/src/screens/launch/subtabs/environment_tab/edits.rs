//! The Environment sub-tab's edits: what the controls change and how a
//! change is reported to the autosave.

use super::*;

impl EnvironmentTab {
    /// Whether the draft stands for `record` (Classic's order-independent
    /// signature: rows with a blank key are a work in progress and do not count).
    pub(super) fn stands_for(draft: &EnvironmentDraft, record: &EnvVarRecord) -> bool {
        &draft.to_env_vars() == record
    }

    /// Applies the table's edited rows to the draft. A change in the row
    /// count (an add or a remove) reports the record when it changed; a typed
    /// edit waits for its blur, as Classic does.
    pub(crate) fn rows_changed(&mut self, rows: Vec<KeyValueRow>, cx: &mut Context<Self>) {
        let Some(draft) = self.draft.as_mut() else {
            return;
        };
        let count_changed = rows.len() != draft.rows.len();
        let before = draft.pending_record();
        for intent in diff_intents(&draft.rows, &rows) {
            draft.reduce(intent);
        }
        if count_changed && draft.pending_record() != before {
            self.report(cx);
        }
    }

    /// A key or value input lost focus: a valid, named row reports the record
    /// (Classic's `onAutoSaveBlur`); a draft row or an invalid one does not.
    pub(crate) fn cell_blurred(&mut self, blur: KeyValueBlur, cx: &mut Context<Self>) {
        self.rows_changed(blur.rows, cx);
        let valid = self.draft.as_ref().is_some_and(|draft| {
            draft.rows.get(blur.index).is_some_and(|row| {
                !classic_trim(&row.key).is_empty() && draft.row_error(row.id).is_none()
            })
        });
        if valid {
            self.report(cx);
        }
    }

    /// Whether a valid row edit is still waiting to be reported to autosave.
    pub(in crate::screens::launch::subtabs) fn has_pending_row_write(&self) -> bool {
        self.base.is_some() && self.unreported_record().is_some()
    }

    fn unreported_record(&self) -> Option<EnvVarRecord> {
        self.draft
            .as_ref()?
            .pending_record()
            .filter(|record| self.pending.as_ref() != Some(record))
    }

    /// Reports the draft's record to the autosave, once per change, only
    /// while every row is valid (Classic skips the profile update otherwise).
    pub(super) fn report(&mut self, cx: &mut Context<Self>) {
        let (Some(base), Some(record)) = (&self.base, self.unreported_record()) else {
            return;
        };
        let revision = environment_revision(base, &record);
        self.pending = Some(record);
        self.section_edited(AutosaveSection::Environment, revision, cx);
    }

    pub(super) fn take_write(
        &mut self,
        id: crosshook_view_model::profile::autosave::SaveId,
    ) -> Option<EnvVarRecord> {
        let index = self.writes.iter().position(|write| write.id == id)?;
        Some(self.writes.remove(index).record)
    }

    /// Adopts a committed write's re-read base; a draft edited meanwhile
    /// keeps its rows and stays dirty against the new base.
    pub(super) fn adopt_committed(&mut self, load: EnvironmentLoad, written: Option<EnvVarRecord>) {
        self.base = Some(load.base);
        let record = load.env_vars;
        if let (Some(draft), Some(written)) = (&mut self.draft, written) {
            if Self::stands_for(draft, &written) {
                draft.reseed(&record);
                self.pending = Some(record.clone());
            }
        }
        self.record = Some(record);
    }

    pub(super) fn finish_save(
        &mut self,
        id: crosshook_view_model::profile::autosave::SaveId,
        outcome: EnvironmentSaveOutcome,
        cx: &mut Context<Self>,
    ) {
        let written = self.take_write(id);
        match outcome {
            EnvironmentSaveOutcome::Committed { loaded, revision } => {
                self.section_committed(
                    id,
                    revision,
                    |tab, _| {
                        // A load started before this write would land an older
                        // record. Only a current write cancels it: a stale one
                        // (the tab moved on) must not cancel the new profile's load.
                        tab.load_generation += 1;
                        tab.loading = false;
                        tab.adopt_committed(*loaded, written);
                    },
                    cx,
                );
            }
            EnvironmentSaveOutcome::ChangedOnDisk { revision } => {
                self.section_changed_on_disk(id, revision, cx);
            }
            EnvironmentSaveOutcome::Failed(error) => self.section_failed(id, error, cx),
        }
    }
}

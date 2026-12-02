//! The flow's display selectors: the selection over the preview's rows, the
//! progress bar and the texts Classic's modal and page render.

use super::plural;
use super::{
    LutrisImportModel, LutrisImportProgress, LutrisImportStage as S, LutrisImportSummary,
    LutrisProgressBar, LutrisSelection, EMPTY_LIST_MESSAGE,
};

/// Classic shows a progress bar once this many profiles are imported.
const PROGRESS_BAR_MINIMUM: usize = 3;

impl LutrisImportModel {
    /// How many rows the preview lists, importable or not.
    #[must_use]
    pub fn entry_count(&self) -> usize {
        self.entries().len()
    }

    /// The indices of the importable rows, ascending (the Select All list).
    #[must_use]
    pub fn importable_indices(&self) -> &[usize] {
        &self.importable
    }

    /// The indices of the rows Classic lists as "Not importable", ascending.
    #[must_use]
    pub fn skipped_indices(&self) -> &[usize] {
        &self.skipped
    }

    /// How many rows are importable.
    #[must_use]
    pub fn importable_count(&self) -> usize {
        self.importable.len()
    }

    /// How many rows are selected.
    #[must_use]
    pub fn selected_count(&self) -> usize {
        self.selected.len()
    }

    /// Whether the row at `index` is selected.
    #[must_use]
    pub fn is_selected(&self, index: usize) -> bool {
        self.selected.contains(&index)
    }

    /// Whether the row at `index` can be selected now: it is importable and
    /// the modal shows the selection.
    #[must_use]
    pub fn can_toggle(&self, index: usize) -> bool {
        self.stage == S::Selecting && self.importable.contains(&index)
    }

    /// How much of the importable list is selected (the Select All
    /// checkbox's checked/indeterminate state).
    #[must_use]
    pub fn selection(&self) -> LutrisSelection {
        match self.selected.len() {
            0 => LutrisSelection::None,
            all if all == self.importable.len() => LutrisSelection::All,
            _ => LutrisSelection::Partial,
        }
    }

    /// Whether Import may be pressed: the selection is shown and at least
    /// one row is selected (Classic `selectedCount === 0 || isImporting`).
    #[must_use]
    pub fn can_import(&self) -> bool {
        self.stage == S::Selecting && !self.selected.is_empty()
    }

    /// The Import button's label: `Import 2 Profiles`, or `Importing…`
    /// while an import is in flight.
    #[must_use]
    pub fn import_button_label(&self) -> String {
        if self.stage == S::Importing {
            return "Importing\u{2026}".to_owned();
        }
        format!("Import {}", plural(self.selected.len(), "Profile"))
    }

    /// Classic's line while importing: `Importing 2 profiles…`.
    #[must_use]
    pub fn importing_text(&self) -> String {
        format!(
            "Importing {}\u{2026}",
            plural(self.selected.len(), "profile")
        )
    }

    /// What the progress bar shows while importing: determinate once a
    /// snapshot with a total arrived, otherwise indeterminate for three or
    /// more profiles (Classic) or once any snapshot arrived; hidden the rest
    /// of the time.
    #[must_use]
    pub fn progress_bar(&self) -> LutrisProgressBar {
        if self.stage != S::Importing {
            return LutrisProgressBar::Hidden;
        }
        if let Some(percent) = self
            .progress
            .as_ref()
            .and_then(LutrisImportProgress::percent)
        {
            return LutrisProgressBar::Determinate(percent);
        }
        if self.progress.is_some() || self.selected.len() >= PROGRESS_BAR_MINIMUM {
            LutrisProgressBar::Indeterminate
        } else {
            LutrisProgressBar::Hidden
        }
    }

    /// The title's game count suffix, `(3 games)`, shown on the selection
    /// when the preview has rows.
    #[must_use]
    pub fn title_suffix(&self) -> Option<String> {
        (self.stage == S::Selecting && !self.entries().is_empty())
            .then(|| format!("({})", plural(self.entry_count(), "game")))
    }

    /// The subtitle naming the scanned library: `Source: /home/user/.lutris`.
    #[must_use]
    pub fn source_text(&self) -> Option<String> {
        self.lutris_root().map(|root| format!("Source: {root}"))
    }

    /// Classic's note under the lists when the preview has no rows.
    #[must_use]
    pub fn empty_list_message(&self) -> Option<&'static str> {
        (self.stage == S::Selecting && self.entries().is_empty()).then_some(EMPTY_LIST_MESSAGE)
    }

    /// The results stage's summary once the import reported.
    #[must_use]
    pub fn summary(&self) -> Option<&LutrisImportSummary> {
        self.summary.as_ref()
    }
}

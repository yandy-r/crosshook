//! The dialog's display selectors: the selection over the scanned rows and
//! the texts Classic's `SteamImportModal` renders.

use super::types::{
    SteamImportStage as S, SteamImportSummary, NO_GAMES_FOUND, NO_IMPORTABLE_GAMES, SCANNING_TEXT,
};
use super::{plural, SteamImportModel};

impl SteamImportModel {
    /// How many games can be selected (no profile owns them yet).
    #[must_use]
    pub fn selectable_count(&self) -> usize {
        self.games()
            .iter()
            .filter(|game| game.is_selectable())
            .count()
    }

    /// How many games already have a profile.
    #[must_use]
    pub fn already_imported_count(&self) -> usize {
        self.games().len() - self.selectable_count()
    }

    /// How many games are selected.
    #[must_use]
    pub fn selected_count(&self) -> usize {
        self.selected.len()
    }

    /// The selected App IDs, in scan order.
    #[must_use]
    pub fn selected_ids(&self) -> Vec<String> {
        self.games()
            .iter()
            .filter(|game| self.selected.contains(&game.app_id))
            .map(|game| game.app_id.clone())
            .collect()
    }

    /// Whether the row with `app_id` is selected.
    #[must_use]
    pub fn is_checked(&self, app_id: &str) -> bool {
        self.selected.contains(app_id)
    }

    /// Whether the row with `app_id` can change now: it is a selectable row
    /// and the review is shown.
    #[must_use]
    pub fn can_toggle(&self, app_id: &str) -> bool {
        self.stage == S::Reviewing
            && self
                .games()
                .iter()
                .any(|game| game.app_id == app_id && game.is_selectable())
    }

    /// Whether Select all does something (Classic disables it when all are
    /// selected).
    #[must_use]
    pub fn can_select_all(&self) -> bool {
        self.stage == S::Reviewing && self.selected.len() < self.selectable_count()
    }

    /// Whether Clear all does something.
    #[must_use]
    pub fn can_clear_all(&self) -> bool {
        self.stage == S::Reviewing && !self.selected.is_empty()
    }

    /// Whether Import may be pressed: the review is shown and something is
    /// selected.
    #[must_use]
    pub fn can_import(&self) -> bool {
        self.stage == S::Reviewing && !self.selected.is_empty()
    }

    /// Whether the review (the rows, skipped and diagnostics) is shown: a
    /// scan answered and no import is in flight or done.
    #[must_use]
    pub fn shows_review(&self) -> bool {
        self.stage == S::Reviewing && self.scan.is_some()
    }

    /// The header's counts: `3 games found · 1 already imported`, on the
    /// review when the scan found games.
    #[must_use]
    pub fn counts_text(&self) -> Option<String> {
        if !self.shows_review() || self.games().is_empty() {
            return None;
        }
        let mut text = format!("{} found", plural(self.games().len(), "game"));
        let imported = self.already_imported_count();
        if imported > 0 {
            text.push_str(&format!(" \u{b7} {imported} already imported"));
        }
        Some(text)
    }

    /// The selection line: `2 of 3 selected`.
    #[must_use]
    pub fn selection_text(&self) -> String {
        format!(
            "{} of {} selected",
            self.selected.len(),
            self.selectable_count()
        )
    }

    /// The review's note when there is no row: nothing found at all, or only
    /// skipped apps.
    #[must_use]
    pub fn empty_text(&self) -> Option<&'static str> {
        if !self.shows_review() || !self.games().is_empty() {
            return None;
        }
        Some(if self.skipped().is_empty() {
            NO_GAMES_FOUND
        } else {
            NO_IMPORTABLE_GAMES
        })
    }

    /// The Import button's label: `Import 2 games`, or `Importing…`.
    #[must_use]
    pub fn import_button_label(&self) -> String {
        if self.stage == S::Importing {
            return "Importing\u{2026}".to_owned();
        }
        format!("Import {}", plural(self.selected.len(), "game"))
    }

    /// The line while importing: `Importing 2 games…`.
    #[must_use]
    pub fn importing_text(&self) -> String {
        format!("Importing {}\u{2026}", plural(self.selected.len(), "game"))
    }

    /// The skipped disclosure's label: `Skipped (2)`.
    #[must_use]
    pub fn skipped_label(&self) -> String {
        format!("Skipped ({})", self.skipped().len())
    }

    /// The game name for `app_id`, or the App ID when the scan has no row.
    fn game_label(&self, app_id: &str) -> String {
        self.games()
            .iter()
            .find(|game| game.app_id == app_id)
            .map_or_else(|| app_id.to_owned(), |game| game.name.clone())
    }

    /// The results stage's summary, once the import answered.
    #[must_use]
    pub fn summary(&self) -> Option<SteamImportSummary> {
        let result = self.result.as_ref()?;
        let created = result.imported.len();
        Some(SteamImportSummary {
            line: format!(
                "Created {created} {}, skipped {}, failed {}.",
                if created == 1 { "profile" } else { "profiles" },
                result.skipped,
                result.failed.len()
            ),
            imported: result
                .imported
                .iter()
                .map(|entry| (self.game_label(&entry.app_id), entry.profile_name.clone()))
                .collect(),
            failed: result
                .failed
                .iter()
                .map(|failure| (self.game_label(&failure.app_id), failure.error.clone()))
                .collect(),
        })
    }

    /// The status a screen reader hears for the current stage (Classic's
    /// `role="status"` line): the scan line, the empty note or the selection
    /// count on the review, the import line, then the summary. `None` while
    /// closed and after a failed scan; the error itself is [`Self::error`]
    /// (Classic's `role="alert"`). The screen speaks each when it changes.
    #[must_use]
    pub fn announcement(&self) -> Option<String> {
        match self.stage {
            S::Idle => None,
            S::Scanning => Some(SCANNING_TEXT.to_owned()),
            S::Reviewing => self
                .empty_text()
                .map(str::to_owned)
                .or_else(|| self.shows_review().then(|| self.selection_text())),
            S::Importing => Some(self.importing_text()),
            S::Results => self.summary().map(|summary| summary.line),
        }
    }

    /// What a screen reader hears at once (Classic's `role="alert"`): the
    /// scan or import error, or each game whose profile could not be
    /// written, as `game: error.` lines (one period, also when the error
    /// already ends with one). `None` when nothing failed.
    #[must_use]
    pub fn alert(&self) -> Option<String> {
        if let Some(error) = self.error() {
            return Some(error.to_owned());
        }
        let failed = self.summary()?.failed;
        (!failed.is_empty()).then(|| {
            failed
                .iter()
                .map(|(game, error)| format!("{game}: {}.", error.trim_end_matches('.')))
                .collect::<Vec<_>>()
                .join(" ")
        })
    }
}

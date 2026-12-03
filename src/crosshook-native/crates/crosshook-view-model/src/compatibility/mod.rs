//! The Compatibility hub: its tabs and the Trainer reports tab's state, independent of the UI
//! toolkit (Classic `CompatibilityPage` and `CompatibilityViewer`).
//!
//! Everything here is runtime-only. The reports come from the subscribed tap workspaces; the
//! three filters narrow them. Typing never filters on the spot: a filter change stores the text,
//! bumps a generation and returns [`Effect::Filter`], the UI runs [`SearchIndex::filter`] off the
//! UI thread and answers with [`Intent::Filtered`], which is dropped when a newer change has
//! happened since (Classic's `useDeferredValue`).

mod select;

use std::sync::Arc;

use crate::{ServiceError, ViewModel};

pub use select::{select_preview, Options, SearchIndex};

/// A tab of the hub. Both keep their state while the other one shows.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Tab {
    /// Community trainer reports.
    #[default]
    Trainer,
    /// Installable Proton releases.
    Proton,
}

impl Tab {
    /// The tabs in strip order.
    pub const ALL: [Tab; 2] = [Tab::Trainer, Tab::Proton];

    /// The tab's label.
    pub fn label(self) -> &'static str {
        match self {
            Tab::Trainer => "Trainer",
            Tab::Proton => "Proton",
        }
    }
}

/// A report's compatibility rating.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Rating {
    /// Nobody rated it.
    #[default]
    Unknown,
    /// It does not work.
    Broken,
    /// It works in part.
    Partial,
    /// It works.
    Working,
    /// It works flawlessly.
    Platinum,
}

impl Rating {
    /// The badge text.
    pub fn label(self) -> &'static str {
        match self {
            Rating::Unknown => "Unknown",
            Rating::Broken => "Broken",
            Rating::Partial => "Partial",
            Rating::Working => "Working",
            Rating::Platinum => "Platinum",
        }
    }
}

/// One community trainer report: a manifest of a subscribed tap. Optional fields are `None` when
/// the manifest left them empty, as Classic skips them.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Report {
    /// `"{tap_url}::{relative_path}"`.
    pub id: String,
    /// The tap the manifest came from.
    pub tap_url: String,
    /// The manifest's path inside the tap.
    pub relative_path: String,
    /// The game.
    pub game: String,
    /// The trainer.
    pub trainer: String,
    /// The trainer's version.
    pub trainer_version: Option<String>,
    /// How well it works.
    pub rating: Rating,
    /// Platforms it was reported on.
    pub platform_tags: Vec<String>,
    /// The game's version.
    pub game_version: Option<String>,
    /// The Proton version it was reported on.
    pub proton_version: Option<String>,
    /// Who reported it.
    pub author: Option<String>,
    /// Free text.
    pub description: Option<String>,
}

impl Report {
    /// The card's muted source line: Classic previews the tap and the manifest path as
    /// "{tap} +1".
    pub fn source_line(&self) -> String {
        select_preview(&[&self.tap_url, &self.relative_path])
    }

    /// The trainer line: the name, then " • {version}" when it has one.
    pub fn trainer_line(&self) -> String {
        match &self.trainer_version {
            Some(version) => format!("{} • {version}", self.trainer),
            None => self.trainer.clone(),
        }
    }
}

/// The three filter fields' text, as typed.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Query {
    /// Game filter.
    pub game: String,
    /// Trainer filter.
    pub trainer: String,
    /// Platform filter.
    pub platform: String,
}

impl Query {
    /// Whether every field is blank, so every report matches.
    pub fn is_blank(&self) -> bool {
        [&self.game, &self.trainer, &self.platform]
            .iter()
            .all(|field| field.trim().is_empty())
    }
}

/// What the Results section shows, in Classic's precedence.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Results<'a> {
    /// The reports are being read.
    Loading,
    /// Reading them failed; the message is already user-safe.
    Failed(&'a str),
    /// No report matches (or there are none).
    Empty,
    /// Cards, for the reports of [`CompatibilityViewModel::visible`].
    Cards,
}

/// The view's input or the bridge's result.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Intent {
    /// Read the reports (route entry).
    Load,
    /// The reports were read, or reading them failed.
    Loaded(Result<Vec<Report>, ServiceError>),
    /// Show a tab.
    SelectTab(Tab),
    /// The game filter's text changed.
    SetGame(String),
    /// The trainer filter's text changed.
    SetTrainer(String),
    /// The platform filter's text changed.
    SetPlatform(String),
    /// A background filter finished.
    Filtered {
        /// The generation it was started for.
        generation: u64,
        /// The positions of the matching reports.
        indices: Vec<usize>,
    },
    /// App events were missed: read the reports again.
    Resync,
}

/// What the bridge or the UI must run for the view-model.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Effect {
    /// Read the reports from the subscribed taps.
    FetchReports,
    /// Filter [`CompatibilityViewModel::search_index`] by `query` off the UI thread and answer
    /// with [`Intent::Filtered`] carrying `generation`.
    Filter {
        /// The generation to answer with.
        generation: u64,
        /// The text to match.
        query: Query,
    },
}

/// The Compatibility hub's state.
#[derive(Default)]
pub struct CompatibilityViewModel {
    tab: Tab,
    query: Query,
    reports: Arc<Vec<Report>>,
    index: Arc<SearchIndex>,
    options: Arc<Options>,
    visible: Arc<Vec<usize>>,
    error: Option<ServiceError>,
    /// A read is in flight.
    loading: bool,
    /// A read was asked for while one was in flight: read again when it ends.
    stale: bool,
    generation: u64,
}

impl CompatibilityViewModel {
    /// The tab showing.
    pub fn tab(&self) -> Tab {
        self.tab
    }

    /// The filter text.
    pub fn query(&self) -> &Query {
        &self.query
    }

    /// Every report read.
    pub fn reports(&self) -> &Arc<Vec<Report>> {
        &self.reports
    }

    /// The positions in [`Self::reports`] of the reports that pass the filter as last applied.
    pub fn visible(&self) -> &Arc<Vec<usize>> {
        &self.visible
    }

    /// The snapshot a filter pass reads, for [`Effect::Filter`].
    pub fn search_index(&self) -> Arc<SearchIndex> {
        self.index.clone()
    }

    /// The suggestions of the filter fields.
    pub fn options(&self) -> &Arc<Options> {
        &self.options
    }

    /// Whether the reports are being read.
    pub fn loading(&self) -> bool {
        self.loading
    }

    /// What the Results section shows.
    pub fn results(&self) -> Results<'_> {
        if self.loading {
            Results::Loading
        } else if let Some(error) = &self.error {
            Results::Failed(&error.message)
        } else if self.visible.is_empty() {
            Results::Empty
        } else {
            Results::Cards
        }
    }

    /// The header pill: what the Trainer tab has.
    pub fn trainer_status(&self) -> String {
        let count = self.reports.len();
        if self.loading {
            "Syncing trainer reports".to_owned()
        } else if self.error.is_some() {
            "Trainer data has inline errors".to_owned()
        } else if count > 0 {
            format!(
                "{count} trainer report{} indexed",
                if count == 1 { "" } else { "s" }
            )
        } else {
            "No trainer reports indexed yet".to_owned()
        }
    }

    /// "{shown} of {all} entries".
    pub fn count_line(&self) -> String {
        format!("{} of {} entries", self.visible.len(), self.reports.len())
    }

    fn fetch(&mut self) -> Vec<Effect> {
        self.error = None;
        if self.loading {
            self.stale = true;
            return Vec::new();
        }
        self.loading = true;
        vec![Effect::FetchReports]
    }

    fn loaded(&mut self, result: Result<Vec<Report>, ServiceError>) -> Vec<Effect> {
        if !self.loading {
            return Vec::new();
        }
        if std::mem::take(&mut self.stale) {
            // The result predates the request that came after it.
            return vec![Effect::FetchReports];
        }
        self.loading = false;
        match result {
            Ok(reports) => {
                self.index = Arc::new(SearchIndex::new(&reports));
                self.options = Arc::new(Options::of(&reports));
                self.reports = Arc::new(reports);
                self.error = None;
                // Until the pass for the new reports answers, keep what still exists.
                let count = self.reports.len();
                Arc::make_mut(&mut self.visible).retain(|index| *index < count);
                self.refilter()
            }
            Err(error) => {
                self.error = Some(error);
                Vec::new()
            }
        }
    }

    /// Starts a new filter pass, dropping any in flight. A blank query needs no pass.
    fn refilter(&mut self) -> Vec<Effect> {
        self.generation += 1;
        if self.query.is_blank() {
            self.visible = Arc::new((0..self.reports.len()).collect());
            return Vec::new();
        }
        vec![Effect::Filter {
            generation: self.generation,
            query: self.query.clone(),
        }]
    }

    fn edit(&mut self, field: impl FnOnce(&mut Query) -> &mut String, text: String) -> Vec<Effect> {
        let slot = field(&mut self.query);
        if *slot == text {
            return Vec::new();
        }
        *slot = text;
        self.refilter()
    }
}

impl ViewModel for CompatibilityViewModel {
    type Intent = Intent;
    type Effect = Effect;

    fn reduce(&mut self, intent: Intent) -> Vec<Effect> {
        match intent {
            Intent::Load | Intent::Resync => self.fetch(),
            Intent::Loaded(result) => self.loaded(result),
            Intent::SelectTab(tab) => {
                self.tab = tab;
                Vec::new()
            }
            Intent::SetGame(text) => self.edit(|query| &mut query.game, text),
            Intent::SetTrainer(text) => self.edit(|query| &mut query.trainer, text),
            Intent::SetPlatform(text) => self.edit(|query| &mut query.platform, text),
            Intent::Filtered {
                generation,
                indices,
            } => {
                if generation == self.generation {
                    self.visible = Arc::new(indices);
                }
                Vec::new()
            }
        }
    }
}

#[cfg(test)]
mod tests;

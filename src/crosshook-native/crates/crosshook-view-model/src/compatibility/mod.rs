//! The Compatibility hub: its tabs and the Trainer reports tab's state, independent of the UI
//! toolkit (Classic `CompatibilityPage` and `CompatibilityViewer`).
//!
//! Everything here is runtime-only. The reports come from the subscribed tap workspaces; the
//! three filters narrow them. Typing never filters on the spot: a filter change stores the text,
//! bumps a generation and returns [`Effect::Filter`], the UI runs [`SearchIndex::filter`] off the
//! UI thread and answers with [`Intent::Filtered`], which is dropped when a newer change has
//! happened since (Classic's `useDeferredValue`).

pub mod proton;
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
        self.normalized().iter().all(String::is_empty)
    }

    /// The fields as the filter reads them (trimmed, lowercased): two queries with the same
    /// normalized fields match the same reports.
    pub fn normalized(&self) -> [String; 3] {
        [&self.game, &self.trainer, &self.platform].map(|field| field.trim().to_lowercase())
    }
}

/// The reports as read, with what a filter pass and the filter fields need, all built once off
/// the UI thread ([`Loaded::new`]) so applying it is a pointer swap.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Loaded {
    reports: Arc<Vec<Report>>,
    index: Arc<SearchIndex>,
    options: Arc<Options>,
}

impl Loaded {
    /// Indexes `reports` and collects their filter suggestions. Linear work: call it on a worker.
    pub fn new(reports: Vec<Report>) -> Self {
        Self {
            index: Arc::new(SearchIndex::new(&reports)),
            options: Arc::new(Options::of(&reports)),
            reports: Arc::new(reports),
        }
    }

    /// The reports, in tap order.
    pub fn reports(&self) -> &Arc<Vec<Report>> {
        &self.reports
    }

    /// The snapshot a filter pass reads.
    pub fn index(&self) -> &Arc<SearchIndex> {
        &self.index
    }

    /// The suggestions of the filter fields.
    pub fn options(&self) -> &Arc<Options> {
        &self.options
    }
}

/// The reports the cards show: the positions that passed the filter, together with the very
/// reports they index, so a reload can never apply old positions to new reports.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Shown {
    reports: Arc<Vec<Report>>,
    indices: Arc<Vec<usize>>,
}

impl Shown {
    /// How many cards there are.
    pub fn len(&self) -> usize {
        self.indices.len()
    }

    /// Whether there are no cards.
    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    /// The report of card `card`.
    pub fn get(&self, card: usize) -> Option<&Report> {
        self.indices.get(card).and_then(|at| self.reports.get(*at))
    }

    /// The positions in the reports this was filtered from, in report order.
    pub fn indices(&self) -> &[usize] {
        &self.indices
    }

    /// How many reports were filtered.
    pub fn total(&self) -> usize {
        self.reports.len()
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
    /// Cards, for the reports of [`CompatibilityViewModel::shown`].
    Cards,
}

/// The view's input or the bridge's result.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Intent {
    /// Read the reports (route entry).
    Load,
    /// The reports were read, or reading them failed.
    Loaded(Result<Loaded, ServiceError>),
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
    /// Filter `index` by `query` off the UI thread and answer with [`Intent::Filtered`] carrying
    /// `generation`.
    Filter {
        /// The generation to answer with.
        generation: u64,
        /// The text to match.
        query: Query,
        /// The snapshot to search: the reports of the last [`Intent::Loaded`].
        index: Arc<SearchIndex>,
    },
}

/// The Compatibility hub's state.
#[derive(Default)]
pub struct CompatibilityViewModel {
    tab: Tab,
    query: Query,
    /// The newest reports read.
    current: Loaded,
    /// What the cards show: the previous pair until a pass over `current` answers.
    shown: Shown,
    /// Bumped whenever `shown` is replaced.
    shown_version: u64,
    /// Bumped whenever `current` is replaced.
    loaded_version: u64,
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

    /// Every report of the newest read.
    pub fn reports(&self) -> &Arc<Vec<Report>> {
        self.current.reports()
    }

    /// The suggestions of the filter fields, for the newest read.
    pub fn options(&self) -> &Arc<Options> {
        self.current.options()
    }

    /// The cards to show.
    pub fn shown(&self) -> &Shown {
        &self.shown
    }

    /// Changes whenever [`Self::shown`] does (a new set of cards, not a repeat of the same one).
    pub fn shown_version(&self) -> u64 {
        self.shown_version
    }

    /// Changes whenever a read replaced the reports.
    pub fn loaded_version(&self) -> u64 {
        self.loaded_version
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
        } else if self.shown.is_empty() {
            Results::Empty
        } else {
            Results::Cards
        }
    }

    /// The header pill: what the Trainer tab has.
    pub fn trainer_status(&self) -> String {
        let count = self.current.reports.len();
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
        format!("{} of {} entries", self.shown.len(), self.shown.total())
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

    fn loaded(&mut self, result: Result<Loaded, ServiceError>) -> Vec<Effect> {
        if !self.loading {
            return Vec::new();
        }
        if std::mem::take(&mut self.stale) {
            // The result predates the request that came after it.
            return vec![Effect::FetchReports];
        }
        self.loading = false;
        match result {
            Ok(loaded) => {
                self.current = loaded;
                self.loaded_version += 1;
                self.error = None;
                self.refilter()
            }
            Err(error) => {
                self.error = Some(error);
                Vec::new()
            }
        }
    }

    /// Starts a new filter pass, dropping any in flight. A blank query needs no pass. Until a
    /// pass answers, the cards keep the previous reports and positions, which stay consistent.
    fn refilter(&mut self) -> Vec<Effect> {
        self.generation += 1;
        if self.query.is_blank() {
            self.show((0..self.current.reports.len()).collect());
            return Vec::new();
        }
        vec![Effect::Filter {
            generation: self.generation,
            query: self.query.clone(),
            index: self.current.index.clone(),
        }]
    }

    /// Shows the reports of `current` at `indices`, unless that is what is shown already.
    fn show(&mut self, indices: Vec<usize>) {
        if Arc::ptr_eq(&self.shown.reports, &self.current.reports) && *self.shown.indices == indices
        {
            return;
        }
        self.shown = Shown {
            reports: self.current.reports.clone(),
            indices: Arc::new(indices),
        };
        self.shown_version += 1;
    }

    fn edit(&mut self, field: impl FnOnce(&mut Query) -> &mut String, text: String) -> Vec<Effect> {
        let before = self.query.normalized();
        let slot = field(&mut self.query);
        if *slot == text {
            return Vec::new();
        }
        *slot = text;
        if self.query.normalized() == before {
            // Same match set: nothing to filter again.
            return Vec::new();
        }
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
                    self.show(indices);
                }
                Vec::new()
            }
        }
    }
}

#[cfg(test)]
mod tests;

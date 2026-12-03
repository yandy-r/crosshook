//! Search, facets and incremental results for Community Browse.

use std::path::PathBuf;
use std::sync::Arc;

use crate::{ServiceError, ViewModel};

/// Search constraints sent to the local catalog.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Filters {
    /// Text matched by the catalog.
    pub text: String,
    /// Selected compatibility band.
    pub compatibility: Option<String>,
    /// Selected trainer loading mode.
    pub loading_mode: Option<String>,
    /// Selected game title.
    pub game: Option<String>,
    /// Selected repository.
    pub tap: Option<String>,
}

/// An indexed profile or trainer guide.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Row {
    /// Workspace identity and relative path, independent of SQLite row IDs.
    pub key: (String, String, String),
    /// Name displayed for the game.
    pub title: String,
    /// Optional trainer name.
    pub trainer: Option<String>,
    /// Compatibility band.
    pub compatibility: Option<String>,
    /// Trainer loading mode.
    pub loading_mode: Option<String>,
    /// Path of an indexed profile. The import service must authorize it.
    pub manifest: Option<PathBuf>,
}

/// A facet value and its result count.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Facet {
    /// Filter value.
    pub value: String,
    /// Matching rows if selected.
    pub count: i64,
}

/// Available facet values returned by the catalog.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Facets {
    /// Compatibility bands.
    pub compatibility: Vec<Facet>,
    /// Trainer loading modes.
    pub loading_modes: Vec<Facet>,
    /// Game titles.
    pub games: Vec<Facet>,
    /// Repository addresses.
    pub taps: Vec<Facet>,
}

/// Results and availability for a page.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Page {
    /// Rows in server order.
    pub rows: Vec<Row>,
    /// Filter counts from the current result set.
    pub facets: Facets,
    /// Total rows matching the query.
    pub total: usize,
    /// Offline Mode is active.
    pub offline: bool,
    /// The index is unavailable and the results come from local checkouts.
    pub degraded: bool,
}

/// Request correlated to the filter revision that started it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Request {
    /// Filter and refresh generation.
    pub revision: u64,
    /// Query filters.
    pub filters: Filters,
    /// Number of results to skip.
    pub offset: u32,
}

/// The view's input or the bridge's result.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Intent {
    /// Re-read results after a tap change or explicit refresh.
    Refresh,
    /// Replace search or facet selections.
    Filter(Filters),
    /// Request the next page.
    More,
    /// Apply a completed request when it is current.
    Loaded(Request, Result<Page, ServiceError>),
}

/// Community Browse state.
#[derive(Default)]
pub struct Browse {
    /// Active filters.
    pub filters: Filters,
    /// Loaded rows shared with the virtual list between frames.
    pub rows: Arc<Vec<Row>>,
    /// Available filters.
    pub facets: Facets,
    /// Total matching rows.
    pub total: usize,
    /// Results should be labeled as cached while offline.
    pub offline: bool,
    /// The catalog is serving a filesystem fallback.
    pub degraded: bool,
    /// Error from the last attempted page.
    pub error: Option<ServiceError>,
    revision: u64,
    pending: Option<Request>,
}

impl Browse {
    /// Whether a page is being fetched.
    pub fn loading(&self) -> bool {
        self.pending.is_some()
    }

    fn load(&mut self, offset: u32) -> Vec<Request> {
        let request = Request {
            revision: self.revision,
            filters: self.filters.clone(),
            offset,
        };
        self.error = None;
        self.pending = Some(request.clone());
        vec![request]
    }

    fn refresh(&mut self) -> Vec<Request> {
        self.revision += 1;
        self.rows = Arc::default();
        self.total = 0;
        self.error = None;
        if self.loading() {
            Vec::new()
        } else {
            self.load(0)
        }
    }
}

impl ViewModel for Browse {
    type Intent = Intent;
    type Effect = Request;

    fn reduce(&mut self, intent: Intent) -> Vec<Request> {
        match intent {
            Intent::Refresh => self.refresh(),
            Intent::Filter(filters) if self.filters != filters => {
                self.filters = filters;
                self.refresh()
            }
            Intent::More if !self.loading() && self.rows.len() < self.total => {
                self.load(self.rows.len() as u32)
            }
            Intent::Loaded(request, result) if self.pending.as_ref() == Some(&request) => {
                self.pending = None;
                if request.revision != self.revision {
                    return self.load(0);
                }
                match result {
                    Ok(page) => {
                        self.total = page.total;
                        self.facets = page.facets;
                        self.offline = page.offline;
                        self.degraded = page.degraded;
                        if request.offset == 0 {
                            self.rows = Arc::new(page.rows);
                        } else {
                            Arc::make_mut(&mut self.rows).extend(page.rows);
                        }
                    }
                    Err(error) => self.error = Some(error),
                }
                Vec::new()
            }
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests;

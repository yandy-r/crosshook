//! [`HostToolsModel`]: the page's state machine.
//!
//! Load order (Classic `useHostReadiness`): the persisted snapshot is read
//! first and painted at once. The live probe is the nag board's
//! (`Effect::Probe` asks the shell's board to re-probe, so one
//! `host-readiness` job serves the banners and the page); the page asks for
//! one only when nothing is cached or the cache is stale, at most once per
//! page, and on Refresh. When the probe answers, the page re-reads the
//! snapshot the probe persisted. If nothing was persisted (the metadata
//! store is unavailable) it runs one live probe of its own
//! (`Effect::ProbeLive`) so the page still shows the host.

use std::collections::{BTreeMap, BTreeSet};

use crate::onboarding::HostToolRow;
use crate::{ServiceError, ViewModel};

use super::select::{self, Metrics, ToolGroups};
use super::types::{AvailabilityFilter, CategoryFilter, Filters, HostToolsSnapshot, ToolDetails};

/// Classic's search input `maxLength`.
pub const MAX_QUERY_CHARS: usize = 200;

/// What happened on the page, or what a service answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Intent {
    /// Read the persisted snapshot (page open, navigation back).
    Load,
    /// The snapshot read answered (`None`: nothing persisted).
    Loaded(u64, Result<Option<HostToolsSnapshot>, ServiceError>),
    /// Refresh checks, Retry, Try again.
    Refresh,
    /// Whether the shared readiness probe is running.
    ProbeRunning(bool),
    /// The shared readiness probe answered.
    ProbeAnswered(Result<(), ServiceError>),
    /// The page's own live probe answered.
    LiveLoaded(u64, Result<HostToolsSnapshot, ServiceError>),
    /// Set the Category filter.
    SetCategory(CategoryFilter),
    /// Set the Availability filter.
    SetAvailability(AvailabilityFilter),
    /// Set the search text.
    SetQuery(String),
    /// Clear filters.
    ClearFilters,
    /// Show or hide a card's guidance.
    ToggleGuidance(String),
    /// Show or hide a card's details (probing first when none are known).
    ToggleDetails(String),
    /// A details probe answered.
    DetailsLoaded(String, Result<ToolDetails, ServiceError>),
}

/// A service call the bridge runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Read the persisted snapshot; answer with [`Intent::Loaded`].
    LoadCached(u64),
    /// Run the shared readiness probe; report it with
    /// [`Intent::ProbeRunning`] and [`Intent::ProbeAnswered`].
    Probe,
    /// Probe the host without the snapshot cache; answer with
    /// [`Intent::LiveLoaded`].
    ProbeLive(u64),
    /// Read one tool's version and path; answer with
    /// [`Intent::DetailsLoaded`].
    ProbeDetails(String),
}

/// The Host Tools page state.
#[derive(Debug, Default)]
pub struct HostToolsModel {
    snapshot: Option<HostToolsSnapshot>,
    details: BTreeMap<String, ToolDetails>,
    filters: Filters,
    request: u64,
    loading: bool,
    probing: bool,
    /// The request id of the page's own live probe while it runs.
    live: Option<u64>,
    auto_probed: bool,
    after_probe: bool,
    error: Option<ServiceError>,
    guidance_open: BTreeSet<String>,
    details_open: BTreeSet<String>,
    probing_tools: BTreeSet<String>,
}

impl HostToolsModel {
    /// Reads the persisted snapshot. A new read starts clean: the error it
    /// replaces belonged to the previous attempt (Classic clears it too).
    fn read_cache(&mut self) -> Vec<Effect> {
        self.error = None;
        self.request += 1;
        self.loading = true;
        vec![Effect::LoadCached(self.request)]
    }

    fn probe(&mut self) -> Vec<Effect> {
        self.probing = true;
        self.error = None;
        vec![Effect::Probe]
    }

    fn auto_probe(&mut self) -> Vec<Effect> {
        if self.probing || self.live.is_some() || self.auto_probed {
            return Vec::new();
        }
        self.auto_probed = true;
        self.probe()
    }

    fn cache_answered(
        &mut self,
        result: Result<Option<HostToolsSnapshot>, ServiceError>,
    ) -> Vec<Effect> {
        self.loading = false;
        let after_probe = std::mem::take(&mut self.after_probe);
        match result {
            Ok(Some(snapshot)) => {
                let stale = snapshot.stale;
                self.snapshot = Some(snapshot);
                if stale {
                    return self.auto_probe();
                }
            }
            Ok(None) if after_probe => {
                self.request += 1;
                self.live = Some(self.request);
                return vec![Effect::ProbeLive(self.request)];
            }
            Ok(None) => {
                if self.snapshot.is_none() {
                    return self.auto_probe();
                }
            }
            Err(error) => self.error = Some(error),
        }
        Vec::new()
    }

    /// The snapshot shown, if any.
    #[must_use]
    pub fn snapshot(&self) -> Option<&HostToolsSnapshot> {
        self.snapshot.as_ref()
    }

    /// Every tool row (empty without a snapshot).
    #[must_use]
    pub fn tools(&self) -> &[HostToolRow] {
        self.snapshot
            .as_ref()
            .map_or(&[], |snapshot| &snapshot.tools)
    }

    /// The filters.
    #[must_use]
    pub fn filters(&self) -> &Filters {
        &self.filters
    }

    /// The tools the filters keep, in catalog order.
    #[must_use]
    pub fn filtered(&self) -> Vec<&HostToolRow> {
        select::filter_tools(self.tools(), &self.details, &self.filters)
    }

    /// The filtered tools in their Required and Optional groups.
    #[must_use]
    pub fn groups(&self) -> ToolGroups<'_> {
        ToolGroups::new(&self.filtered())
    }

    /// The hero metrics.
    #[must_use]
    pub fn metrics(&self) -> Metrics {
        let capabilities = self
            .snapshot
            .as_ref()
            .map_or(&[][..], |snapshot| &snapshot.capabilities);
        select::metrics(self.tools(), capabilities)
    }

    /// The last error (refresh, snapshot read or details probe).
    #[must_use]
    pub fn error(&self) -> Option<&ServiceError> {
        self.error.as_ref()
    }

    /// Whether a probe (shared or live) is running.
    #[must_use]
    pub fn is_refreshing(&self) -> bool {
        self.probing || self.live.is_some()
    }

    /// The Refresh button label.
    #[must_use]
    pub fn refresh_label(&self) -> &'static str {
        if self.is_refreshing() {
            "Refreshing\u{2026}"
        } else {
            "Refresh checks"
        }
    }

    /// No snapshot yet and one is on its way: skeletons and "Checking host
    /// tools…" (Classic `initialLoading`).
    #[must_use]
    pub fn initial_loading(&self) -> bool {
        self.snapshot.is_none() && self.error.is_none() && (self.loading || self.is_refreshing())
    }

    /// No snapshot and the last attempt failed (Classic `initialError`).
    #[must_use]
    pub fn initial_error(&self) -> Option<&ServiceError> {
        self.snapshot.as_ref().map_or(self.error.as_ref(), |_| None)
    }

    /// The refresh-failed alert above the hero: an error with a snapshot.
    #[must_use]
    pub fn refresh_error(&self) -> Option<&ServiceError> {
        self.snapshot.as_ref().and(self.error.as_ref())
    }

    /// Classic `filtersDisabled`.
    #[must_use]
    pub fn filters_disabled(&self) -> bool {
        self.is_refreshing() && self.tools().is_empty()
    }

    /// Whether the capabilities panel shows (skeletons or tiles).
    #[must_use]
    pub fn show_capabilities(&self) -> bool {
        self.initial_loading()
            || self
                .snapshot
                .as_ref()
                .is_some_and(|snapshot| !snapshot.capabilities.is_empty())
    }

    /// The toolbar's Last checked value.
    #[must_use]
    pub fn last_checked(&self) -> &str {
        self.snapshot
            .as_ref()
            .map_or("Never", |snapshot| snapshot.last_checked.as_str())
    }

    /// The details read for `tool_id`, if any.
    #[must_use]
    pub fn details(&self, tool_id: &str) -> Option<&ToolDetails> {
        self.details.get(tool_id)
    }

    /// Whether `tool_id`'s guidance is shown.
    #[must_use]
    pub fn guidance_open(&self, tool_id: &str) -> bool {
        self.guidance_open.contains(tool_id)
    }

    /// Whether `tool_id`'s details are shown.
    #[must_use]
    pub fn details_open(&self, tool_id: &str) -> bool {
        self.details_open.contains(tool_id)
    }

    /// Whether `tool_id`'s details probe is running.
    #[must_use]
    pub fn probing_details(&self, tool_id: &str) -> bool {
        self.probing_tools.contains(tool_id)
    }
}

/// Removes `id` when present, else inserts it.
fn toggle(set: &mut BTreeSet<String>, id: String) {
    if !set.remove(&id) {
        set.insert(id);
    }
}

impl ViewModel for HostToolsModel {
    type Intent = Intent;
    type Effect = Effect;

    fn reduce(&mut self, intent: Intent) -> Vec<Effect> {
        match intent {
            Intent::Load => {
                // Each visit re-checks staleness, as each Classic mount does.
                self.auto_probed = false;
                return self.read_cache();
            }
            Intent::Loaded(id, result) if id == self.request && self.loading => {
                return self.cache_answered(result);
            }
            Intent::Refresh if !self.is_refreshing() => return self.probe(),
            Intent::ProbeRunning(running) => self.probing = running,
            Intent::ProbeAnswered(Ok(())) => {
                self.probing = false;
                self.details.clear();
                self.after_probe = true;
                return self.read_cache();
            }
            Intent::ProbeAnswered(Err(error)) => {
                self.probing = false;
                self.error = Some(error);
            }
            Intent::LiveLoaded(id, result) if self.live == Some(id) => {
                self.live = None;
                match result {
                    Ok(snapshot) => {
                        self.details.clear();
                        self.snapshot = Some(snapshot);
                    }
                    Err(error) => self.error = Some(error),
                }
            }
            Intent::SetCategory(category) => self.filters.category = category,
            Intent::SetAvailability(availability) => self.filters.availability = availability,
            Intent::SetQuery(query) => {
                self.filters.query = query.chars().take(MAX_QUERY_CHARS).collect();
            }
            Intent::ClearFilters => self.filters = Filters::default(),
            Intent::ToggleGuidance(tool_id) => toggle(&mut self.guidance_open, tool_id),
            Intent::ToggleDetails(tool_id) => {
                if self.details_open.remove(&tool_id) || self.probing_tools.contains(&tool_id) {
                    return Vec::new();
                }
                if self.details.get(&tool_id).is_some_and(|d| !d.is_empty()) {
                    self.details_open.insert(tool_id);
                } else {
                    self.probing_tools.insert(tool_id.clone());
                    return vec![Effect::ProbeDetails(tool_id)];
                }
            }
            Intent::DetailsLoaded(tool_id, result) if self.probing_tools.remove(&tool_id) => {
                match result {
                    Ok(details) => {
                        self.details.insert(tool_id.clone(), details);
                        self.details_open.insert(tool_id);
                    }
                    // Classic keeps the panel closed and shows the page alert.
                    Err(error) => self.error = Some(error),
                }
            }
            _ => {}
        }
        Vec::new()
    }
}

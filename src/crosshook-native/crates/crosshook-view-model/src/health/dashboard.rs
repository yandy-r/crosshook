//! The Health dashboard's state machine, ported from Classic `useProfileHealth.ts`
//! and `useHealthDashboardState.ts`.
//!
//! First paint uses the cached snapshots and the startup batch. A recheck (all
//! profiles, or one) is a service call whose result comes back as an intent; only the
//! newest batch may apply, so a slow scan never overwrites a newer one. Profile changes
//! run a background batch: at most one runs, and changes during it collapse into one
//! trailing re-run.

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::sync::Arc;

use super::model::{
    CachedSnapshot, Report, StartupHealth, StartupVersionScan, Summary, UNKNOWN_PROFILE,
};
use super::offline::{HashCheck, OfflineReport, TrainerCatalog};
use super::table::{self, Sort, StatusFilter};
use crate::{ServiceError, ServiceErrorKind, ViewModel};

mod favorites;
mod messages;
mod offline_state;
mod trainer_info;

pub use messages::{HealthEffect, HealthIntent};
mod versions;

/// The text of the scan failure alert.
pub const SCAN_FAILED: &str = "Health scan failed. Check app logs for details.";
/// The alert shown when the batch reported a profile it could not identify.
pub const UNKNOWN_PROFILE_ALERT: &str =
    "One or more profiles could not be identified. Check app logs for details.";

/// "Check All Versions" in progress.
#[derive(Clone, Debug, Default)]
struct VersionScan {
    done: usize,
    total: usize,
    queue: VecDeque<String>,
    /// A profile changed while the running check was in flight: its result describes
    /// the old state and is dropped.
    stale: bool,
}

/// Health dashboard state.
#[derive(Clone, Debug, Default)]
pub struct HealthDashboard {
    summary: Option<Summary>,
    cached: Arc<Vec<CachedSnapshot>>,
    /// The metadata store answered `Unavailable`: launch history is missing.
    degraded: bool,
    /// A foreground batch (the user's, or the fallback scan) is running.
    loading: bool,
    error: Option<ServiceError>,
    /// Newest batch started; only its result applies.
    latest_seq: u64,
    /// Bumped by every batch start and profile change: a single re-check started in an
    /// older generation may describe a profile since edited, renamed or deleted.
    epoch: u64,
    /// Some batch result (not the startup one) has applied.
    batch_applied: bool,
    /// The startup batch was applied or replaced by a fallback scan.
    startup_handled: bool,
    /// A background batch is running.
    background: bool,
    /// Another profile change arrived during the background batch.
    trailing: bool,
    /// The user asked for "Re-check All": announce its result.
    announce: bool,
    announcement: Option<String>,
    rechecking: BTreeSet<String>,
    version_scan: Option<VersionScan>,
    /// The startup version scan, once read.
    startup_versions: Option<StartupVersionScan>,
    /// Statuses the last version scan computed. The service does not store them, and
    /// the batch reads the stored snapshot, so they are laid over each batch until a
    /// profile change or game exit (which can record a new snapshot) or the next scan.
    version_statuses: std::collections::HashMap<String, String>,
    /// Offline readiness by profile: the live scan over the cached snapshots.
    offline: Arc<HashMap<String, OfflineReport>>,
    offline_cached: Vec<OfflineReport>,
    offline_live: Option<Vec<OfflineReport>>,
    /// The live offline scan was started (once per page).
    offline_started: bool,
    trainer_catalog: Option<Arc<TrainerCatalog>>,
    trainer_types_requested: bool,
    trainer_catalog_failed: bool,
    /// The last hash verification per profile; `None` while one runs.
    hashes: HashMap<String, Option<Result<HashCheck, ServiceError>>>,
    /// The live favorite names, once read: they override the batch's flags.
    favorites: Option<Arc<BTreeSet<String>>>,
    sort: Sort,
    filter: StatusFilter,
    query: String,
    /// Table rows (sentinel removed), and the indices shown, in display order.
    rows: Arc<Vec<Arc<Report>>>,
    visible: Arc<Vec<usize>>,
}

impl HealthDashboard {
    /// The last applied batch.
    pub fn summary(&self) -> Option<&Summary> {
        self.summary.as_ref()
    }

    /// Cached snapshots from the last scan (empty until loaded or when degraded).
    pub fn cached(&self) -> &Arc<Vec<CachedSnapshot>> {
        &self.cached
    }

    /// Whether the metadata store is unavailable (the page shows a degraded banner).
    pub fn degraded(&self) -> bool {
        self.degraded
    }

    /// Whether a foreground batch is running.
    pub fn loading(&self) -> bool {
        self.loading
    }

    /// The last scan failure, if any.
    pub fn error(&self) -> Option<&ServiceError> {
        self.error.as_ref()
    }

    /// The live-region text after a user "Re-check All".
    pub fn announcement(&self) -> Option<&str> {
        self.announcement.as_deref()
    }

    /// Whether `name` is being re-checked.
    pub fn is_rechecking(&self, name: &str) -> bool {
        self.rechecking.contains(name)
    }

    /// The table sort.
    pub fn sort(&self) -> Sort {
        self.sort
    }

    /// The status filter.
    pub fn filter(&self) -> StatusFilter {
        self.filter
    }

    /// The applied search text.
    pub fn query(&self) -> &str {
        &self.query
    }

    /// The table's rows: every report but the unknown-profile sentinel.
    pub fn rows(&self) -> &Arc<Vec<Arc<Report>>> {
        &self.rows
    }

    /// Indices into [`Self::rows`] that pass the filter and search, sorted.
    pub fn visible(&self) -> &Arc<Vec<usize>> {
        &self.visible
    }

    /// Whether the batch reported a profile it could not identify.
    pub fn has_unknown_profile(&self) -> bool {
        self.summary
            .as_ref()
            .is_some_and(|s| s.profiles.iter().any(|r| r.name == UNKNOWN_PROFILE))
    }

    /// The report shown for `name`, if any.
    pub fn report(&self, name: &str) -> Option<&Report> {
        self.rows
            .iter()
            .find(|report| report.name == name)
            .map(AsRef::as_ref)
    }

    /// Cached snapshots in Classic's cached-table order: status rank descending, then name.
    pub fn cached_rows(&self) -> Vec<CachedSnapshot> {
        let mut rows = self.cached.as_ref().clone();
        rows.sort_by(|a, b| {
            b.status
                .rank()
                .cmp(&a.status.rank())
                .then_with(|| table::locale_cmp(&a.profile_name, &b.profile_name))
        });
        rows
    }

    fn start_batch(&mut self, foreground: bool) -> HealthEffect {
        self.latest_seq += 1;
        self.epoch += 1;
        // A newer batch supersedes any running one: only its result applies.
        self.loading = foreground;
        self.background = !foreground;
        if foreground {
            self.error = None;
        }
        HealthEffect::Batch {
            seq: self.latest_seq,
        }
    }

    /// A quiet batch, or (while one runs) one trailing re-run when it ends: the
    /// running batch may have read the profiles before the change.
    fn background_batch(&mut self) -> Option<HealthEffect> {
        if self.loading || self.background {
            self.trailing = true;
            None
        } else {
            Some(self.start_batch(false))
        }
    }

    fn apply_summary(&mut self, summary: Summary) {
        let favorites = self.favorites.clone();
        self.rows = Arc::new(
            summary
                .profiles
                .iter()
                .filter(|report| report.name != UNKNOWN_PROFILE)
                .map(|report| favorites::overlay(report, favorites.as_deref()))
                .map(|report| self.overlay_version(report))
                .collect(),
        );
        self.summary = Some(summary);
        self.refresh_visible();
    }

    fn refresh_visible(&mut self) {
        self.visible = Arc::new(table::visible(
            &self.rows,
            self.filter,
            &self.query,
            self.sort,
            &self.offline,
        ));
    }

    fn finish_announcement(&mut self) {
        if !std::mem::take(&mut self.announce) {
            return;
        }
        self.announcement = if self.error.is_some() {
            None
        } else {
            Some(match &self.summary {
                Some(s) => format!(
                    "Validation complete. {} broken, {} stale, {} healthy.",
                    s.broken, s.stale, s.healthy
                ),
                None => "Validation complete.".to_owned(),
            })
        };
    }

    fn batch_loaded(
        &mut self,
        seq: u64,
        result: Result<Summary, ServiceError>,
    ) -> Vec<HealthEffect> {
        if seq != self.latest_seq {
            return Vec::new();
        }
        self.background = false;
        self.loading = false;
        let mut effects = Vec::new();
        match result {
            Ok(summary) => {
                self.batch_applied = true;
                self.startup_handled = true;
                self.error = None;
                // Like Classic, the live favorites stay overlaid: the batch read its flags
                // before it scanned, so a toggle during the scan is newer. They are re-read
                // now, so a rename the batch picked up keeps its star.
                if self.favorites.is_some() {
                    effects.push(HealthEffect::LoadFavorites);
                }
                self.apply_summary(summary);
                self.finish_announcement();
            }
            // A cancelled batch (app shutdown) is not a failure; with nothing on screen
            // the page still offers Retry.
            Err(error) if error.kind == ServiceErrorKind::Cancelled => {
                self.announce = false;
                self.announcement = None;
                if self.summary.is_none() {
                    self.error = Some(error);
                }
            }
            Err(error) => {
                self.startup_handled = true;
                self.error = Some(error);
                self.finish_announcement();
            }
        }
        if std::mem::take(&mut self.trailing) {
            effects.push(self.start_batch(false));
        }
        effects
    }

    fn single_loaded(
        &mut self,
        name: String,
        epoch: u64,
        result: Result<Box<Report>, ServiceError>,
    ) {
        self.rechecking.remove(&name);
        if epoch != self.epoch {
            // Superseded by a profile change or a newer batch, which shows fresher data.
            return;
        }
        let report = match result {
            Ok(report) => *report,
            Err(error) => {
                self.error = Some(error);
                return;
            }
        };
        let Some(summary) = self.summary.as_mut() else {
            return;
        };
        let profiles = Arc::make_mut(&mut summary.profiles);
        match profiles.iter_mut().find(|r| r.name == name) {
            Some(slot) => *slot = Arc::new(report),
            None => profiles.push(Arc::new(report)),
        }
        summary.recount();
        let summary = summary.clone();
        self.apply_summary(summary);
    }
}

impl ViewModel for HealthDashboard {
    type Intent = HealthIntent;
    type Effect = HealthEffect;

    fn reduce(&mut self, intent: HealthIntent) -> Vec<HealthEffect> {
        match intent {
            HealthIntent::Mount => {
                if self.summary.is_some() {
                    // A refetch: keep what is shown and refresh it quietly. Statuses of an
                    // earlier Check All Versions may predate an acknowledge or a manual
                    // version (no app event reports those): the batch reads them fresh.
                    self.version_statuses.clear();
                    // A missed readiness-job event is recovered here too: the job state is
                    // read again (the scan still starts at most once).
                    let mut effects = vec![
                        HealthEffect::LoadCached,
                        HealthEffect::LoadOfflineCached,
                        HealthEffect::LoadStartupOffline,
                        HealthEffect::LoadStartupVersionScan,
                    ];
                    effects.extend(self.background_batch());
                    return effects;
                }
                vec![
                    HealthEffect::LoadCached,
                    HealthEffect::LoadStartup,
                    HealthEffect::LoadOfflineCached,
                    HealthEffect::LoadStartupOffline,
                    HealthEffect::LoadStartupVersionScan,
                ]
            }
            HealthIntent::CachedLoaded(Ok(rows)) => {
                self.degraded = false;
                self.cached = Arc::new(rows);
                Vec::new()
            }
            HealthIntent::CachedLoaded(Err(error)) => {
                // Snapshots are advisory; only an unavailable store degrades the page, and
                // then nothing cached is shown beside the banner.
                if error.kind == ServiceErrorKind::Unavailable {
                    self.degraded = true;
                    self.cached = Arc::default();
                }
                Vec::new()
            }
            HealthIntent::StartupLoaded(result) => {
                if self.startup_handled || self.batch_applied || self.loading {
                    return Vec::new();
                }
                match result {
                    Ok(StartupHealth::Pending) => Vec::new(),
                    Ok(StartupHealth::Complete(summary)) => {
                        // The page mounts on its first visit, possibly long after startup:
                        // paint the startup batch, then refresh it quietly.
                        self.startup_handled = true;
                        self.apply_summary(summary);
                        self.background_batch().into_iter().collect()
                    }
                    Ok(StartupHealth::Unavailable) | Err(_) => {
                        self.startup_handled = true;
                        vec![self.start_batch(true)]
                    }
                }
            }
            HealthIntent::StartupFinished => {
                if self.startup_handled || self.batch_applied {
                    Vec::new()
                } else {
                    vec![HealthEffect::LoadStartup]
                }
            }
            HealthIntent::RecheckAll => {
                if self.loading {
                    return Vec::new();
                }
                self.announce = true;
                self.announcement = Some("Checking all profiles...".to_owned());
                vec![self.start_batch(true)]
            }
            HealthIntent::Recheck(name) => {
                if !self.rechecking.insert(name.clone()) {
                    return Vec::new();
                }
                self.error = None;
                vec![HealthEffect::Single {
                    name,
                    epoch: self.epoch,
                }]
            }
            HealthIntent::ProfilesChanged => {
                self.epoch += 1;
                self.version_statuses.clear();
                if let Some(scan) = self.version_scan.as_mut() {
                    scan.stale = true;
                }
                self.background_batch().into_iter().collect()
            }
            HealthIntent::BatchLoaded { seq, result } => self.batch_loaded(seq, result),
            HealthIntent::SingleLoaded {
                name,
                epoch,
                result,
            } => {
                self.single_loaded(name, epoch, result);
                Vec::new()
            }
            HealthIntent::SortBy(field) => {
                self.sort = self.sort.toggled(field);
                self.refresh_visible();
                Vec::new()
            }
            HealthIntent::Filter(filter) => {
                self.filter = filter;
                self.refresh_visible();
                Vec::new()
            }
            HealthIntent::Search(query) => {
                self.query = query;
                self.refresh_visible();
                Vec::new()
            }
            HealthIntent::CheckVersions => self.check_versions(),
            HealthIntent::VersionChecked { name, status } => self.version_checked(name, status),
            HealthIntent::OfflineCachedLoaded(result) => {
                self.offline_cached_loaded(result);
                Vec::new()
            }
            HealthIntent::StartupOfflineLoaded(Ok(false)) => Vec::new(),
            HealthIntent::StartupOfflineLoaded(_) | HealthIntent::StartupOfflineFinished => {
                self.scan_offline()
            }
            HealthIntent::OfflineScanned(result) => {
                self.offline_scanned(result);
                Vec::new()
            }
            HealthIntent::TrainerInfoOpened => self.trainer_info_opened(),
            HealthIntent::TrainerTypesLoaded(result) => {
                self.trainer_types_loaded(result);
                Vec::new()
            }
            HealthIntent::VerifyHash(name) => self.verify_hash(name),
            HealthIntent::HashVerified { name, result } => {
                let verified = result.is_ok();
                let uncached = result.as_ref().is_ok_and(|check| check.uncached);
                self.hashes.insert(name.clone(), Some(result));
                // The readiness score and its blocking reasons count the hash: re-check
                // the profile so the badge follows.
                if !verified {
                    return Vec::new();
                }
                let mut effects = self.reduce(HealthIntent::Recheck(name));
                if uncached {
                    effects.extend(self.rescan_offline());
                }
                effects
            }
            HealthIntent::StartupVersionScanLoaded(result) => {
                self.startup_versions_loaded(result);
                Vec::new()
            }
            HealthIntent::StartupVersionScanFinished => {
                let mut effects = vec![HealthEffect::LoadStartupVersionScan];
                effects.extend(self.reduce(HealthIntent::ProfilesChanged));
                effects
            }
            HealthIntent::FavoritesChanged => vec![HealthEffect::LoadFavorites],
            HealthIntent::FavoritesLoaded(result) => {
                self.favorites_loaded(result);
                Vec::new()
            }
        }
    }
}

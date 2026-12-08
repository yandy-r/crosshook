//! Proton Manager effects (M3-05): providers, install roots, the catalog, the
//! installed tools, and supervised installs with owner-scoped cancel, through
//! `crosshook_app::services::protonup` (the calls Classic's `protonup_*` and
//! `list_proton_installs` commands make).
//!
//! [`ProtonManagerEffects`] answers every `ProtonManagerEffect` through a
//! [`ProtonManagerPort`]; [`AppProtonManager`] is the production port and
//! tests inject their own.
//!
//! Security: the view-model names a catalog row by provider and tag only. The
//! production port installs the entry *it* fetched for that row (never a URL
//! from the view), into a root path the service listed, and the service still
//! checks that entry against the server catalog and the root against its own
//! trusted roots before anything starts.
//!
//! Progress: a started install hands back a [`ProgressFeed`], already
//! subscribed. The runner parks it in [`ProgressFeeds`] under its `op_id`; the
//! screen takes it when the `InstallStarted` intent lands and runs it as a
//! keyed subscription, so nothing polls.

mod app;
mod migration;
#[cfg(test)]
mod tests;
mod versions;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use crosshook_app::services::protonup::next_progress;
use crosshook_core::protonup::progress::{Phase, ProtonInstallProgress};
use crosshook_view_model::proton_manager::migration::{
    BatchSummary, MigrationEffect, MigrationIntent, MigrationRequest, MigrationScan, RowOutcome,
};
use crosshook_view_model::proton_manager::{
    CatalogPage, InstallPhase, InstallProgress, InstallRoot, InstalledTool,
    ProtonManagerEffect as Effect, ProtonManagerIntent as Intent, ProtonManagerViewModel,
    ProviderInfo, UninstallPlan, VersionKey,
};
use crosshook_view_model::ServiceError;
use gpui::{Context, Task};
use tokio::sync::broadcast;

use super::call::{EventSource, LocalFuture};
use super::effects::EffectRunner;
use super::stall;

pub use app::AppProtonManager;
pub use versions::ProtonVersionsEffects;

/// The Proton Manager defaults from `settings.toml` (empty means none).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProtonDefaults {
    /// `protonup_default_provider`.
    pub provider: String,
    /// `protonup_default_install_root`.
    pub root: String,
}

/// The service calls the Proton Manager needs. Every future resolves off the
/// foreground thread's critical path.
pub trait ProtonManagerPort: 'static {
    /// The stored defaults.
    fn defaults(&self) -> LocalFuture<Result<ProtonDefaults, ServiceError>>;
    /// The registered providers (static metadata).
    fn providers(&self) -> LocalFuture<Vec<ProviderInfo>>;
    /// The backend-resolved install roots.
    fn roots(&self) -> LocalFuture<Result<Vec<InstallRoot>, ServiceError>>;
    /// The installed compatibility tools.
    fn installs(&self) -> LocalFuture<Result<Vec<InstalledTool>, ServiceError>>;
    /// One provider's catalog.
    fn catalog(
        &self,
        provider: String,
        force_refresh: bool,
    ) -> LocalFuture<Result<CatalogPage, ServiceError>>;
    /// Starts installing catalog row `key` into `root`; resolves to the
    /// `op_id` and its progress feed, subscribed before the install runs.
    fn start_install(
        &self,
        key: VersionKey,
        root: String,
    ) -> LocalFuture<Result<(String, ProgressFeed), ServiceError>>;
    /// Cancels `op_id` if this window started it and it is still running;
    /// `NotFound` otherwise.
    fn cancel(&self, op_id: String) -> LocalFuture<Result<(), ServiceError>>;
    /// Plans removing the installed tool at `path`; nothing is touched. A refusal is an error
    /// with the service's path-free text.
    fn plan_uninstall(&self, path: String) -> LocalFuture<Result<UninstallPlan, ServiceError>>;
    /// Removes the installed tool at `path` (the service re-plans first).
    fn uninstall(&self, path: String) -> LocalFuture<Result<(), ServiceError>>;
    /// Scans every profile for stale Proton paths (read-only).
    fn migration_scan(&self) -> LocalFuture<Result<MigrationScan, ServiceError>>;
    /// Writes one migration.
    fn migration_apply(
        &self,
        request: MigrationRequest,
    ) -> LocalFuture<Result<RowOutcome, ServiceError>>;
    /// Writes a batch of migrations (each row isolated; nothing is written when the pre-flight
    /// fails).
    fn migration_apply_batch(
        &self,
        requests: Vec<MigrationRequest>,
    ) -> LocalFuture<Result<BatchSummary, ServiceError>>;
}

/// An install's progress snapshots, as view-model values.
pub struct ProgressFeed(Source);

enum Source {
    Live(broadcast::Receiver<ProtonInstallProgress>),
    #[cfg(any(test, feature = "test-support"))]
    Scripted(tokio::sync::mpsc::UnboundedReceiver<InstallProgress>),
}

impl ProgressFeed {
    /// A feed over the service's progress receiver.
    fn live(receiver: broadcast::Receiver<ProtonInstallProgress>) -> Self {
        Self(Source::Live(receiver))
    }

    /// A feed driven by a test.
    #[cfg(any(test, feature = "test-support"))]
    pub fn scripted() -> (tokio::sync::mpsc::UnboundedSender<InstallProgress>, Self) {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        (tx, Self(Source::Scripted(rx)))
    }
}

impl EventSource for ProgressFeed {
    type Item = InstallProgress;

    /// The next snapshot, coalesced: snapshots that queued up while the view
    /// was busy collapse into the newest, so a frame applies at most one per
    /// install. A terminal snapshot is never skipped (it is the last one).
    async fn next(&mut self) -> Option<InstallProgress> {
        match &mut self.0 {
            Source::Live(receiver) => {
                let mut latest = next_progress(receiver).await?;
                while let Ok(newer) = receiver.try_recv() {
                    latest = newer;
                }
                Some(view_progress(latest))
            }
            #[cfg(any(test, feature = "test-support"))]
            Source::Scripted(receiver) => {
                let mut latest = receiver.recv().await?;
                while let Ok(newer) = receiver.try_recv() {
                    latest = newer;
                }
                Some(latest)
            }
        }
    }
}

fn view_progress(progress: ProtonInstallProgress) -> InstallProgress {
    InstallProgress {
        phase: match progress.phase {
            Phase::Resolving => InstallPhase::Resolving,
            Phase::Downloading => InstallPhase::Downloading,
            Phase::Verifying => InstallPhase::Verifying,
            Phase::Extracting => InstallPhase::Extracting,
            Phase::Finalizing => InstallPhase::Finalizing,
            Phase::Done => InstallPhase::Done,
            Phase::Failed => InstallPhase::Failed,
            Phase::Cancelled => InstallPhase::Cancelled,
        },
        bytes_done: progress.bytes_done,
        bytes_total: progress.bytes_total,
        message: progress.message,
    }
}

/// Runs an install's progress feed into the view: `on_progress` for each
/// (coalesced) snapshot, then `on_end` once the feed ends. Event-driven: the
/// task sleeps between snapshots. Keep it in a [`super::Keyed`] under the
/// `op_id`; dropping it stops the subscription.
pub fn progress_subscription<V: 'static>(
    cx: &mut Context<V>,
    mut feed: ProgressFeed,
    mut on_progress: impl FnMut(&mut V, InstallProgress, &mut Context<V>) + 'static,
    on_end: impl FnOnce(&mut V, &mut Context<V>) + 'static,
) -> Task<()> {
    cx.spawn(async move |view, cx| {
        while let Some(progress) = feed.next().await {
            let applied = view.update(cx, |view, cx| {
                stall::time_update(std::any::type_name::<V>(), || {
                    on_progress(view, progress, cx);
                });
            });
            if applied.is_err() {
                return;
            }
        }
        let _ = view.update(cx, |view, cx| on_end(view, cx));
    })
}

/// Feeds of started installs, waiting for the screen to subscribe.
#[derive(Clone, Default)]
pub struct ProgressFeeds(Rc<RefCell<HashMap<String, ProgressFeed>>>);

impl ProgressFeeds {
    /// Takes the feed of `op_id`, once.
    pub fn take(&self, op_id: &str) -> Option<ProgressFeed> {
        self.0.borrow_mut().remove(op_id)
    }

    fn park(&self, op_id: String, feed: ProgressFeed) {
        self.0.borrow_mut().insert(op_id, feed);
    }
}

/// Runs Proton Manager effects through a port.
pub struct ProtonManagerEffects<P> {
    port: Rc<P>,
    feeds: ProgressFeeds,
}

impl<P: ProtonManagerPort> ProtonManagerEffects<P> {
    /// Wraps `port`; started installs park their feeds in `feeds`.
    pub fn new(port: P, feeds: ProgressFeeds) -> Self {
        Self {
            port: Rc::new(port),
            feeds,
        }
    }
}

impl<P: ProtonManagerPort> EffectRunner<ProtonManagerViewModel> for ProtonManagerEffects<P> {
    fn run(&self, effect: Effect) -> LocalFuture<Option<Intent>> {
        let port = self.port.clone();
        match effect {
            Effect::LoadDefaults => Box::pin(async move {
                // Unreadable settings leave the built-in defaults (All, first
                // writable root); the failure is logged by the service.
                let defaults = port.defaults().await.unwrap_or_default();
                Some(Intent::DefaultsLoaded {
                    provider: defaults.provider,
                    root: defaults.root,
                })
            }),
            Effect::LoadProviders => {
                Box::pin(async move { Some(Intent::ProvidersLoaded(port.providers().await)) })
            }
            Effect::LoadRoots => {
                Box::pin(async move { Some(Intent::RootsLoaded(port.roots().await)) })
            }
            Effect::LoadInstalls => {
                Box::pin(async move { Some(Intent::InstallsLoaded(port.installs().await)) })
            }
            Effect::LoadCatalog {
                providers,
                force_refresh,
                generation,
            } => {
                // Every provider is requested at once; the answers keep the
                // order they were asked in.
                let requests: Vec<_> = providers
                    .into_iter()
                    .map(|id| (id.clone(), port.catalog(id, force_refresh)))
                    .collect();
                Box::pin(async move {
                    let ids: Vec<String> = requests.iter().map(|(id, _)| id.clone()).collect();
                    let results =
                        futures_util::future::join_all(requests.into_iter().map(|(_, r)| r)).await;
                    Some(Intent::CatalogLoaded {
                        generation,
                        pages: ids.into_iter().zip(results).collect(),
                    })
                })
            }
            Effect::StartInstall { key, root } => {
                let feeds = self.feeds.clone();
                Box::pin(async move {
                    let result =
                        port.start_install(key.clone(), root)
                            .await
                            .map(|(op_id, feed)| {
                                feeds.park(op_id.clone(), feed);
                                op_id
                            });
                    Some(Intent::InstallStarted { key, result })
                })
            }
            Effect::CancelInstall { op_id } => Box::pin(async move {
                let result = port.cancel(op_id.clone()).await;
                Some(Intent::CancelAnswered { op_id, result })
            }),
            Effect::Migration(effect) => Box::pin(async move {
                let answer = match effect {
                    MigrationEffect::Scan { token } => MigrationIntent::Scanned {
                        token,
                        result: port.migration_scan().await,
                    },
                    MigrationEffect::ApplyOne { token, request } => {
                        let key = (request.profile_name.clone(), request.field);
                        let result = port.migration_apply(request).await;
                        MigrationIntent::RowApplied { token, key, result }
                    }
                    MigrationEffect::ApplyBatch { token, requests } => {
                        MigrationIntent::BatchApplied {
                            token,
                            result: port.migration_apply_batch(requests).await,
                        }
                    }
                };
                Some(Intent::Migration(answer))
            }),
            Effect::PlanUninstall { path } => Box::pin(async move {
                let result = port.plan_uninstall(path.clone()).await;
                Some(Intent::UninstallPlanned { path, result })
            }),
            Effect::Uninstall { path } => Box::pin(async move {
                let result = port.uninstall(path.clone()).await;
                Some(Intent::Uninstalled { path, result })
            }),
        }
    }
}

/// The production host: effects through [`AppProtonManager`], with one feed
/// registry shared by the runner and the screen.
pub fn proton_manager_host(
    session: &super::Session,
) -> crate::screens::proton_manager::ProtonManagerHost {
    let feeds = ProgressFeeds::default();
    crate::screens::proton_manager::ProtonManagerHost {
        runner: Rc::new(ProtonManagerEffects::new(
            AppProtonManager::new(session),
            feeds.clone(),
        )),
        feeds,
    }
}

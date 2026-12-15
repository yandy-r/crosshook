//! Library screen effects: profile cards, favorites and running sessions.
//!
//! [`LibraryEffects`] answers every `LibraryEffect` through a [`LibraryPort`];
//! [`AppLibrary`] is the production port over `crosshook-app`, and tests
//! inject their own (e.g. a failing favorite save). [`library_intents`] maps
//! app events to library intents, with `Resync` refetching both the cards and
//! the running-sessions snapshot, and a favorite-only change re-reading just
//! the favorites (never a health re-validation).
//!
//! The view mode is read and written through the settings service
//! (`[ui] library_view_mode`, TOML); writes go through one ordered writer
//! ([`view_mode::ViewModeWriter`]) so the last pick always wins.
//!
//! Order on mount: start [`super::app_events`] first (it subscribes before
//! returning), then dispatch `LibraryIntent::Refresh` and
//! `LibraryIntent::Start`, so no session change falls between the snapshot
//! and the subscription.

use std::cell::Cell;
use std::rc::Rc;

use crosshook_view_model::library::{
    running_snapshot, LibraryEffect, LibraryIntent, LibraryViewMode, LibraryViewModel, ProfileCard,
    RunningSession, SessionEvent,
};
use crosshook_view_model::version::VersionStatus;
use crosshook_view_model::{ServiceError, ServiceErrorKind};

use super::call::LocalFuture;
use super::effects::EffectRunner;
use super::events::UiEvent;
use super::Session;
use view_mode::ViewModeWriter;

mod crud;
mod host;
mod selection;
mod steam_import;
mod view_mode;

pub use host::library_host;
pub use steam_import::{AppSteamImport, SteamImportPort};

/// The service calls the Library needs. Every future resolves off the
/// foreground thread's critical path (the production port runs the work on
/// the app runtime).
pub trait LibraryPort: 'static {
    /// Queues the selection's settings write without waiting.
    fn record_last_used_profile(&self, _name: String) {}
    /// Profile cards with their favorite flags.
    fn load_profiles(&self) -> LocalFuture<Result<Vec<ProfileCard>, ServiceError>>;
    /// Persists one favorite flag.
    fn set_favorite(&self, name: String, favorite: bool) -> LocalFuture<Result<(), ServiceError>>;
    /// Live sessions and the registry `seq` they reflect.
    fn running_sessions(&self) -> LocalFuture<Result<(Vec<RunningSession>, u64), ServiceError>>;
    /// The favorite profile names.
    fn favorites(&self) -> LocalFuture<Result<Vec<String>, ServiceError>>;
    /// The stored view mode (`None` when unset: the default applies).
    fn load_view_mode(&self) -> LocalFuture<Result<Option<LibraryViewMode>, ServiceError>>;
    /// Stores the view mode. Saves apply in call order.
    fn save_view_mode(&self, mode: LibraryViewMode) -> LocalFuture<Result<(), ServiceError>>;
}

/// How many failed running-sessions snapshots in a row are retried.
const SNAPSHOT_RETRIES: u32 = 2;

/// Runs Library effects through a port.
pub struct LibraryEffects<P> {
    port: P,
    /// Generation of the latest profile load. Loads run in parallel on the
    /// app runtime and may finish out of order; only the newest is applied.
    load_generation: Rc<Cell<u64>>,
    /// Generation of the latest favorites read. A profile load also bumps it,
    /// since a full load carries the favorites too: an older favorites reply
    /// must never overwrite either.
    favorites_generation: Rc<Cell<u64>>,
    /// Snapshot failures since the last success.
    snapshot_failures: Rc<Cell<u32>>,
}

impl<P: LibraryPort> LibraryEffects<P> {
    /// Wraps `port`, ready for [`super::dispatch`].
    pub fn runner(port: P) -> Rc<dyn EffectRunner<LibraryViewModel>> {
        Rc::new(Self {
            port,
            load_generation: Rc::default(),
            favorites_generation: Rc::default(),
            snapshot_failures: Rc::default(),
        })
    }
}

impl<P: LibraryPort> EffectRunner<LibraryViewModel> for LibraryEffects<P> {
    fn run(&self, effect: LibraryEffect) -> LocalFuture<Option<LibraryIntent>> {
        match effect {
            LibraryEffect::RecordLastUsedProfile(name) => {
                self.port.record_last_used_profile(name);
                Box::pin(std::future::ready(None))
            }
            LibraryEffect::LoadProfiles => {
                let generation = self.load_generation.get() + 1;
                self.load_generation.set(generation);
                bump(&self.favorites_generation);
                let latest = self.load_generation.clone();
                let load = self.port.load_profiles();
                Box::pin(async move {
                    let result = load.await;
                    // A newer load is in flight; its answer will apply.
                    (latest.get() == generation).then_some(LibraryIntent::ProfilesLoaded(result))
                })
            }
            LibraryEffect::SetFavorite { name, favorite } => {
                let save = self.port.set_favorite(name.clone(), favorite);
                Box::pin(async move {
                    // Always answered, so a failed save reverts the card.
                    Some(LibraryIntent::FavoriteSaved {
                        name,
                        favorite,
                        result: save.await,
                    })
                })
            }
            LibraryEffect::LoadFavorites => {
                let generation = bump(&self.favorites_generation);
                let latest = self.favorites_generation.clone();
                let load = self.port.favorites();
                Box::pin(async move {
                    let result = load.await;
                    if let Err(error) = &result {
                        tracing::warn!(%error, "favorites could not be re-read");
                    }
                    // A newer favorites read or profile load is in flight.
                    (latest.get() == generation).then_some(LibraryIntent::FavoritesLoaded(result))
                })
            }
            LibraryEffect::LoadViewMode => {
                let load = self.port.load_view_mode();
                Box::pin(async move {
                    match load.await {
                        Ok(Some(mode)) => Some(LibraryIntent::ViewModeLoaded(Ok(mode))),
                        Ok(None) => None,
                        Err(error) => {
                            tracing::warn!(%error, "library view mode could not be read; using grid");
                            Some(LibraryIntent::ViewModeLoaded(Err(error)))
                        }
                    }
                })
            }
            LibraryEffect::SaveViewMode(mode) => {
                let save = self.port.save_view_mode(mode);
                Box::pin(async move {
                    let result = save.await;
                    if let Err(error) = &result {
                        tracing::warn!(
                            %error,
                            mode = ?mode,
                            "library view mode could not be saved; it applies until exit"
                        );
                    }
                    Some(LibraryIntent::ViewModeSaved { mode, result })
                })
            }
            LibraryEffect::RequestRunningSessions { token } => {
                let snapshot = self.port.running_sessions();
                let failures = self.snapshot_failures.clone();
                Box::pin(async move {
                    match snapshot.await {
                        Ok((sessions, seq)) => {
                            failures.set(0);
                            Some(LibraryIntent::RunningSnapshot {
                                token,
                                sessions,
                                seq,
                            })
                        }
                        // Shutting down: nothing left to show.
                        Err(error) if error.kind == ServiceErrorKind::Cancelled => None,
                        // The read panicked. A resync requests a new snapshot
                        // (the tracker buffers events until one applies);
                        // bounded so a persistent failure cannot spin.
                        Err(error) => {
                            let failed = failures.get() + 1;
                            failures.set(failed);
                            tracing::warn!(%error, failed, "running-sessions snapshot failed");
                            (failed <= SNAPSHOT_RETRIES)
                                .then_some(LibraryIntent::Session(SessionEvent::Resync))
                        }
                    }
                })
            }
        }
    }
}

/// Advances a generation counter and returns the new value.
fn bump(counter: &Cell<u64>) -> u64 {
    let next = counter.get() + 1;
    counter.set(next);
    next
}

/// The Library intents an app event calls for.
pub fn library_intents(event: UiEvent) -> Vec<LibraryIntent> {
    match event {
        UiEvent::Resync => vec![
            LibraryIntent::Refresh,
            LibraryIntent::Session(SessionEvent::Resync),
        ],
        // Favorite flags are metadata only: re-read the favorites, not every
        // profile file (and never health). The view-model's pending-save
        // bookkeeping keeps an optimistic flag shown while its save is in
        // flight, and only the newest load applies, so both are safe.
        UiEvent::ProfilesChanged {
            favorite_only: true,
            ..
        } => vec![LibraryIntent::RefreshFavorites],
        UiEvent::ProfilesChanged { .. } => vec![LibraryIntent::Refresh],
        // A trainer's exit records a version snapshot too (game exits arrive as
        // `GameExited`): reload for the cards' badges.
        UiEvent::Session(event @ SessionEvent::Exited { .. }) => {
            vec![LibraryIntent::Session(event), LibraryIntent::Refresh]
        }
        UiEvent::Session(event) => vec![LibraryIntent::Session(event)],
        // A game's exit records a version snapshot: reload for the cards' badges.
        UiEvent::GameExited { event, .. } => {
            vec![LibraryIntent::Session(event), LibraryIntent::Refresh]
        }
        UiEvent::GameArtChanged
        | UiEvent::StartupJobFinished(_)
        | UiEvent::BackgroundProtectionChanged => Vec::new(),
    }
}

/// The production Library port over `crosshook-app`.
#[derive(Clone)]
pub struct AppLibrary {
    session: Session,
    view_mode: ViewModeWriter,
}

impl AppLibrary {
    /// A port over the bootstrapped app. Starts the view-mode writer on the
    /// app runtime.
    pub fn new(session: Session) -> Self {
        let view_mode =
            ViewModeWriter::spawn(session.app().services().settings.clone(), session.handle());
        Self { session, view_mode }
    }

    /// Whether favorites can be stored: false when the metadata store is
    /// disabled (`MetadataStore::disabled()`). A flag read, no I/O.
    pub fn favorites_available(&self) -> bool {
        self.session.app().stores().metadata.is_available()
    }
}

impl LibraryPort for AppLibrary {
    fn record_last_used_profile(&self, name: String) {
        self.session.prefs_writer().record_last_used_profile(name);
    }

    fn load_profiles(&self) -> LocalFuture<Result<Vec<ProfileCard>, ServiceError>> {
        let app = self.session.app().clone();
        let work = self.session.run(async move {
            let services = app.services();
            let collections = services.collections.clone();
            let summaries = services
                .profiles
                .list_summaries(move || collections.resolve_defaults_sync(None))
                .await?;
            let favorites = services.profiles.list_favorites().await?;
            // Version badges are advisory: without the metadata store (or on a failed
            // read) the cards show none.
            let names = summaries.iter().map(|s| s.name.clone()).collect();
            let versions = match services.version.stored_statuses(names).await {
                Ok(versions) => versions,
                Err(error) => {
                    tracing::debug!(%error, "library version statuses unavailable");
                    Default::default()
                }
            };
            Ok::<_, crosshook_app::AppError>(
                summaries
                    .iter()
                    .map(|summary| ProfileCard {
                        version: versions.get(&summary.name).map(VersionStatus::from),
                        ..ProfileCard::from_summary(summary, favorites.contains(&summary.name))
                    })
                    .collect(),
            )
        });
        Box::pin(async move { Ok(work.await??) })
    }

    fn set_favorite(&self, name: String, favorite: bool) -> LocalFuture<Result<(), ServiceError>> {
        let app = self.session.app().clone();
        let work = self.session.run(async move {
            app.services()
                .profiles
                .set_favorite(name, favorite)
                .await
                .map(|_| ())
        });
        Box::pin(async move { Ok(work.await??) })
    }

    fn running_sessions(&self) -> LocalFuture<Result<(Vec<RunningSession>, u64), ServiceError>> {
        let app = self.session.app().clone();
        let work = self.session.run(async move {
            running_snapshot(&app.services().launch.running_sessions_snapshot())
        });
        Box::pin(work)
    }

    fn favorites(&self) -> LocalFuture<Result<Vec<String>, ServiceError>> {
        let app = self.session.app().clone();
        let work = self
            .session
            .run(async move { app.services().profiles.list_favorites().await });
        Box::pin(async move { Ok(work.await??) })
    }

    fn load_view_mode(&self) -> LocalFuture<Result<Option<LibraryViewMode>, ServiceError>> {
        let app = self.session.app().clone();
        let work = self.session.run(async move {
            app.services().settings.load().await.map(|snapshot| {
                snapshot
                    .data
                    .ui
                    .library_view_mode
                    .map(LibraryViewMode::from)
            })
        });
        Box::pin(async move { Ok(work.await??) })
    }

    fn save_view_mode(&self, mode: LibraryViewMode) -> LocalFuture<Result<(), ServiceError>> {
        Box::pin(self.view_mode.save(mode))
    }
}

#[cfg(test)]
mod tests;

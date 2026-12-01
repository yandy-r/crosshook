//! Library screen effects: profile cards, favorites and running sessions.
//!
//! [`LibraryEffects`] answers every `LibraryEffect` through a [`LibraryPort`];
//! [`AppLibrary`] is the production port over `crosshook-app`, and tests
//! inject their own (e.g. a failing favorite save). [`library_intents`] maps
//! app events to library intents, with `Resync` refetching both the cards and
//! the running-sessions snapshot.

use std::rc::Rc;

use crosshook_view_model::library::{
    running_snapshot, LibraryEffect, LibraryIntent, LibraryViewModel, ProfileCard, RunningSession,
    SessionEvent,
};
use crosshook_view_model::ServiceError;

use super::call::LocalFuture;
use super::effects::EffectRunner;
use super::events::UiEvent;
use super::{runtime, Session};

/// The service calls the Library needs. Every future resolves off the
/// foreground thread's critical path (the production port runs the work on
/// the app runtime).
pub trait LibraryPort: 'static {
    /// Profile cards with their favorite flags.
    fn load_profiles(&self) -> LocalFuture<Result<Vec<ProfileCard>, ServiceError>>;
    /// Persists one favorite flag.
    fn set_favorite(&self, name: String, favorite: bool) -> LocalFuture<Result<(), ServiceError>>;
    /// Live sessions and the registry `seq` they reflect.
    fn running_sessions(&self) -> LocalFuture<Result<(Vec<RunningSession>, u64), ServiceError>>;
}

/// Runs Library effects through a port.
pub struct LibraryEffects<P> {
    port: P,
}

impl<P: LibraryPort> LibraryEffects<P> {
    /// Wraps `port`, ready for [`super::dispatch`].
    pub fn runner(port: P) -> Rc<dyn EffectRunner<LibraryViewModel>> {
        Rc::new(Self { port })
    }
}

impl<P: LibraryPort> EffectRunner<LibraryViewModel> for LibraryEffects<P> {
    fn run(&self, effect: LibraryEffect) -> LocalFuture<Option<LibraryIntent>> {
        match effect {
            LibraryEffect::LoadProfiles => {
                let load = self.port.load_profiles();
                Box::pin(async move { Some(LibraryIntent::ProfilesLoaded(load.await)) })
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
            LibraryEffect::RequestRunningSessions { token } => {
                let snapshot = self.port.running_sessions();
                Box::pin(async move {
                    match snapshot.await {
                        Ok((sessions, seq)) => Some(LibraryIntent::RunningSnapshot {
                            token,
                            sessions,
                            seq,
                        }),
                        // Only shutdown fails a snapshot; nothing to show.
                        Err(error) => {
                            tracing::debug!(%error, "running-sessions snapshot not taken");
                            None
                        }
                    }
                })
            }
        }
    }
}

/// The Library intents an app event calls for.
pub fn library_intents(event: UiEvent) -> Vec<LibraryIntent> {
    match event {
        UiEvent::Resync => vec![
            LibraryIntent::Refresh,
            LibraryIntent::Session(SessionEvent::Resync),
        ],
        // The view-model's pending-save bookkeeping keeps an optimistic flag
        // shown while its save is in flight, so reloading is always safe.
        UiEvent::ProfilesChanged { .. } => vec![LibraryIntent::Refresh],
        UiEvent::Session(event) => vec![LibraryIntent::Session(event)],
        UiEvent::StartupJobFinished(_) => Vec::new(),
    }
}

/// The production Library port over `crosshook-app`.
#[derive(Clone)]
pub struct AppLibrary {
    session: Session,
}

impl AppLibrary {
    /// A port over the bootstrapped app.
    pub fn new(session: Session) -> Self {
        Self { session }
    }
}

impl LibraryPort for AppLibrary {
    fn load_profiles(&self) -> LocalFuture<Result<Vec<ProfileCard>, ServiceError>> {
        let app = self.session.app().clone();
        let work = self.session.run(async move {
            runtime::assert_off_ui_thread();
            let services = app.services();
            let collections = services.collections.clone();
            let summaries = services
                .profiles
                .list_summaries(move || collections.resolve_defaults_sync(None))
                .await?;
            let favorites = services.profiles.list_favorites().await?;
            Ok::<_, crosshook_app::AppError>(
                summaries
                    .iter()
                    .map(|summary| {
                        ProfileCard::from_summary(summary, favorites.contains(&summary.name))
                    })
                    .collect(),
            )
        });
        Box::pin(async move { Ok(work.await??) })
    }

    fn set_favorite(&self, name: String, favorite: bool) -> LocalFuture<Result<(), ServiceError>> {
        let app = self.session.app().clone();
        let work = self.session.run(async move {
            runtime::assert_off_ui_thread();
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
            runtime::assert_off_ui_thread();
            running_snapshot(&app.services().launch.running_sessions_snapshot())
        });
        Box::pin(work)
    }
}

#[cfg(test)]
mod tests;

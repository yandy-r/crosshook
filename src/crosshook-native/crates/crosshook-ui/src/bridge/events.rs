//! The single app-event subscription: `AppEvent` → [`UiEvent`].
//!
//! A view runs it with [`app_events`] once (keep the returned task). A bus lag
//! arrives as [`UiEvent::Resync`]: the view refetches everything it shows.
//! Startup results are not pushed: [`UiEvent::StartupJobFinished`] tells the
//! view to re-read the startup report ([`super::Session::startup_snapshot`]),
//! which replaces Classic's sleep-delayed startup events.

use crosshook_app::{AppEvent, EventReceiver, ProfileChangeReason};
use crosshook_view_model::library::{session_event, SessionEvent};
use gpui::{Context, Task};

use super::call::{stream, EventSource};
use super::startup_report::StartupJob;
use super::Session;

/// An app event, as views see it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiEvent {
    /// Events were missed: refetch every piece of state shown.
    Resync,
    /// The Background portal retry changed state.
    BackgroundProtectionChanged,
    /// Profiles changed on disk or in metadata.
    ProfilesChanged {
        /// Affected profiles; empty means "any profile".
        names: Vec<String>,
        /// Only favorite flags changed (metadata; never affects health).
        favorite_only: bool,
    },
    /// Explicitly fetched art changed; invalidate runtime image caches.
    GameArtChanged,
    /// A startup job finished: re-read the startup report.
    StartupJobFinished(StartupJob),
    /// A launch session started or exited.
    Session(SessionEvent),
    /// Game exit with the profile name recorded by the launch service.
    GameExited {
        event: SessionEvent,
        profile: String,
    },
}

impl UiEvent {
    /// Whether the startup report must be re-read after this event.
    pub fn refreshes_startup_report(&self) -> bool {
        matches!(self, Self::Resync | Self::StartupJobFinished(_))
    }
}

/// Maps one bus event. Events views do not consume yet return `None`; the
/// health, offline and version results follow their `StartupJobFinished`.
pub fn ui_event(event: &AppEvent) -> Option<UiEvent> {
    match event {
        AppEvent::Resync { .. } => Some(UiEvent::Resync),
        AppEvent::BackgroundProtectionChanged => Some(UiEvent::BackgroundProtectionChanged),
        AppEvent::ProfilesChanged { reason, names, .. } => Some(UiEvent::ProfilesChanged {
            names: names.clone(),
            favorite_only: *reason == ProfileChangeReason::FavoriteToggled,
        }),
        AppEvent::GameArtChanged => Some(UiEvent::GameArtChanged),
        AppEvent::StartupJobFinished { job } => Some(UiEvent::StartupJobFinished((*job).into())),
        AppEvent::SessionExited {
            profile_name: Some(profile),
            kind: crosshook_core::launch::SessionKind::Game,
            ..
        } => session_event(event).map(|event| UiEvent::GameExited {
            event,
            profile: profile.clone(),
        }),
        AppEvent::SessionStarted { .. } | AppEvent::SessionExited { .. } => {
            session_event(event).map(UiEvent::Session)
        }
        _ => None,
    }
}

/// The app event bus as an [`EventSource`] of [`UiEvent`]s.
pub struct AppEvents {
    receiver: EventReceiver,
}

impl EventSource for AppEvents {
    type Item = UiEvent;

    async fn next(&mut self) -> Option<UiEvent> {
        loop {
            let event = self.receiver.recv().await?;
            if let Some(event) = ui_event(&event) {
                return Some(event);
            }
        }
    }
}

/// Subscribes to the app event bus and feeds every [`UiEvent`] to the view.
/// The bus is subscribed now, before this returns, so nothing published after
/// the call is missed. Run one per view that needs events; keep the task.
pub fn app_events<V: 'static>(
    session: &Session,
    cx: &mut Context<V>,
    on_event: impl FnMut(&mut V, UiEvent, &mut Context<V>) + 'static,
) -> Task<()> {
    stream(cx, session.app_events(), on_event)
}

impl Session {
    /// A fresh bus subscription. Subscribing is a non-blocking channel
    /// operation, so it may run on the foreground thread.
    pub(super) fn app_events(&self) -> AppEvents {
        AppEvents {
            receiver: self.app().subscribe(),
        }
    }
}

#[cfg(test)]
mod tests {
    use crosshook_app::StartupJobKind;

    use super::*;

    #[test]
    fn resync_refetches_everything() {
        let event = ui_event(&AppEvent::Resync { missed: 4 }).expect("mapped");
        assert_eq!(event, UiEvent::Resync);
        assert!(event.refreshes_startup_report());
    }

    #[test]
    fn art_changes_reach_image_consumers_without_a_profile_write() {
        assert_eq!(
            ui_event(&AppEvent::GameArtChanged),
            Some(UiEvent::GameArtChanged)
        );
    }

    #[test]
    fn profile_changes_flag_favorite_toggles() {
        let favorite = ui_event(&AppEvent::ProfilesChanged {
            reason: ProfileChangeReason::FavoriteToggled,
            names: vec!["alpha".into()],
            origin: None,
        });
        assert_eq!(
            favorite,
            Some(UiEvent::ProfilesChanged {
                names: vec!["alpha".into()],
                favorite_only: true
            })
        );
        let saved = ui_event(&AppEvent::ProfilesChanged {
            reason: ProfileChangeReason::Saved,
            names: Vec::new(),
            origin: None,
        });
        assert!(matches!(
            saved,
            Some(UiEvent::ProfilesChanged {
                favorite_only: false,
                ..
            })
        ));
    }

    #[test]
    fn startup_jobs_ask_for_a_report_reread() {
        let event = ui_event(&AppEvent::StartupJobFinished {
            job: StartupJobKind::HealthBatch,
        })
        .expect("mapped");
        assert_eq!(event, UiEvent::StartupJobFinished(StartupJob::Health));
        assert!(event.refreshes_startup_report());
        assert_eq!(
            ui_event(&AppEvent::VersionScanCompleted {
                scanned: 1,
                mismatches: 0
            }),
            None,
            "scan results are read from the report"
        );
    }

    #[test]
    fn a_lagging_bus_reaches_the_view_as_resync() {
        let bus = crosshook_app::EventBus::new(1).expect("bus");
        let mut events = AppEvents {
            receiver: bus.subscribe(),
        };
        for _ in 0..3 {
            bus.publish(AppEvent::ProfilesChanged {
                reason: ProfileChangeReason::Saved,
                names: Vec::new(),
                origin: None,
            });
        }
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("runtime");
        #[allow(clippy::disallowed_methods)] // test driver, not UI code
        let first = runtime.block_on(events.next());
        assert_eq!(first, Some(UiEvent::Resync));
    }
}

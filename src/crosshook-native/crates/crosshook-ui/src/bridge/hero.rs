//! Hero Detail effects: remember the selected profile and read its summary,
//! health and Steam store metadata.
//!
//! [`HeroEffects`] answers the load effects through a [`HeroPort`];
//! [`AppHero`] is the production port over `crosshook-app`, and tests inject
//! their own. [`hero_intents`] maps app events: a profile change reloads the
//! hero when the active profile may be among the changed ones, a favorite-only
//! change never does (the header reads favorites from the Library), and
//! `Resync` reloads everything.
//!
//! Launch is not a service call: the screen hands it to the shell as an
//! event, so it never reaches this runner.

mod history;
pub(crate) use history::{LaunchRow, RecentLaunches};

use std::rc::Rc;

use crosshook_core::profile::normalize_profile_for_edit;
use crosshook_view_model::hero::{
    HeroDetailViewModel, HeroEffect, HeroHealth, HeroIntent, HeroProfile, StoreMetadata,
};
use crosshook_view_model::ServiceError;

use super::call::LocalFuture;
use super::effects::EffectRunner;
use super::events::UiEvent;
use super::{app_events, AppCoverArt, Session};
use crate::screens::hero::{HeroHost, HeroScreen};
use crate::theme::backdrop::BackdropCache;

/// The service calls the hero needs. Every future resolves off the foreground
/// thread's critical path.
pub trait HeroPort: 'static {
    /// Queues the selection's settings write without waiting.
    fn record_last_used_profile(&self, _name: String) {}
    /// The read-only summary of profile `name`.
    fn load_profile(&self, name: String) -> LocalFuture<Result<HeroProfile, ServiceError>>;
    /// The health of profile `name` (one profile, not a batch scan).
    fn load_health(&self, name: String) -> LocalFuture<Result<HeroHealth, ServiceError>>;
    /// Steam store metadata for a numeric App ID (cached, or fetched when
    /// online).
    fn load_metadata(&self, app_id: String) -> LocalFuture<Result<StoreMetadata, ServiceError>>;
}

/// Runs the hero's load effects through a port.
pub struct HeroEffects<P> {
    port: P,
}

impl<P: HeroPort> HeroEffects<P> {
    /// Wraps `port`, ready for the screen's dispatcher.
    pub fn runner(port: P) -> Rc<dyn EffectRunner<HeroDetailViewModel>> {
        Rc::new(Self { port })
    }
}

impl<P: HeroPort> EffectRunner<HeroDetailViewModel> for HeroEffects<P> {
    fn run(&self, effect: HeroEffect) -> LocalFuture<Option<HeroIntent>> {
        match effect {
            HeroEffect::RecordLastUsedProfile(name) => {
                self.port.record_last_used_profile(name);
                Box::pin(std::future::ready(None))
            }
            HeroEffect::LoadProfile { generation, name } => {
                let load = self.port.load_profile(name);
                Box::pin(async move {
                    Some(HeroIntent::ProfileLoaded {
                        generation,
                        result: load.await,
                    })
                })
            }
            HeroEffect::LoadHealth { generation, name } => {
                let load = self.port.load_health(name);
                Box::pin(async move {
                    let result = load.await;
                    if let Err(error) = &result {
                        tracing::warn!(%error, "profile health could not be read");
                    }
                    Some(HeroIntent::HealthLoaded { generation, result })
                })
            }
            HeroEffect::LoadMetadata { generation, app_id } => {
                let load = self.port.load_metadata(app_id);
                Box::pin(async move {
                    Some(HeroIntent::MetadataLoaded {
                        generation,
                        result: load.await,
                    })
                })
            }
            HeroEffect::Launch { .. } => {
                debug_assert!(false, "UI effects are handled by the screen");
                Box::pin(std::future::ready(None))
            }
        }
    }
}

/// The hero intents an app event calls for.
pub fn hero_intents(event: UiEvent) -> Vec<HeroIntent> {
    match event {
        UiEvent::Resync => vec![HeroIntent::Refresh],
        UiEvent::ProfilesChanged {
            favorite_only: true,
            ..
        } => Vec::new(),
        UiEvent::ProfilesChanged { names, .. } => vec![HeroIntent::ProfilesChanged(names)],
        UiEvent::Session(_)
        | UiEvent::GameExited { .. }
        | UiEvent::GameArtChanged
        | UiEvent::BackgroundProtectionChanged
        | UiEvent::StartupJobFinished(_) => Vec::new(),
    }
}

/// The production hero port over `crosshook-app`.
#[derive(Clone)]
pub struct AppHero {
    session: Session,
}

impl AppHero {
    /// A port over the bootstrapped app.
    pub fn new(session: Session) -> Self {
        Self { session }
    }
}

impl HeroPort for AppHero {
    fn record_last_used_profile(&self, name: String) {
        self.session.prefs_writer().record_last_used_profile(name);
    }

    fn load_profile(&self, name: String) -> LocalFuture<Result<HeroProfile, ServiceError>> {
        let app = self.session.app().clone();
        let work = self.session.run(async move {
            let profile = app.services().profiles.load(name).await?;
            Ok::<_, crosshook_app::AppError>(HeroProfile::from_profile(
                &normalize_profile_for_edit(profile),
            ))
        });
        Box::pin(async move { Ok(work.await??) })
    }

    fn load_health(&self, name: String) -> LocalFuture<Result<HeroHealth, ServiceError>> {
        let app = self.session.app().clone();
        let work = self.session.run(async move {
            app.services()
                .health
                .profile_health(name)
                .await
                .map(|report| HeroHealth::from(&report))
        });
        Box::pin(async move { Ok(work.await??) })
    }

    fn load_metadata(&self, app_id: String) -> LocalFuture<Result<StoreMetadata, ServiceError>> {
        let app = self.session.app().clone();
        let work = self.session.run(async move {
            app.services()
                .steam
                .fetch_game_metadata(app_id, None)
                .await
                .map(|result| StoreMetadata::from(&result))
        });
        Box::pin(async move { Ok(work.await??) })
    }
}

/// The production host: loads through [`AppHero`], app events through one
/// bus subscription mapped by [`hero_intents`], covers and background art
/// through [`AppCoverArt`], blurred by a [`BackdropCache`] on the app runtime.
pub fn hero_host(session: &Session) -> HeroHost {
    let events = session.clone();
    HeroHost {
        runner: HeroEffects::runner(AppHero::new(session.clone())),
        events: Rc::new(move |cx| {
            app_events(&events, cx, |screen: &mut HeroScreen, event, cx| {
                screen.on_app_event(event, cx);
            })
        }),
        covers: Rc::new(AppCoverArt::new(session.clone())),
        backdrop: Some(BackdropCache::new(session.handle().clone())),
        known_good: Some(Rc::new(super::AppProfileExchange::new(session))),
        trainer: Some(Rc::new(super::AppTrainer::new(session))),
        mods: Some(Rc::new(session.clone())),
        version: Some(Rc::new(super::AppVersion::new(session))),
        trainer_clipboard: Some(Rc::new(crate::platform::clipboard::SystemClipboard)),
        // The portal chooser needs the app: `app.rs` adds it.
        dll_chooser: None,
        discover: Some(super::discovery_host(session)),
        // The shell adds its overlays, announcer, nag board and history router.
        history: Some(crate::screens::hero::HistoryHost {
            launches: history::recent_launches(session.clone()),
            config: Rc::new(super::profile_history::AppProfileHistory(session.clone())),
        }),
        launch_options: Some(crate::screens::launch::subtabs::LaunchOptionsHost {
            port: Rc::new(super::AppLaunchOptions::new(session)),
            clipboard: Rc::new(crate::platform::clipboard::SystemClipboard),
            announcer: None,
            overlays: None,
            protondb: Some(Rc::new(super::AppProtonDb::new(session))),
            links: Some(super::external_links(session)),
            nags: None,
            on_select: None,
        }),
    }
}

#[cfg(test)]
mod tests;

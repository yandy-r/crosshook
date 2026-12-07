//! Onboarding wizard effects (YAN-870, M3-07): the cached host snapshot, the
//! readiness probe and `dismiss_onboarding`, through
//! `crosshook_app::services::onboarding` (the calls Classic's
//! `get_cached_host_readiness_snapshot`, `check_generalized_readiness` and
//! `dismiss_onboarding` commands make), plus the bundled optimization presets
//! of the Review stage's picker (YAN-2816, `ProfileWriter`).
//!
//! [`OnboardingEffects`] answers the wizard's service effects through an
//! [`OnboardingPort`]; [`AppOnboarding`] is the production port and tests
//! inject their own. The probe runs as the app's `host-readiness` job, off
//! the UI thread.
//!
//! `SaveDraft` and `Close` are not service calls of this port: the profile
//! goes through the editor's writer and closing is the host's business, so
//! the screen handles both and they never reach this runner (like the hero's
//! `Launch`).
//!
//! [`onboarding_host`] builds the shell's `OnboardingHost` from the session: this runner, the
//! profile editor's runner, the clipboard, the allow-listed links, and the one-shot first-run
//! read of the startup report (the first consumer of `Session::startup_snapshot`).
//!
//! Time labels: the wizard shows when a probe finished, as the locale's date
//! and time in the local time zone (not a bare time of day). The production
//! port stamps a live snapshot's `checked_at` inside its `run_on` work, and
//! formats the persisted snapshot's RFC3339 stamp the same way, so no clock or
//! locale lookup runs on the UI thread. Both use [`crate::format`] (`stamp`).

mod app;
mod host;
mod stamp;
#[cfg(test)]
mod tests;

use std::rc::Rc;

use crosshook_view_model::launch::options::BundledPreset;
use crosshook_view_model::onboarding::{
    OnboardingEffect as Effect, OnboardingIntent as Intent, OnboardingWizard, ReadinessSnapshot,
};
use crosshook_view_model::profile::launch_draft::LaunchDraftIntent;
use crosshook_view_model::ServiceError;

use super::call::LocalFuture;
use super::effects::EffectRunner;

pub use app::AppOnboarding;
pub use host::onboarding_host;

/// The service calls the onboarding wizard needs. Every future resolves off
/// the foreground thread's critical path. Snapshots come back with their
/// `checked_at` display label already set.
pub trait OnboardingPort: 'static {
    /// The last persisted host snapshot, without probing. `None` when nothing
    /// is cached or the metadata store is unavailable.
    fn cached_snapshot(&self) -> LocalFuture<Result<Option<ReadinessSnapshot>, ServiceError>>;

    /// Probes the host (`check_generalized_readiness`), persists the result
    /// and stamps the snapshot's `checked_at` with the finish time.
    fn check_readiness(&self) -> LocalFuture<Result<ReadinessSnapshot, ServiceError>>;

    /// Marks onboarding done in `settings.toml`.
    fn dismiss_onboarding(&self) -> LocalFuture<Result<(), ServiceError>>;

    /// The bundled launch optimization presets (the Review stage picker's
    /// built-in group), from `ProfileWriter::list_bundled_optimization_presets`.
    fn bundled_presets(&self) -> LocalFuture<Result<Vec<BundledPreset>, ServiceError>>;
}

/// Runs the onboarding wizard's service effects through a port.
pub struct OnboardingEffects<P> {
    port: Rc<P>,
}

impl<P: OnboardingPort> OnboardingEffects<P> {
    /// Wraps `port`.
    pub fn new(port: P) -> Self {
        Self {
            port: Rc::new(port),
        }
    }
}

impl<P: OnboardingPort> EffectRunner<OnboardingWizard> for OnboardingEffects<P> {
    fn run(&self, effect: Effect) -> LocalFuture<Option<Intent>> {
        let port = self.port.clone();
        match effect {
            Effect::LoadCachedSnapshot { request } => Box::pin(async move {
                Some(Intent::CachedLoaded {
                    request,
                    result: port.cached_snapshot().await,
                })
            }),
            Effect::CheckReadiness { request } => Box::pin(async move {
                let result = port.check_readiness().await;
                if let Err(error) = &result {
                    tracing::warn!(%error, "host readiness could not be checked");
                }
                Some(Intent::ChecksFinished { request, result })
            }),
            Effect::DismissOnboarding => Box::pin(async move {
                let result = port.dismiss_onboarding().await;
                if let Err(error) = &result {
                    tracing::warn!(%error, "onboarding could not be marked complete");
                }
                Some(Intent::Dismissed(result))
            }),
            Effect::LoadBundledPresets => Box::pin(async move {
                let result = port.bundled_presets().await;
                if let Err(error) = &result {
                    tracing::warn!(%error, "bundled optimization presets could not be listed");
                }
                Some(Intent::Launch(LaunchDraftIntent::BundledLoaded(result)))
            }),
            Effect::SaveDraft { .. } | Effect::Close { .. } => {
                debug_assert!(false, "UI effects are handled by the screen");
                Box::pin(std::future::ready(None))
            }
        }
    }
}

//! [`AppOnboarding`]: the production [`OnboardingPort`] over `crosshook-app`.

use crosshook_app::bootstrap::BootstrappedApp;
use crosshook_view_model::launch::options::BundledPreset;
use crosshook_view_model::onboarding::ReadinessSnapshot;
use crosshook_view_model::ServiceError;

use super::stamp;
use super::OnboardingPort;
use crate::bridge::call::LocalFuture;
use crate::bridge::session::run_on;
use crate::bridge::Session;
use crate::format::FormatLocale;

/// The production port.
#[derive(Clone)]
pub struct AppOnboarding {
    app: BootstrappedApp,
}

impl AppOnboarding {
    /// A port over the session's app.
    pub fn new(session: &Session) -> Self {
        Self {
            app: session.app().clone(),
        }
    }

    /// A port over a test fixture's app.
    #[cfg(feature = "test-support")]
    pub fn for_fixture(fixture: &crate::bridge::fixture::FixtureApp) -> Self {
        Self {
            app: fixture.app().clone(),
        }
    }
}

impl OnboardingPort for AppOnboarding {
    fn cached_snapshot(&self) -> LocalFuture<Result<Option<ReadinessSnapshot>, ServiceError>> {
        let service = self.app.services().onboarding.clone();
        let work = run_on(&self.app, async move {
            let cached = service.cached_host_readiness_snapshot().await?;
            Ok::<_, crosshook_app::AppError>(cached.map(|cached| {
                let mut snapshot = ReadinessSnapshot::from(&cached);
                // The stored stamp is RFC3339; the wizard shows a label.
                snapshot.checked_at =
                    stamp::cached_label(&cached.checked_at, &FormatLocale::from_environment());
                snapshot
            }))
        });
        Box::pin(async move { Ok(work.await??) })
    }

    fn check_readiness(&self) -> LocalFuture<Result<ReadinessSnapshot, ServiceError>> {
        let service = self.app.services().onboarding.clone();
        let work = run_on(&self.app, async move {
            let result = service.check_generalized_readiness().await?;
            let mut snapshot = ReadinessSnapshot::from(&result);
            snapshot.checked_at = Some(stamp::probe_label());
            Ok::<_, crosshook_app::AppError>(snapshot)
        });
        Box::pin(async move { Ok(work.await??) })
    }

    fn dismiss_onboarding(&self) -> LocalFuture<Result<(), ServiceError>> {
        let service = self.app.services().onboarding.clone();
        let work = run_on(&self.app, async move { service.dismiss_onboarding().await });
        Box::pin(async move { Ok(work.await??) })
    }

    fn bundled_presets(&self) -> LocalFuture<Result<Vec<BundledPreset>, ServiceError>> {
        let app = self.app.clone();
        let work = run_on(&self.app, async move {
            crate::bridge::launch_options::bundled_presets(&app).await
        });
        Box::pin(async move { work.await? })
    }
}

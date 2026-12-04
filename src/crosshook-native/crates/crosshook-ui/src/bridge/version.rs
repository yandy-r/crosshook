//! Version tracking calls (M4-15, YAN-777) through
//! `crosshook_app::services::version`: Classic's `check_version_status`,
//! `set_trainer_version` and `acknowledge_version_change`. The latest
//! snapshot (Classic's retired `get_version_snapshot`) arrives inside the
//! check result. Each call runs on the app runtime; nothing blocks the UI.

use std::rc::Rc;

use crosshook_app::bootstrap::BootstrappedApp;
use crosshook_view_model::version::{VersionCheck, VersionEffect, VersionIntent, VersionPanel};
use crosshook_view_model::ServiceError;

use super::call::LocalFuture;
use super::effects::EffectRunner;
use super::session::run_on;
use super::Session;

/// The version service calls the Trainer tab's version panel makes.
pub trait VersionPort: 'static {
    /// Whether the metadata store (snapshots and acknowledgements) is available.
    fn metadata_available(&self) -> bool;
    /// The live check and the latest snapshot of profile `name`.
    fn check(&self, name: String) -> LocalFuture<Result<VersionCheck, ServiceError>>;
    /// Records `version` as the trainer version of `name`.
    fn set_version(&self, name: String, version: String) -> LocalFuture<Result<(), ServiceError>>;
    /// Marks the latest change of `name` as verified.
    fn acknowledge(&self, name: String) -> LocalFuture<Result<(), ServiceError>>;
}

/// The production port over the bootstrapped app.
#[derive(Clone)]
pub struct AppVersion {
    app: BootstrappedApp,
}

impl AppVersion {
    /// A port over the session's app.
    pub fn new(session: &Session) -> Self {
        Self {
            app: session.app().clone(),
        }
    }
}

impl VersionPort for AppVersion {
    fn metadata_available(&self) -> bool {
        self.app.stores().metadata.is_available()
    }

    fn check(&self, name: String) -> LocalFuture<Result<VersionCheck, ServiceError>> {
        let version = self.app.services().version.clone();
        let spawned = run_on(&self.app, async move {
            version
                .check_status(name)
                .await
                .map(|result| VersionCheck::from(&result))
        });
        Box::pin(async move { Ok(spawned.await??) })
    }

    fn set_version(&self, name: String, version: String) -> LocalFuture<Result<(), ServiceError>> {
        let service = self.app.services().version.clone();
        let spawned = run_on(&self.app, async move {
            service.set_trainer_version(name, version).await
        });
        Box::pin(async move { Ok(spawned.await??) })
    }

    fn acknowledge(&self, name: String) -> LocalFuture<Result<(), ServiceError>> {
        let service = self.app.services().version.clone();
        let spawned = run_on(
            &self.app,
            async move { service.acknowledge_change(name).await },
        );
        Box::pin(async move { Ok(spawned.await??) })
    }
}

/// Runs the version panel's effects through a port.
pub struct VersionEffects {
    port: Rc<dyn VersionPort>,
}

impl VersionEffects {
    /// Wraps `port`.
    pub fn new(port: Rc<dyn VersionPort>) -> Self {
        Self { port }
    }
}

impl EffectRunner<VersionPanel> for VersionEffects {
    fn run(&self, effect: VersionEffect) -> LocalFuture<Option<VersionIntent>> {
        let port = self.port.clone();
        match effect {
            VersionEffect::Check { name, seq } => Box::pin(async move {
                Some(VersionIntent::Checked {
                    seq,
                    result: port.check(name).await,
                })
            }),
            VersionEffect::SetVersion {
                name,
                version,
                generation,
            } => Box::pin(async move {
                Some(VersionIntent::VersionSet {
                    generation,
                    result: port.set_version(name, version).await,
                })
            }),
            VersionEffect::Acknowledge { name, generation } => Box::pin(async move {
                Some(VersionIntent::Acknowledged {
                    generation,
                    result: port.acknowledge(name).await,
                })
            }),
        }
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests;

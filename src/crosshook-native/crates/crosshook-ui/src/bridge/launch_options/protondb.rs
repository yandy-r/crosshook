//! The ProtonDB guidance of the Environment sub-tab: the lookup and the
//! smart suggestions (`ProtonDbService`), accepting one
//! (`ProfileWriter::accept_protondb_suggestion`, which re-validates the
//! suggestion at write time and never trusts the cached data), dismissing
//! one, and the optimization catalog's env pairs that "Apply Suggested Env
//! Vars" routes to optimizations.
//!
//! Every call runs on the app runtime; errors reach the view sanitized.

use crosshook_app::bootstrap::BootstrappedApp;
use crosshook_core::protondb::AcceptSuggestionRequest;
use crosshook_view_model::launch::options::protondb::{
    Acceptance, CatalogEnvIndex, LookupResult, SuggestionSet,
};
use crosshook_view_model::ServiceError;

use super::super::call::LocalFuture;
use super::super::profile_editor::ProfileBase;
use super::super::session::run_on;
use super::super::Session;

/// The ProtonDB calls the Environment sub-tab's guidance card makes.
pub trait ProtonDbPort: 'static {
    /// ProtonDB's data for Steam App ID `app_id` (core's six-hour cache and
    /// stale fallback; `force` skips the fresh cache).
    fn lookup(
        &self,
        app_id: String,
        force: bool,
    ) -> LocalFuture<Result<LookupResult, ServiceError>>;
    /// The smart suggestions for profile `name` and `app_id`.
    fn suggestions(
        &self,
        app_id: String,
        name: String,
    ) -> LocalFuture<Result<SuggestionSet, ServiceError>>;
    /// Writes `acceptance` to profile `name` (re-validated in the service).
    fn accept(&self, name: String, acceptance: Acceptance)
        -> LocalFuture<Result<(), ServiceError>>;
    /// Keeps suggestion `key` dismissed for profile `name` and `app_id`.
    fn dismiss(
        &self,
        name: String,
        app_id: String,
        key: String,
    ) -> LocalFuture<Result<(), ServiceError>>;
    /// The env pairs of every optimization catalog entry (`None` when the
    /// app could not run the call).
    fn catalog_env_index(&self) -> LocalFuture<Option<CatalogEnvIndex>>;
}

/// The optimizations profile `base` enables (`launch.optimizations`).
#[must_use]
pub fn enabled_option_ids(base: &ProfileBase) -> Vec<String> {
    base.0.launch.optimizations.enabled_option_ids.clone()
}

/// The ProtonDB port over the bootstrapped app.
#[derive(Clone)]
pub struct AppProtonDb {
    app: BootstrappedApp,
}

impl AppProtonDb {
    /// A port over the session's app.
    pub fn new(session: &Session) -> Self {
        Self {
            app: session.app().clone(),
        }
    }

    /// A port over a test fixture's app.
    #[cfg(feature = "test-support")]
    pub fn for_fixture(fixture: &super::super::fixture::FixtureApp) -> Self {
        Self {
            app: fixture.app().clone(),
        }
    }
}

impl ProtonDbPort for AppProtonDb {
    fn lookup(
        &self,
        app_id: String,
        force: bool,
    ) -> LocalFuture<Result<LookupResult, ServiceError>> {
        let app = self.app.clone();
        let work = run_on(&self.app, async move {
            app.services()
                .protondb
                .lookup(app_id, force)
                .await
                .map(Into::into)
                .map_err(ServiceError::from)
        });
        Box::pin(async move { work.await? })
    }

    fn suggestions(
        &self,
        app_id: String,
        name: String,
    ) -> LocalFuture<Result<SuggestionSet, ServiceError>> {
        let app = self.app.clone();
        let work = run_on(&self.app, async move {
            app.services()
                .protondb
                .suggestions(app_id, name, false)
                .await
                .map(Into::into)
                .map_err(ServiceError::from)
        });
        Box::pin(async move { work.await? })
    }

    fn accept(
        &self,
        name: String,
        acceptance: Acceptance,
    ) -> LocalFuture<Result<(), ServiceError>> {
        let app = self.app.clone();
        let request = match acceptance {
            Acceptance::Catalog { entry_id } => AcceptSuggestionRequest::Catalog {
                profile_name: name,
                catalog_entry_id: entry_id,
            },
            Acceptance::EnvVar { key, value } => AcceptSuggestionRequest::EnvVar {
                profile_name: name,
                env_key: key,
                env_value: value,
            },
        };
        let work = run_on(&self.app, async move {
            app.services()
                .profiles
                .accept_protondb_suggestion(request)
                .await
                .map(|_| ())
                .map_err(ServiceError::from)
        });
        Box::pin(async move { work.await? })
    }

    fn dismiss(
        &self,
        name: String,
        app_id: String,
        key: String,
    ) -> LocalFuture<Result<(), ServiceError>> {
        let app = self.app.clone();
        let work = run_on(&self.app, async move {
            app.services()
                .protondb
                .dismiss_suggestion(name, app_id, key)
                .await
                .map_err(ServiceError::from)
        });
        Box::pin(async move { work.await? })
    }

    fn catalog_env_index(&self) -> LocalFuture<Option<CatalogEnvIndex>> {
        let app = self.app.clone();
        let work = run_on(&self.app, async move {
            let catalog = app.services().catalog.optimization_catalog().await;
            CatalogEnvIndex::new(catalog.entries.into_iter().map(|entry| {
                let pairs = entry
                    .env
                    .into_iter()
                    .map(|[key, value]| (key, value))
                    .collect();
                (entry.id, pairs)
            }))
        });
        Box::pin(async move { work.await.ok() })
    }
}

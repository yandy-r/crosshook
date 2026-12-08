//! [`AppProtonManager`]: the production [`ProtonManagerPort`] over
//! `crosshook-app`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use crosshook_app::bootstrap::BootstrappedApp;
use crosshook_app::presenter::display_path_tilde;
use crosshook_app::services::protonup::InstallOwner;
use crosshook_app::AppError;
use crosshook_core::protonup::install_root::{InstallRootCandidate, InstallRootKind};
use crosshook_core::protonup::providers::{
    ChecksumKind as CoreChecksum, ProtonUpProviderDescriptor,
};
use crosshook_core::protonup::{
    ProtonUpAvailableVersion, ProtonUpCatalogResponse, ProtonUpInstallRequest,
};
use crosshook_view_model::proton_manager::migration::{
    BatchSummary, MigrationRequest, MigrationScan, RowOutcome,
};
use crosshook_view_model::proton_manager::{
    CatalogPage, CatalogVersion, ChecksumKind, InstallRoot, InstalledTool, ProviderInfo, RootKind,
    UninstallPlan, VersionKey,
};
use crosshook_view_model::ServiceError;

use super::{ProgressFeed, ProtonDefaults, ProtonManagerPort};
use crate::bridge::call::LocalFuture;
use crate::bridge::session::run_on;
use crate::bridge::Session;

/// The install owner of this process's window: cancel is honoured only for
/// installs it started (one native window, one owner).
const NATIVE_OWNER: &str = "native-main";

/// Refusal when a row is not in the catalog this page last fetched.
pub(super) const NOT_IN_CATALOG: &str =
    "This release is not in the current catalog. Refresh the catalog and try again.";

/// The production port. It keeps the catalog entries it last fetched, so an
/// install sends the service's own entry for the chosen row.
#[derive(Clone)]
pub struct AppProtonManager {
    pub(super) app: BootstrappedApp,
    entries: Rc<RefCell<HashMap<VersionKey, ProtonUpAvailableVersion>>>,
    /// The Steam client root installs are discovered from; `None` (production) lets the service
    /// resolve it, as Classic's `list_proton_installs` without `steamClientInstallPath`.
    steam_root: Option<String>,
}

impl AppProtonManager {
    /// A port over the session's app.
    pub fn new(session: &Session) -> Self {
        Self {
            app: session.app().clone(),
            entries: Rc::default(),
            steam_root: None,
        }
    }

    /// A port over a test fixture's app.
    #[cfg(feature = "test-support")]
    pub fn for_fixture(fixture: &crate::bridge::fixture::FixtureApp) -> Self {
        Self {
            app: fixture.app().clone(),
            entries: Rc::default(),
            steam_root: None,
        }
    }

    /// A port over a test fixture's app that discovers installs under the fixture Steam
    /// library at `steam_root` (Classic's `steamClientInstallPath`).
    #[cfg(feature = "test-support")]
    pub fn for_fixture_steam(
        fixture: &crate::bridge::fixture::FixtureApp,
        steam_root: &std::path::Path,
    ) -> Self {
        Self {
            steam_root: Some(steam_root.to_string_lossy().into_owned()),
            ..Self::for_fixture(fixture)
        }
    }

    pub(super) fn run<T: Send + 'static>(
        &self,
        work: impl std::future::Future<Output = Result<T, AppError>> + Send + 'static,
    ) -> LocalFuture<Result<T, ServiceError>> {
        let spawned = run_on(&self.app, work);
        Box::pin(async move { Ok(spawned.await??) })
    }
}

impl ProtonManagerPort for AppProtonManager {
    fn defaults(&self) -> LocalFuture<Result<ProtonDefaults, ServiceError>> {
        let settings = self.app.services().settings.clone();
        self.run(async move {
            let snapshot = settings.load().await?;
            Ok(ProtonDefaults {
                provider: snapshot.data.protonup_default_provider,
                root: snapshot.data.protonup_default_install_root,
            })
        })
    }

    fn providers(&self) -> LocalFuture<Vec<ProviderInfo>> {
        let providers = self.app.services().protonup.list_providers();
        Box::pin(async move { providers.into_iter().map(provider_info).collect() })
    }

    fn roots(&self) -> LocalFuture<Result<Vec<InstallRoot>, ServiceError>> {
        let service = self.app.services().protonup.clone();
        self.run(async move {
            let roots = service.resolve_install_roots(None).await?;
            Ok(roots.into_iter().map(install_root).collect())
        })
    }

    fn installs(&self) -> LocalFuture<Result<Vec<InstalledTool>, ServiceError>> {
        let steam = self.app.services().steam.clone();
        let steam_root = self.steam_root.clone();
        self.run(async move {
            let installs = steam.list_proton_installs(steam_root).await?;
            Ok(installs
                .into_iter()
                .map(|install| {
                    let path = install.path.to_string_lossy().into_owned();
                    InstalledTool {
                        name: install.name,
                        display: display_path_tilde(&path),
                        path,
                        is_official: install.is_official,
                    }
                })
                .collect())
        })
    }

    fn catalog(
        &self,
        provider: String,
        force_refresh: bool,
    ) -> LocalFuture<Result<CatalogPage, ServiceError>> {
        let service = self.app.services().protonup.clone();
        let work = self.run(async move {
            service
                .list_available_versions(Some(provider), force_refresh)
                .await
        });
        let entries = self.entries.clone();
        Box::pin(async move {
            let response = work.await?;
            Ok(remember(&mut entries.borrow_mut(), response))
        })
    }

    fn start_install(
        &self,
        key: VersionKey,
        root: String,
    ) -> LocalFuture<Result<(String, ProgressFeed), ServiceError>> {
        let Some(entry) = self.entries.borrow().get(&key).cloned() else {
            return Box::pin(async { Err(ServiceError::validation("version", NOT_IN_CATALOG)) });
        };
        let service = self.app.services().protonup.clone();
        let work = self.run(async move {
            let request = ProtonUpInstallRequest {
                provider: entry.provider.clone(),
                version: entry.version.clone(),
                target_root: root,
                force: false,
            };
            service
                .start_install(InstallOwner::new(NATIVE_OWNER), request, entry)
                .await
        });
        Box::pin(async move {
            let start = work.await?;
            Ok((start.op_id, ProgressFeed::live(start.progress)))
        })
    }

    fn cancel(&self, op_id: String) -> LocalFuture<Result<(), ServiceError>> {
        let result = self
            .app
            .services()
            .protonup
            .cancel_install(&InstallOwner::new(NATIVE_OWNER), &op_id)
            .map_err(|error| ServiceError::from(&error));
        Box::pin(async move { result })
    }

    fn plan_uninstall(&self, path: String) -> LocalFuture<Result<UninstallPlan, ServiceError>> {
        let call = self.uninstall_call(path, true);
        Box::pin(async move {
            Ok(UninstallPlan {
                conflicting_app_ids: call.await?,
            })
        })
    }

    fn uninstall(&self, path: String) -> LocalFuture<Result<(), ServiceError>> {
        let call = self.uninstall_call(path, false);
        Box::pin(async move { call.await.map(drop) })
    }

    fn migration_scan(&self) -> LocalFuture<Result<MigrationScan, ServiceError>> {
        self.scan_migrations()
    }

    fn migration_apply(
        &self,
        request: MigrationRequest,
    ) -> LocalFuture<Result<RowOutcome, ServiceError>> {
        self.apply_migration(request)
    }

    fn migration_apply_batch(
        &self,
        requests: Vec<MigrationRequest>,
    ) -> LocalFuture<Result<BatchSummary, ServiceError>> {
        self.apply_migration_batch(requests)
    }
}

impl AppProtonManager {
    /// Plans (`plan`) or performs the removal of the tool at `path`. Only the tool path is
    /// sent, never a Steam root, so the service derives its authority from the roots it
    /// discovered itself. Resolves to the conflicting Steam app ids.
    fn uninstall_call(
        &self,
        path: String,
        plan: bool,
    ) -> LocalFuture<Result<Vec<String>, ServiceError>> {
        let service = self.app.services().protonup.clone();
        let work = self.run(async move {
            Ok(if plan {
                let response = service.plan_uninstall(path, None).await?;
                (
                    response.success,
                    response.conflicting_app_ids,
                    response.error_message,
                )
            } else {
                let response = service.uninstall(path, None).await?;
                (
                    response.success,
                    response.conflicting_app_ids,
                    response.error_message,
                )
            })
        });
        Box::pin(async move {
            let (success, ids, error) = work.await?;
            if success {
                Ok(ids)
            } else {
                Err(ServiceError::validation(
                    "tool_path",
                    error.unwrap_or_else(|| UNINSTALL_FAILED.to_owned()),
                ))
            }
        })
    }
}

/// Fallback text when a refusal carries none.
const UNINSTALL_FAILED: &str = "Uninstall failed.";

/// Keeps the response's entries for installs and returns the view's page.
fn remember(
    entries: &mut HashMap<VersionKey, ProtonUpAvailableVersion>,
    response: ProtonUpCatalogResponse,
) -> CatalogPage {
    let versions = response
        .versions
        .into_iter()
        .map(|entry| {
            let key = VersionKey::new(entry.provider.clone(), entry.version.clone());
            let version = CatalogVersion {
                key: key.clone(),
                published_at: entry.published_at.clone(),
                asset_size: entry.asset_size,
            };
            entries.insert(key, entry);
            version
        })
        .collect();
    CatalogPage {
        versions,
        stale: response.cache.stale,
        offline: response.cache.offline,
    }
}

fn provider_info(descriptor: ProtonUpProviderDescriptor) -> ProviderInfo {
    ProviderInfo {
        id: descriptor.id,
        display_name: descriptor.display_name,
        supports_install: descriptor.supports_install,
        checksum: match descriptor.checksum_kind {
            CoreChecksum::Sha512Sidecar => ChecksumKind::Sha512Sidecar,
            CoreChecksum::Sha256Manifest => ChecksumKind::Sha256Manifest,
            CoreChecksum::None => ChecksumKind::None,
        },
    }
}

fn install_root(candidate: InstallRootCandidate) -> InstallRoot {
    let path = candidate.path.to_string_lossy().into_owned();
    InstallRoot {
        kind: match candidate.kind {
            InstallRootKind::NativeSteam => RootKind::NativeSteam,
            InstallRootKind::FlatpakSteam => RootKind::FlatpakSteam,
        },
        display: display_path_tilde(&path),
        path,
        writable: candidate.writable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(provider: &str, version: &str) -> ProtonUpAvailableVersion {
        ProtonUpAvailableVersion {
            provider: provider.into(),
            version: version.into(),
            release_url: None,
            download_url: Some(format!("https://example.invalid/{version}.tar.gz")),
            checksum_url: None,
            checksum_kind: None,
            asset_size: Some(7),
            published_at: Some("2025-01-01T00:00:00Z".into()),
        }
    }

    #[test]
    fn remember_keeps_the_exact_entry_and_hides_urls_from_the_view() {
        let mut entries = HashMap::new();
        let page = remember(
            &mut entries,
            ProtonUpCatalogResponse {
                versions: vec![entry("ge-proton", "GE-Proton10-1")],
                cache: crosshook_core::protonup::ProtonUpCacheMeta {
                    stale: true,
                    offline: false,
                    fetched_at: None,
                    expires_at: None,
                },
            },
        );
        let key = VersionKey::new("ge-proton", "GE-Proton10-1");
        assert_eq!(page.versions[0].key, key);
        assert!(page.stale && !page.offline);
        assert_eq!(
            entries[&key].download_url.as_deref(),
            Some("https://example.invalid/GE-Proton10-1.tar.gz")
        );
    }
}

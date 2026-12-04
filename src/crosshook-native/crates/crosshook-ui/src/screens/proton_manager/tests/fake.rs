//! The fake Proton Manager port behind the page tests: scripted catalogs,
//! installs, uninstalls and migration scans, each call recorded in [`Backend`].

use std::cell::RefCell;
use std::future::ready;
use std::rc::Rc;

use crosshook_view_model::proton_manager::migration::{
    BatchSummary, MigrationRequest, MigrationScan, RowOutcome, Suggestion,
};
use crosshook_view_model::proton_manager::{
    CatalogPage, CatalogVersion, ChecksumKind, InstallProgress, InstallRoot, InstalledTool,
    ProviderInfo, RootKind, UninstallPlan, VersionKey,
};
use crosshook_view_model::ServiceError;
use tokio::sync::mpsc::UnboundedSender;

use crate::bridge::{LocalFuture, ProgressFeed, ProtonDefaults, ProtonManagerPort};

#[derive(Default)]
pub(in crate::screens::proton_manager) struct Backend {
    pub(in crate::screens::proton_manager) catalog_loads: Vec<(String, bool)>,
    pub(in crate::screens::proton_manager) installs: Vec<(VersionKey, String)>,
    pub(in crate::screens::proton_manager) cancels: Vec<String>,
    pub(in crate::screens::proton_manager) cancel_answer: Option<ServiceError>,
    pub(in crate::screens::proton_manager) refuse_install: Option<ServiceError>,
    /// The test's end of each started install's feed.
    pub(in crate::screens::proton_manager) feeds: Vec<UnboundedSender<InstallProgress>>,
    pub(in crate::screens::proton_manager) installed: Vec<InstalledTool>,
    pub(in crate::screens::proton_manager) plans: Vec<String>,
    pub(in crate::screens::proton_manager) removals: Vec<String>,
    pub(in crate::screens::proton_manager) scans: usize,
    pub(in crate::screens::proton_manager) stale: Vec<Suggestion>,
    pub(in crate::screens::proton_manager) migrated: Vec<Vec<MigrationRequest>>,
    /// Refuses every uninstall plan with this error.
    pub(in crate::screens::proton_manager) refuse_plan: Option<ServiceError>,
    /// Refuses every removal with this error (the request is still recorded in `removals`; the
    /// tool stays installed).
    pub(in crate::screens::proton_manager) refuse_uninstall: Option<ServiceError>,
    /// Fails every single-row migration apply with this error.
    pub(in crate::screens::proton_manager) refuse_migration: Option<ServiceError>,
    /// The install roots to offer instead of the one writable Steam root.
    pub(in crate::screens::proton_manager) roots: Option<Vec<InstallRoot>>,
}

#[derive(Clone, Default)]
pub(in crate::screens::proton_manager) struct Fake(
    pub(in crate::screens::proton_manager) Rc<RefCell<Backend>>,
);

impl ProtonManagerPort for Fake {
    fn defaults(&self) -> LocalFuture<Result<ProtonDefaults, ServiceError>> {
        Box::pin(ready(Ok(ProtonDefaults::default())))
    }
    fn providers(&self) -> LocalFuture<Vec<ProviderInfo>> {
        Box::pin(ready(vec![
            ProviderInfo {
                id: "ge-proton".into(),
                display_name: "GE-Proton".into(),
                supports_install: true,
                checksum: ChecksumKind::Sha512Sidecar,
            },
            ProviderInfo {
                id: "proton-cachyos".into(),
                display_name: "Proton-CachyOS".into(),
                supports_install: true,
                checksum: ChecksumKind::Sha256Manifest,
            },
        ]))
    }
    fn roots(&self) -> LocalFuture<Result<Vec<InstallRoot>, ServiceError>> {
        let roots = self.0.borrow().roots.clone().unwrap_or_else(|| {
            vec![InstallRoot {
                kind: RootKind::NativeSteam,
                path: "/home/u/.steam/root/compatibilitytools.d".into(),
                display: "~/.steam/root/compatibilitytools.d".into(),
                writable: true,
            }]
        });
        Box::pin(ready(Ok(roots)))
    }
    fn installs(&self) -> LocalFuture<Result<Vec<InstalledTool>, ServiceError>> {
        Box::pin(ready(Ok(self.0.borrow().installed.clone())))
    }
    fn catalog(
        &self,
        provider: String,
        force: bool,
    ) -> LocalFuture<Result<CatalogPage, ServiceError>> {
        self.0
            .borrow_mut()
            .catalog_loads
            .push((provider.clone(), force));
        // Built when the future is polled, like the production port's off-thread work, so it is
        // not charged to the UI update that dispatched the effect.
        Box::pin(async move {
            let versions = (0..300)
                .map(|n| CatalogVersion {
                    key: VersionKey::new(provider.clone(), format!("{provider}-{n:03}")),
                    published_at: Some(format!("2025-01-01T00:{:02}:{:02}Z", n / 60, n % 60)),
                    asset_size: Some(500 << 20),
                })
                .collect();
            Ok(CatalogPage {
                versions,
                stale: false,
                offline: false,
            })
        })
    }
    fn start_install(
        &self,
        key: VersionKey,
        root: String,
    ) -> LocalFuture<Result<(String, ProgressFeed), ServiceError>> {
        let mut backend = self.0.borrow_mut();
        if let Some(error) = backend.refuse_install.clone() {
            return Box::pin(ready(Err(error)));
        }
        backend.installs.push((key.clone(), root));
        let (tx, feed) = ProgressFeed::scripted();
        backend.feeds.push(tx);
        Box::pin(ready(Ok((format!("op-{}", backend.feeds.len()), feed))))
    }
    fn cancel(&self, op_id: String) -> LocalFuture<Result<(), ServiceError>> {
        let mut backend = self.0.borrow_mut();
        backend.cancels.push(op_id);
        let answer = backend.cancel_answer.clone().map_or(Ok(()), Err);
        Box::pin(ready(answer))
    }
    fn plan_uninstall(&self, path: String) -> LocalFuture<Result<UninstallPlan, ServiceError>> {
        let mut backend = self.0.borrow_mut();
        backend.plans.push(path);
        if let Some(error) = backend.refuse_plan.clone() {
            return Box::pin(ready(Err(error)));
        }
        Box::pin(ready(Ok(UninstallPlan {
            conflicting_app_ids: vec!["620".into()],
        })))
    }
    fn migration_scan(&self) -> LocalFuture<Result<MigrationScan, ServiceError>> {
        let mut backend = self.0.borrow_mut();
        backend.scans += 1;
        Box::pin(ready(Ok(MigrationScan {
            suggestions: backend.stale.clone(),
            unmatched: Vec::new(),
        })))
    }
    fn migration_apply(
        &self,
        request: MigrationRequest,
    ) -> LocalFuture<Result<RowOutcome, ServiceError>> {
        let mut backend = self.0.borrow_mut();
        if let Some(error) = backend.refuse_migration.clone() {
            backend.migrated.push(vec![request]);
            return Box::pin(ready(Err(error)));
        }
        backend
            .stale
            .retain(|s| s.profile_name != request.profile_name);
        backend.migrated.push(vec![request]);
        Box::pin(ready(Ok(RowOutcome::Applied)))
    }
    fn migration_apply_batch(
        &self,
        requests: Vec<MigrationRequest>,
    ) -> LocalFuture<Result<BatchSummary, ServiceError>> {
        let mut backend = self.0.borrow_mut();
        backend
            .stale
            .retain(|s| !requests.iter().any(|r| r.profile_name == s.profile_name));
        let applied = requests.len();
        backend.migrated.push(requests);
        Box::pin(ready(Ok(BatchSummary {
            applied,
            ..BatchSummary::default()
        })))
    }
    fn uninstall(&self, path: String) -> LocalFuture<Result<(), ServiceError>> {
        let mut backend = self.0.borrow_mut();
        backend.removals.push(path.clone());
        if let Some(error) = backend.refuse_uninstall.clone() {
            return Box::pin(ready(Err(error)));
        }
        backend.installed.retain(|tool| tool.path != path);
        Box::pin(ready(Ok(())))
    }
}

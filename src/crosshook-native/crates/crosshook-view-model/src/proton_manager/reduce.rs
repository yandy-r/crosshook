//! [`ProtonManagerViewModel::reduce`].

use std::mem::discriminant;

use super::select::sort_by_published_desc;
use super::{
    ActiveInstall, Banner, CatalogPage, InstallPhase, InstallProgress, LoadState,
    ProtonManagerEffect as Effect, ProtonManagerIntent as Intent, ProtonManagerViewModel,
    VersionKey,
};
use crate::{ServiceError, ServiceErrorKind, ViewModel};

/// Shown when no install root accepts writes.
pub const NO_WRITABLE_ROOT: &str = "No writable install root available.";
/// Shown when the catalog is cached because CrossHook is offline.
pub const OFFLINE_INSTALLS: &str =
    "Offline: installs are disabled until the catalog can be refreshed.";
/// Shown when a progress stream ends without a final phase.
pub const STREAM_LOST: &str = "The install stopped reporting progress.";

impl ViewModel for ProtonManagerViewModel {
    type Intent = Intent;
    type Effect = Effect;

    fn reduce(&mut self, intent: Intent) -> Vec<Effect> {
        match intent {
            Intent::Mount => vec![
                Effect::LoadDefaults,
                Effect::LoadProviders,
                Effect::LoadRoots,
                Effect::LoadInstalls,
            ],
            Intent::Reload => {
                self.banners
                    .retain(|banner| !matches!(banner, Banner::LoadFailed(_)));
                vec![
                    Effect::LoadProviders,
                    Effect::LoadRoots,
                    Effect::LoadInstalls,
                ]
            }
            Intent::DefaultsLoaded { provider, root } => self.defaults_loaded(provider, root),
            Intent::ProvidersLoaded(providers) => {
                self.providers = providers;
                self.providers_seen = true;
                self.load = LoadState::Loaded;
                self.apply_default_provider();
                vec![self.load_catalog(false)]
            }
            Intent::RootsLoaded(result) => {
                self.roots = self.loaded(result);
                Vec::new()
            }
            Intent::InstallsLoaded(result) => {
                self.installs = self.loaded(result);
                Vec::new()
            }
            Intent::CatalogLoaded { generation, pages } => {
                if generation == self.catalog_generation {
                    self.catalog_loaded(pages);
                }
                Vec::new()
            }
            Intent::SelectProvider(provider) => {
                let known = provider
                    .as_deref()
                    .is_none_or(|id| self.providers.iter().any(|p| p.id == id));
                if !known || provider == self.selected_provider {
                    return Vec::new();
                }
                self.provider_picked = true;
                self.selected_provider = provider;
                vec![self.load_catalog(false)]
            }
            Intent::SelectRoot(path) => {
                if self.roots.iter().any(|r| r.path == path && r.writable) {
                    self.selected_root = Some(path);
                }
                Vec::new()
            }
            Intent::RefreshCatalog => {
                if !self.providers_seen {
                    return Vec::new();
                }
                vec![self.load_catalog(true)]
            }
            Intent::Install(key) => self.install(key),
            Intent::InstallStarted { key, result } => {
                self.starting.retain(|k| *k != key);
                match result {
                    Ok(op_id) => self.active.push(ActiveInstall {
                        op_id,
                        key,
                        progress: None,
                        cancel_pending: false,
                    }),
                    Err(error) => self.set_banner(install_refusal(error)),
                }
                Vec::new()
            }
            Intent::Progress { op_id, progress } => self.progress(&op_id, progress),
            Intent::ProgressEnded(op_id) => {
                let lost = InstallProgress {
                    phase: InstallPhase::Failed,
                    bytes_done: 0,
                    bytes_total: None,
                    message: Some(STREAM_LOST.into()),
                };
                self.progress(&op_id, lost)
            }
            Intent::Cancel(op_id) => {
                let Some(card) = self.card_mut(&op_id) else {
                    return Vec::new();
                };
                if card.phase().is_terminal() || card.cancel_pending {
                    return Vec::new();
                }
                card.cancel_pending = true;
                self.banners.retain(|banner| {
                    !matches!(banner, Banner::NothingToCancel | Banner::CancelFailed(_))
                });
                vec![Effect::CancelInstall { op_id }]
            }
            Intent::CancelAnswered { op_id, result } => {
                if let Some(card) = self.card_mut(&op_id) {
                    card.cancel_pending = false;
                }
                match result {
                    Ok(()) => {}
                    Err(error) if error.kind == ServiceErrorKind::NotFound => {
                        self.set_banner(Banner::NothingToCancel);
                    }
                    Err(error) => self.set_banner(Banner::CancelFailed(error.message)),
                }
                Vec::new()
            }
            Intent::Migration(intent) => self
                .migration
                .reduce(intent)
                .into_iter()
                .map(Effect::Migration)
                .collect(),
            Intent::Uninstall(path) => self.request_uninstall(&path),
            Intent::UninstallPlanned { path, result } => self.uninstall_planned(&path, result),
            Intent::UninstallAnswered { path, confirmed } => {
                self.uninstall_answered(&path, confirmed)
            }
            Intent::Uninstalled { path, result } => self.uninstalled(&path, result),
            Intent::Dismiss(op_id) => {
                self.active
                    .retain(|card| card.op_id != op_id || !card.phase().is_terminal());
                Vec::new()
            }
        }
    }
}

impl ProtonManagerViewModel {
    fn defaults_loaded(&mut self, provider: String, root: String) -> Vec<Effect> {
        let provider = provider.trim();
        let root = root.trim();
        self.default_provider = (!provider.is_empty()).then(|| provider.to_owned());
        self.default_root = (!root.is_empty()).then(|| root.to_owned());
        if !self.providers_seen {
            return Vec::new();
        }
        let before = self.selected_provider.clone();
        self.apply_default_provider();
        if before == self.selected_provider {
            Vec::new()
        } else {
            vec![self.load_catalog(false)]
        }
    }

    /// Selects the stored default provider until the user picks one; drops a
    /// selection that is no longer registered.
    fn apply_default_provider(&mut self) {
        if !self.provider_picked {
            if let Some(default) = &self.default_provider {
                if self.providers.iter().any(|p| &p.id == default) {
                    self.selected_provider = Some(default.clone());
                }
            }
        }
        if let Some(selected) = &self.selected_provider {
            if !self.providers.iter().any(|p| &p.id == selected) {
                self.selected_provider = None;
            }
        }
    }

    fn load_catalog(&mut self, force_refresh: bool) -> Effect {
        self.catalog_generation += 1;
        self.catalog_loading = true;
        let providers = match &self.selected_provider {
            Some(id) => vec![id.clone()],
            None => self.providers.iter().map(|p| p.id.clone()).collect(),
        };
        Effect::LoadCatalog {
            providers,
            force_refresh,
            generation: self.catalog_generation,
        }
    }

    /// Merges the pages like Classic's All mode: a failed provider counts as
    /// an offline, empty page; the result is stale when any page is and
    /// offline only when every page is.
    fn catalog_loaded(&mut self, pages: Vec<(String, Result<CatalogPage, ServiceError>)>) {
        self.catalog_loading = false;
        let mut versions = Vec::new();
        let mut stale = false;
        let mut offline = !pages.is_empty();
        for (_, page) in pages {
            let page = page.unwrap_or(CatalogPage {
                offline: true,
                ..CatalogPage::default()
            });
            stale |= page.stale;
            offline &= page.offline;
            versions.extend(page.versions);
        }
        sort_by_published_desc(&mut versions);
        self.catalog = versions;
        self.stale = stale;
        self.offline = offline;
    }

    fn install(&mut self, key: VersionKey) -> Vec<Effect> {
        if self.is_installing(&key) {
            return Vec::new();
        }
        let installable = self.catalog.iter().any(|v| v.key == key)
            && self
                .providers
                .iter()
                .any(|p| p.id == key.provider && p.supports_install);
        if !installable {
            return Vec::new();
        }
        self.banners.retain(|banner| {
            !matches!(banner, Banner::InstallFailed(_) | Banner::InstallOffline(_))
        });
        if self.offline {
            self.set_banner(Banner::InstallOffline(OFFLINE_INSTALLS.into()));
            return Vec::new();
        }
        let Some(root) = self
            .effective_root()
            .filter(|root| root.writable)
            .map(|root| root.path.clone())
        else {
            self.set_banner(Banner::InstallFailed(NO_WRITABLE_ROOT.into()));
            return Vec::new();
        };
        self.starting.push(key.clone());
        vec![Effect::StartInstall { key, root }]
    }

    fn progress(&mut self, op_id: &str, progress: InstallProgress) -> Vec<Effect> {
        let Some(card) = self.card_mut(op_id) else {
            return Vec::new();
        };
        if card.phase().is_terminal() {
            return Vec::new();
        }
        let done = progress.phase == InstallPhase::Done;
        if progress.phase.is_terminal() {
            card.cancel_pending = false;
        }
        card.progress = Some(progress);
        // A finished install moves its row from Available to Installed.
        if done {
            vec![Effect::LoadInstalls]
        } else {
            Vec::new()
        }
    }

    fn card_mut(&mut self, op_id: &str) -> Option<&mut ActiveInstall> {
        self.active.iter_mut().find(|card| card.op_id == op_id)
    }

    /// The value of a load, or empty with a banner.
    fn loaded<T>(&mut self, result: Result<Vec<T>, ServiceError>) -> Vec<T> {
        result.unwrap_or_else(|error| {
            self.set_banner(Banner::LoadFailed(error.message));
            Vec::new()
        })
    }

    /// Shows `banner`, replacing one of the same kind.
    pub(super) fn set_banner(&mut self, banner: Banner) {
        self.banners
            .retain(|shown| discriminant(shown) != discriminant(&banner));
        self.banners.push(banner);
    }
}

/// The banner for a refused `start_install`: offline (`Unavailable`) is
/// called out; every text is the service's own path-free message.
fn install_refusal(error: ServiceError) -> Banner {
    match error.kind {
        ServiceErrorKind::Unavailable => Banner::InstallOffline(error.message),
        _ => Banner::InstallFailed(error.message),
    }
}

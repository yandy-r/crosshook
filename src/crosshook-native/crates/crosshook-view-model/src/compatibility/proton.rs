//! The Compatibility hub's Proton tab (Classic `ProtonVersionsPanel`): a catalog source toggle,
//! the cache line, the available releases with Install / Installed, and the installed tools.
//!
//! It is a thin layer over [`ProtonManagerViewModel`]: every service call is a
//! [`ProtonManagerEffect`] and every answer a [`ProtonManagerIntent`], so the panel installs
//! through the same supervised `protonup-install` job, the same backend-resolved install roots
//! and the same verified catalog entries as the Proton Manager page (never a URL or path of its
//! own). What it adds is Classic's panel behaviour:
//!
//! - the catalog source is GE-Proton or Proton-CachyOS (GE-Proton first), never All, whatever
//!   the stored Proton Manager default provider is;
//! - every catalog row is listed, the installed ones labelled, matched like Classic (the
//!   installed directory's tag and the release tag compared without punctuation or case);
//! - one install at a time (Classic disables every Install button while one runs);
//! - a failed catalog read shows its error, and an install's outcome stays until dismissed.
//!
//! Everything here is runtime-only.

use std::cmp::Ordering;

use crate::proton_manager::{
    classify_install_provider, normalize_install_to_tag, Banner, CatalogVersion, InstallPhase,
    InstallRoot, InstalledTool, ProtonManagerEffect, ProtonManagerIntent, ProtonManagerViewModel,
    VersionKey,
};
use crate::ViewModel;

/// Shown when the catalog is cached because CrossHook is offline.
pub const OFFLINE_LINE: &str = "Offline — showing cached versions.";
/// Shown when the cached catalog may be out of date.
pub const STALE_LINE: &str = "Showing stale cached versions. Refresh to update.";
/// Shown when no release is listed while offline.
pub const OFFLINE_EMPTY: &str =
    "Version catalog is unavailable offline. Connect to the internet and refresh.";
/// Shown when no release is listed.
pub const EMPTY: &str = "No versions available.";

/// A catalog source of the panel.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum CatalogSource {
    /// GloriousEggroll's builds.
    #[default]
    GeProton,
    /// CachyOS's builds.
    ProtonCachyos,
}

impl CatalogSource {
    /// The sources in toggle order.
    pub const ALL: [CatalogSource; 2] = [CatalogSource::GeProton, CatalogSource::ProtonCachyos];

    /// The provider id the catalog is read with.
    pub fn provider(self) -> &'static str {
        match self {
            CatalogSource::GeProton => "ge-proton",
            CatalogSource::ProtonCachyos => "proton-cachyos",
        }
    }

    /// The toggle and pill text.
    pub fn label(self) -> &'static str {
        match self {
            CatalogSource::GeProton => "GE-Proton",
            CatalogSource::ProtonCachyos => "Proton-CachyOS",
        }
    }
}

/// User and service input.
#[derive(Clone, Debug, PartialEq)]
pub enum ProtonVersionsIntent {
    /// The tab was first shown: load the defaults, providers, roots, installs and the catalog.
    Mount,
    /// Pick the catalog source.
    PickSource(CatalogSource),
    /// Read the catalog again from the network.
    Refresh,
    /// Install a catalog row.
    Install(VersionKey),
    /// Hide a finished install's outcome (by `op_id`).
    Dismiss(String),
    /// Hide the refused-install message.
    DismissRefusal,
    /// The route was entered again (or the app bus lagged): once mounted, read the providers,
    /// install roots, installed tools and the catalog again, as Classic's remount does.
    Reload,
    /// A service answer (or install progress), handled by the Proton Manager view-model.
    Service(ProtonManagerIntent),
}

/// A finished install's outcome (Classic's result line).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Outcome {
    /// The job id; [`ProtonVersionsIntent::Dismiss`] takes it.
    pub op_id: String,
    /// Whether it installed.
    pub success: bool,
    /// The line to show (path-free).
    pub text: String,
}

/// One listed release.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VersionRow<'a> {
    /// The release.
    pub version: &'a CatalogVersion,
    /// An installed tool matches it.
    pub installed: bool,
    /// This release is being installed: the progress text, else `None`.
    pub installing: Option<String>,
}

/// The Proton tab's state.
#[derive(Clone, Debug, Default)]
pub struct ProtonVersionsViewModel {
    manager: ProtonManagerViewModel,
    source: CatalogSource,
    mounted: bool,
    /// The stored install root default, re-sent when the source changes before the provider
    /// list arrives.
    default_root: String,
    catalog_error: Option<String>,
    refusal: Option<String>,
    /// Why the install roots (`[0]`) or installed tools (`[1]`) could not be read; a later
    /// successful read clears its own entry.
    load_errors: [Option<String>; 2],
    /// Releases that just finished installing, counted as installed only until the installed
    /// list is next read successfully (that read is then authoritative).
    just_installed: Vec<VersionKey>,
}

impl ViewModel for ProtonVersionsViewModel {
    type Intent = ProtonVersionsIntent;
    type Effect = ProtonManagerEffect;

    fn reduce(&mut self, intent: ProtonVersionsIntent) -> Vec<ProtonManagerEffect> {
        match intent {
            ProtonVersionsIntent::Mount => {
                if self.mounted {
                    return Vec::new();
                }
                self.mounted = true;
                // Seeded before the provider list can arrive, so the first catalog read is
                // already the panel's source (never All); the stored root default follows.
                self.manager.reduce(ProtonManagerIntent::DefaultsLoaded {
                    provider: self.source.provider().into(),
                    root: String::new(),
                });
                self.manager.reduce(ProtonManagerIntent::Mount)
            }
            ProtonVersionsIntent::PickSource(source) => self.pick(source),
            ProtonVersionsIntent::Refresh => {
                let effects = self.manager.reduce(ProtonManagerIntent::RefreshCatalog);
                if !effects.is_empty() {
                    self.catalog_error = None;
                }
                effects
            }
            ProtonVersionsIntent::Install(key) => self.install(key),
            ProtonVersionsIntent::Dismiss(op_id) => {
                self.manager.reduce(ProtonManagerIntent::Dismiss(op_id))
            }
            ProtonVersionsIntent::DismissRefusal => {
                self.refusal = None;
                Vec::new()
            }
            ProtonVersionsIntent::Reload => {
                if !self.mounted {
                    return Vec::new();
                }
                self.catalog_error = None;
                self.manager.reduce(ProtonManagerIntent::Reload)
            }
            ProtonVersionsIntent::Service(intent) => self.service(intent),
        }
    }
}

impl ProtonVersionsViewModel {
    fn pick(&mut self, source: CatalogSource) -> Vec<ProtonManagerEffect> {
        if source == self.source {
            return Vec::new();
        }
        self.source = source;
        self.catalog_error = None;
        if self.manager.providers().is_empty() {
            // The provider list has not arrived: the source becomes the default it applies.
            let root = self.default_root.clone();
            return self.manager.reduce(ProtonManagerIntent::DefaultsLoaded {
                provider: source.provider().into(),
                root,
            });
        }
        self.manager
            .reduce(ProtonManagerIntent::SelectProvider(Some(
                source.provider().into(),
            )))
    }

    fn install(&mut self, key: VersionKey) -> Vec<ProtonManagerEffect> {
        if self.manager.any_installing() {
            return Vec::new();
        }
        self.refusal = None;
        let before = self.manager.banners().to_vec();
        let effects = self.manager.reduce(ProtonManagerIntent::Install(key));
        // Only a banner this call raised is shown (never one already dismissed).
        if effects.is_empty() && self.manager.banners() != before.as_slice() {
            self.refusal = self.install_banner();
        }
        effects
    }

    fn service(&mut self, intent: ProtonManagerIntent) -> Vec<ProtonManagerEffect> {
        match intent {
            // The panel's source replaces the stored default provider; the root default stays.
            ProtonManagerIntent::DefaultsLoaded { root, .. } => {
                self.default_root.clone_from(&root);
                self.manager.reduce(ProtonManagerIntent::DefaultsLoaded {
                    provider: self.source.provider().into(),
                    root,
                })
            }
            ProtonManagerIntent::CatalogLoaded { generation, pages } => {
                let error = pages
                    .iter()
                    .find_map(|(_, page)| page.as_ref().err().map(|e| e.message.clone()));
                let was_loading = self.manager.catalog_loading();
                let effects = self
                    .manager
                    .reduce(ProtonManagerIntent::CatalogLoaded { generation, pages });
                // Only the answer the manager accepted (the newest request) sets the error.
                if was_loading && !self.manager.catalog_loading() {
                    self.catalog_error = error;
                }
                effects
            }
            ProtonManagerIntent::InstallStarted { key, result } => {
                let refused = result.is_err();
                let effects = self
                    .manager
                    .reduce(ProtonManagerIntent::InstallStarted { key, result });
                if refused {
                    self.refusal = self.install_banner();
                }
                effects
            }
            ProtonManagerIntent::RootsLoaded(result) => {
                self.load_errors[0] = result.as_ref().err().map(|e| e.message.clone());
                self.manager
                    .reduce(ProtonManagerIntent::RootsLoaded(result))
            }
            ProtonManagerIntent::InstallsLoaded(result) => {
                self.load_errors[1] = result.as_ref().err().map(|e| e.message.clone());
                if result.is_ok() {
                    self.just_installed.clear();
                }
                self.manager
                    .reduce(ProtonManagerIntent::InstallsLoaded(result))
            }
            ProtonManagerIntent::Progress { op_id, progress } => {
                let done = progress.phase == InstallPhase::Done;
                let key = self
                    .manager
                    .active_installs()
                    .iter()
                    .find(|card| card.op_id == op_id && !card.phase().is_terminal())
                    .map(|card| card.key.clone());
                if let (true, Some(key)) = (done, key) {
                    self.just_installed.push(key);
                }
                self.manager
                    .reduce(ProtonManagerIntent::Progress { op_id, progress })
            }
            other => self.manager.reduce(other),
        }
    }

    /// The newest install refusal banner of the manager, as Classic's failure line.
    fn install_banner(&self) -> Option<String> {
        self.manager
            .banners()
            .iter()
            .rev()
            .find_map(|banner| match banner {
                Banner::InstallFailed(message) | Banner::InstallOffline(message) => {
                    Some(format!("Install failed: {message}"))
                }
                _ => None,
            })
    }

    /// The Proton Manager view-model underneath (progress subscriptions follow its live ops).
    pub fn manager(&self) -> &ProtonManagerViewModel {
        &self.manager
    }

    /// Whether the tab has been shown (and loaded) once.
    pub fn mounted(&self) -> bool {
        self.mounted
    }

    /// The catalog source.
    pub fn source(&self) -> CatalogSource {
        self.source
    }

    /// Where installs go: the backend-resolved root the Proton Manager would use.
    pub fn target(&self) -> Option<&InstallRoot> {
        self.manager.effective_root()
    }

    /// Whether a catalog read is in flight.
    pub fn catalog_loading(&self) -> bool {
        self.manager.catalog_loading()
    }

    /// The cache line under the toggle, when there is one.
    pub fn cache_line(&self) -> Option<&'static str> {
        // A failed read is its own error line, not "offline" (the manager marks it offline).
        if self.catalog_error.is_some() {
            None
        } else if self.manager.offline() {
            Some(OFFLINE_LINE)
        } else if self.manager.catalog_stale() {
            Some(STALE_LINE)
        } else {
            None
        }
    }

    /// Why the catalog could not be read (the service's path-free text).
    pub fn catalog_error(&self) -> Option<&str> {
        self.catalog_error.as_deref()
    }

    /// Why the installed tools or install roots could not be read.
    pub fn load_errors(&self) -> impl Iterator<Item = &str> {
        self.load_errors.iter().flatten().map(String::as_str)
    }

    /// Why the last install did not start, until dismissed or the next install.
    pub fn refusal(&self) -> Option<&str> {
        self.refusal.as_deref()
    }

    /// Finished installs, oldest first.
    pub fn outcomes(&self) -> Vec<Outcome> {
        self.manager
            .active_installs()
            .iter()
            .filter_map(|card| {
                let (success, text) = match card.phase() {
                    InstallPhase::Done => (true, format!("Installed {}.", card.key.version)),
                    InstallPhase::Failed => {
                        let reason = card
                            .progress
                            .as_ref()
                            .and_then(|progress| progress.message.clone())
                            .unwrap_or_else(|| "unknown error".into());
                        (false, format!("Install failed: {reason}"))
                    }
                    InstallPhase::Cancelled => (false, "Install cancelled.".into()),
                    _ => return None,
                };
                Some(Outcome {
                    op_id: card.op_id.clone(),
                    success,
                    text,
                })
            })
            .collect()
    }

    /// The installed tools, ordered like Classic's `useProtonInstalls`: official first, then by
    /// name, then by path.
    pub fn installed(&self) -> Vec<&InstalledTool> {
        let mut tools: Vec<&InstalledTool> = self.manager.installs().iter().collect();
        tools.sort_by(|a, b| {
            b.is_official
                .cmp(&a.is_official)
                .then_with(|| compare_names(&a.name, &b.name))
                .then_with(|| a.path.cmp(&b.path))
        });
        tools
    }

    /// Every release of the source, newest first, with its installed and installing state.
    pub fn versions(&self) -> Vec<VersionRow<'_>> {
        let installed: Vec<String> = self
            .manager
            .installs()
            .iter()
            .map(|tool| {
                let provider = classify_install_provider(&tool.name);
                comparable(&normalize_install_to_tag(&tool.name, provider))
            })
            .collect();
        let live = self.manager.active_installs();
        // A finished install counts as installed until the installed list is read again, so the
        // row never offers Install in between; after that read the list alone decides.
        self.manager
            .catalog()
            .iter()
            .map(|version| VersionRow {
                version,
                installed: installed.contains(&comparable(&version.key.version))
                    || self.just_installed.contains(&version.key),
                installing: live
                    .iter()
                    .find(|card| card.key == version.key && !card.phase().is_terminal())
                    .map(|card| match &card.progress {
                        Some(progress) => progress.phase_label(),
                        None => "Installing…".into(),
                    })
                    .or_else(|| {
                        self.manager
                            .is_installing(&version.key)
                            .then(|| "Installing…".into())
                    }),
            })
            .collect()
    }

    /// Whether an Install button may start one now: no install running, an online catalog and
    /// a writable root.
    pub fn can_install(&self) -> bool {
        !self.manager.any_installing() && self.manager.can_install()
    }

    /// The Available section's meta text.
    pub fn available_meta(&self) -> String {
        if self.catalog_loading() {
            return "Loading…".into();
        }
        match self.manager.catalog().len() {
            1 => "1 version".into(),
            count => format!("{count} versions"),
        }
    }

    /// The empty line under Available, when nothing is listed and nothing is loading or failed.
    pub fn empty_line(&self) -> Option<&'static str> {
        let quiet = self.manager.catalog().is_empty()
            && !self.catalog_loading()
            && self.catalog_error.is_none();
        quiet.then(|| {
            if self.manager.offline() {
                OFFLINE_EMPTY
            } else {
                EMPTY
            }
        })
    }
}

/// Classic's `normalizeForComparison`: ASCII letters and digits only, lower case.
fn comparable(value: &str) -> String {
    value
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// `localeCompare` for tool names: case-insensitive first, then the raw text.
fn compare_names(a: &str, b: &str) -> Ordering {
    a.to_lowercase()
        .cmp(&b.to_lowercase())
        .then_with(|| a.cmp(b))
}

#[cfg(test)]
#[path = "proton_tests.rs"]
mod tests;

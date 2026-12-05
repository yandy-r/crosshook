//! Harness: tempdir settings, in-memory metadata, fake catalog/installer/roots
//! and gating helpers. Gating uses `Notify` and the job's cancel token, never
//! timing sleeps; no helper touches process environment.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use crosshook_core::community::{
    CommunityProfileIndex, CommunityProfileIndexEntry, CommunityProfileManifest,
    CommunityProfileMetadata, CommunityTapSubscription, CommunityTapSyncResult,
    CommunityTapSyncStatus, CommunityTapWorkspace,
};
use crosshook_core::metadata::MetadataStore;
use crosshook_core::profile::GameProfile;
use crosshook_core::protonup::install::InstallError;
use crosshook_core::protonup::install_root::{InstallRootCandidate, InstallRootKind};
use crosshook_core::protonup::progress::{Phase, ProgressEmitter};
use crosshook_core::protonup::{
    ProtonUpAvailableVersion, ProtonUpCacheMeta, ProtonUpCatalogResponse, ProtonUpInstallErrorKind,
    ProtonUpInstallRequest, ProtonUpInstallResult,
};
use crosshook_core::settings::SettingsStore;
use tempfile::TempDir;
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

use super::super::seams::{ProtonCatalogSource, ProtonInstaller, ProtonRootSource};
use super::super::{InstallOwner, ProtonUpService};
use crate::jobs::JobRegistry;
use crate::services::{BoxFuture, SteamService};

/// Catalog fake serving one response for every provider unless a
/// provider-specific one is set, and recording every call.
pub(super) struct FakeCatalog {
    response: Mutex<ProtonUpCatalogResponse>,
    /// Responses served only for the named provider id.
    by_provider: Mutex<HashMap<String, ProtonUpCatalogResponse>>,
    pub calls: AtomicUsize,
    /// `(provider_id, force_refresh, include_prereleases)` of the last call.
    pub last_args: Mutex<Option<(String, bool, bool)>>,
    /// The same tuple for every call, in order.
    pub args_log: Mutex<Vec<(String, bool, bool)>>,
}

impl FakeCatalog {
    pub(super) fn new(response: ProtonUpCatalogResponse) -> Self {
        Self {
            response: Mutex::new(response),
            by_provider: Mutex::new(HashMap::new()),
            calls: AtomicUsize::new(0),
            last_args: Mutex::new(None),
            args_log: Mutex::new(Vec::new()),
        }
    }

    /// Replaces the response served from now on.
    pub(super) fn set_response(&self, response: ProtonUpCatalogResponse) {
        *self.response.lock().unwrap_or_else(PoisonError::into_inner) = response;
    }

    /// Serves `response` for `provider` only; other providers keep the default.
    pub(super) fn set_provider_response(&self, provider: &str, response: ProtonUpCatalogResponse) {
        self.by_provider
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(provider.to_string(), response);
    }
}

impl ProtonCatalogSource for FakeCatalog {
    fn versions<'a>(
        &'a self,
        provider_id: &'a str,
        force_refresh: bool,
        include_prereleases: bool,
    ) -> BoxFuture<'a, ProtonUpCatalogResponse> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let args = (provider_id.to_string(), force_refresh, include_prereleases);
        *self
            .last_args
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(args.clone());
        self.args_log
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(args);
        let response = self
            .by_provider
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(provider_id)
            .cloned()
            .unwrap_or_else(|| {
                self.response
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .clone()
            });
        Box::pin(async move { response })
    }
}

/// How [`FakeInstaller`] behaves.
pub(super) enum Mode {
    /// Emits `Resolving`, then `Done`, and succeeds.
    Succeed,
    /// Returns `Err(Unknown("<tmp path>"))` without emitting a `Failed` phase.
    FailNoTerminal,
    /// Returns `Err(Cancelled)` without emitting a terminal phase.
    CancelNoTerminal,
    /// Returns `Ok(success: false)` without emitting a terminal phase.
    UnsuccessfulNoTerminal,
    /// Emits `Failed` with a tmp-path message, then returns `Err`.
    FailWithPathMessage,
    /// Emits `Resolving`, then waits. Notify → emits `Done` and succeeds;
    /// cancel token → emits `Cancelled` and returns `Err(Cancelled)`.
    Gated(Arc<Notify>),
}

/// Installer fake recording every request and catalog entry it was asked to
/// install. Like core, `force` removes `<target_root>/<version>` first.
pub(super) struct FakeInstaller {
    pub calls: AtomicUsize,
    pub seen: Mutex<Vec<ProtonUpAvailableVersion>>,
    pub requests: Mutex<Vec<ProtonUpInstallRequest>>,
    mode: Mode,
    tmp: PathBuf,
}

impl FakeInstaller {
    pub(super) fn new(mode: Mode, tmp: PathBuf) -> Self {
        Self {
            calls: AtomicUsize::new(0),
            seen: Mutex::new(Vec::new()),
            requests: Mutex::new(Vec::new()),
            mode,
            tmp,
        }
    }

    /// `target_root` of every request received so far.
    pub(super) fn target_roots(&self) -> Vec<String> {
        self.requests
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .map(|request| request.target_root.clone())
            .collect()
    }
}

fn emit(emitter: &Option<ProgressEmitter>, phase: Phase, message: Option<String>) {
    if let Some(emitter) = emitter {
        emitter.emit(phase, 0, None, message);
    }
}

fn success_result(tmp: &Path) -> ProtonUpInstallResult {
    ProtonUpInstallResult {
        success: true,
        installed_path: Some(tmp.join("installed").to_string_lossy().into_owned()),
        error_kind: None,
        error_message: None,
    }
}

impl ProtonInstaller for FakeInstaller {
    fn install<'a>(
        &'a self,
        request: &'a ProtonUpInstallRequest,
        version: &'a ProtonUpAvailableVersion,
        emitter: Option<ProgressEmitter>,
        cancel: Option<CancellationToken>,
    ) -> BoxFuture<'a, Result<ProtonUpInstallResult, InstallError>> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(version.clone());
        self.requests
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(request.clone());
        let target = Path::new(request.target_root.trim());
        if request.force && target.is_absolute() {
            let existing = target.join(&version.version);
            if existing.exists() {
                fs::remove_dir_all(&existing).unwrap();
            }
        }
        Box::pin(async move {
            match &self.mode {
                Mode::Succeed => {
                    emit(&emitter, Phase::Resolving, None);
                    emit(&emitter, Phase::Done, None);
                    Ok(success_result(&self.tmp))
                }
                Mode::FailNoTerminal => Err(InstallError::Unknown(
                    self.tmp.to_string_lossy().into_owned(),
                )),
                Mode::CancelNoTerminal => {
                    emit(&emitter, Phase::Resolving, None);
                    Err(InstallError::Cancelled)
                }
                Mode::UnsuccessfulNoTerminal => {
                    emit(&emitter, Phase::Resolving, None);
                    Ok(ProtonUpInstallResult {
                        success: false,
                        installed_path: None,
                        error_kind: Some(ProtonUpInstallErrorKind::Unknown),
                        error_message: Some(self.tmp.to_string_lossy().into_owned()),
                    })
                }
                Mode::FailWithPathMessage => {
                    let message = format!("failed at {}", self.tmp.display());
                    emit(&emitter, Phase::Failed, Some(message.clone()));
                    Err(InstallError::Unknown(message))
                }
                Mode::Gated(notify) => {
                    emit(&emitter, Phase::Resolving, None);
                    let cancelled = async {
                        match &cancel {
                            Some(token) => token.cancelled().await,
                            None => std::future::pending().await,
                        }
                    };
                    tokio::select! {
                        () = notify.notified() => {
                            emit(&emitter, Phase::Done, None);
                            Ok(success_result(&self.tmp))
                        }
                        () = cancelled => {
                            emit(&emitter, Phase::Cancelled, None);
                            Err(InstallError::Cancelled)
                        }
                    }
                }
            }
        })
    }
}

/// Root source fake with fixed trusted Steam roots. Like the core source it
/// derives `<steam_root>/compatibilitytools.d` from the Steam root it is
/// given, then lists its fixed candidates (a fixed candidate wins over a
/// derived one with the same path).
pub(super) struct FakeRoots {
    steam: Vec<PathBuf>,
    installs: Vec<InstallRootCandidate>,
}

impl FakeRoots {
    pub(super) fn new(steam: Vec<PathBuf>, installs: Vec<InstallRootCandidate>) -> Self {
        Self { steam, installs }
    }
}

impl ProtonRootSource for FakeRoots {
    fn steam_roots(&self) -> BoxFuture<'_, Vec<PathBuf>> {
        Box::pin(async move { self.steam.clone() })
    }

    fn install_roots(&self, steam_root: Option<&Path>) -> Vec<InstallRootCandidate> {
        let mut candidates = Vec::new();
        if let Some(steam_root) = steam_root {
            let derived = steam_root.join("compatibilitytools.d");
            if self.installs.iter().all(|fixed| fixed.path != derived) {
                candidates.push(native_root(derived));
            }
        }
        candidates.extend(self.installs.iter().cloned());
        candidates
    }
}

/// Writable native-Steam install root candidate at `path`.
pub(super) fn native_root(path: PathBuf) -> InstallRootCandidate {
    InstallRootCandidate {
        kind: InstallRootKind::NativeSteam,
        path,
        writable: true,
        reason: None,
    }
}

/// A service over tempdir stores and fakes, with handles to every fake.
pub(super) struct Harness {
    /// Keeps the tempdir alive for the harness lifetime.
    pub root: TempDir,
    pub service: ProtonUpService,
    pub jobs: JobRegistry,
    pub settings: SettingsStore,
    /// The in-memory store the service reads the community index from.
    pub metadata: MetadataStore,
    pub catalog: Arc<FakeCatalog>,
    pub installer: Arc<FakeInstaller>,
}

impl Harness {
    /// Harness with [`ge_catalog`], an installer in `mode` and a root source
    /// trusting `<root>/Steam` with its `compatibilitytools.d` as install root.
    pub(super) fn new(mode: Mode) -> Self {
        Self::with_jobs(mode, JobRegistry::default())
    }

    pub(super) fn with_jobs(mode: Mode, jobs: JobRegistry) -> Self {
        Self::build(mode, None, jobs)
    }

    /// Like [`Harness::new`] but with `roots` as the root source (built from
    /// the harness tempdir by `roots`).
    pub(super) fn with_roots(mode: Mode, roots: impl FnOnce(&Path) -> FakeRoots + 'static) -> Self {
        Self::build(mode, Some(Box::new(roots)), JobRegistry::default())
    }

    fn build(
        mode: Mode,
        roots: Option<Box<dyn FnOnce(&Path) -> FakeRoots>>,
        jobs: JobRegistry,
    ) -> Self {
        let root = tempfile::tempdir().unwrap();
        let settings = SettingsStore::with_base_path(root.path().join("config"));
        let metadata = MetadataStore::open_in_memory().unwrap();
        let steam = SteamService::new(metadata.clone(), settings.clone());
        let catalog = Arc::new(FakeCatalog::new(ge_catalog()));
        let installer = Arc::new(FakeInstaller::new(mode, root.path().to_path_buf()));
        let steam_root = root.path().join("Steam");
        fs::create_dir_all(steam_root.join("steamapps")).unwrap();
        let roots = match roots {
            Some(build) => build(root.path()),
            None => FakeRoots::new(vec![steam_root.clone()], Vec::new()),
        };
        let service = ProtonUpService::with_seams(
            metadata.clone(),
            settings.clone(),
            steam,
            jobs.clone(),
            catalog.clone(),
            installer.clone(),
            Arc::new(roots),
        );
        Self {
            root,
            service,
            jobs,
            settings,
            metadata,
            catalog,
            installer,
        }
    }

    /// Turns offline mode on in the harness settings.
    pub(super) fn with_offline(self) -> Self {
        let mut settings = self.settings.load().unwrap();
        settings.offline_mode = true;
        self.settings.save(&settings).unwrap();
        self
    }

    /// Indexes `(game_name, proton_version)` community rows the way a sync
    /// would, so `suggestion_for_game` can find them.
    pub(super) fn index_community_profiles(&self, profiles: &[(&str, &str)]) {
        const TAP_URL: &str = "https://example.invalid/tap.git";
        static SYNC: AtomicUsize = AtomicUsize::new(0);
        let entries = profiles
            .iter()
            .enumerate()
            .map(
                |(index, (game_name, proton_version))| CommunityProfileIndexEntry {
                    tap_url: TAP_URL.to_string(),
                    tap_branch: Some("main".to_string()),
                    tap_path: PathBuf::from("/tmp/tap"),
                    manifest_path: PathBuf::from(format!(
                        "/tmp/tap/profiles/{index}/community.json"
                    )),
                    relative_path: PathBuf::from(format!("profiles/{index}/community.json")),
                    manifest: CommunityProfileManifest::new(
                        CommunityProfileMetadata {
                            game_name: (*game_name).to_string(),
                            proton_version: (*proton_version).to_string(),
                            ..CommunityProfileMetadata::default()
                        },
                        GameProfile::default(),
                    ),
                },
            )
            .collect();
        let result = CommunityTapSyncResult {
            workspace: CommunityTapWorkspace {
                subscription: CommunityTapSubscription {
                    url: TAP_URL.to_string(),
                    branch: Some("main".to_string()),
                    ..CommunityTapSubscription::default()
                },
                local_path: PathBuf::from("/tmp/tap"),
            },
            status: CommunityTapSyncStatus::Updated,
            // A fresh watermark per call: an unchanged HEAD skips the re-index.
            head_commit: format!("{:0>40}", SYNC.fetch_add(1, Ordering::SeqCst)),
            index: CommunityProfileIndex {
                entries,
                ..CommunityProfileIndex::default()
            },
            from_cache: false,
            last_sync_at: None,
        };
        self.metadata.index_community_tap_result(&result).unwrap();
    }

    /// `<root>/Steam`, which contains `steamapps/`.
    pub(super) fn steam_root(&self) -> PathBuf {
        let path = self.root.path().join("Steam");
        fs::create_dir_all(path.join("steamapps")).unwrap();
        path
    }

    /// Creates `<root>/Steam/compatibilitytools.d/<name>/proton` and returns
    /// the path of that `proton` file (its parent is the tool directory).
    pub(super) fn make_tool(&self, name: &str) -> PathBuf {
        let dir = self.steam_root().join("compatibilitytools.d").join(name);
        fs::create_dir_all(&dir).unwrap();
        let proton = dir.join("proton");
        fs::write(&proton, b"#!/bin/sh\n").unwrap();
        proton
    }

    /// Asserts a request was rejected before anything was allocated: no
    /// installer call, no job and no owner-ledger entry.
    pub(super) fn assert_rejected(&self) {
        assert_eq!(self.installer.calls.load(Ordering::SeqCst), 0);
        assert_eq!(self.jobs.job_counts(), (0, 0));
        assert_eq!(self.service.owner_count(), 0);
    }
}

/// A catalog with one `GE-Proton9-21` entry (github.com URLs, sha512 sidecar).
pub(super) fn ge_catalog() -> ProtonUpCatalogResponse {
    ProtonUpCatalogResponse {
        versions: vec![ProtonUpAvailableVersion {
            provider: "ge-proton".to_string(),
            version: "GE-Proton9-21".to_string(),
            release_url: Some(
                "https://github.com/GloriousEggroll/proton-ge-custom/releases/tag/GE-Proton9-21"
                    .to_string(),
            ),
            download_url: Some(
                "https://github.com/GloriousEggroll/proton-ge-custom/releases/download/GE-Proton9-21/GE-Proton9-21.tar.gz"
                    .to_string(),
            ),
            checksum_url: Some(
                "https://github.com/GloriousEggroll/proton-ge-custom/releases/download/GE-Proton9-21/GE-Proton9-21.sha512sum"
                    .to_string(),
            ),
            checksum_kind: Some("sha512".to_string()),
            asset_size: Some(123_456),
            published_at: Some("2024-11-01T00:00:00Z".to_string()),
        }],
        cache: ProtonUpCacheMeta::default(),
    }
}

/// A catalog listing `versions` (exact strings) for `provider`; the fake
/// installer never reads the download metadata, so it stays empty.
pub(super) fn catalog_of(provider: &str, versions: &[&str]) -> ProtonUpCatalogResponse {
    ProtonUpCatalogResponse {
        versions: versions
            .iter()
            .map(|version| ProtonUpAvailableVersion {
                provider: provider.to_string(),
                version: (*version).to_string(),
                release_url: None,
                download_url: None,
                checksum_url: None,
                checksum_kind: None,
                asset_size: None,
                published_at: None,
            })
            .collect(),
        cache: ProtonUpCacheMeta::default(),
    }
}

/// An install request for `version` from the `ge-proton` provider.
pub(super) fn request(version: &str) -> ProtonUpInstallRequest {
    ProtonUpInstallRequest {
        provider: "ge-proton".to_string(),
        version: version.to_string(),
        target_root: String::new(),
        force: false,
    }
}

/// An [`InstallOwner`] for `label`.
pub(super) fn owner(label: &str) -> InstallOwner {
    InstallOwner::new(label)
}

/// Corrupts the harness settings file so `offline_mode` cannot be read.
pub(super) fn corrupt_settings(harness: &Harness) {
    let path = harness.settings.settings_path();
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, b"offline_mode = [not valid toml").unwrap();
}

/// Waits until every job has been finished and reaped (`job_counts() == (0, 0)`).
///
/// Yields to the scheduler instead of sleeping; panics after 10 seconds.
pub(super) async fn finished(jobs: &JobRegistry) {
    tokio::time::timeout(Duration::from_secs(10), async {
        while jobs.job_counts() != (0, 0) {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("jobs did not finish and reap within 10s");
}

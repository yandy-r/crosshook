//! Scripted editor service responses and file chooser for simulator tests.

use std::cell::RefCell;
use std::future::ready;
use std::rc::Rc;

use crosshook_view_model::launch::options::CapabilityStatus;
use crosshook_view_model::launch::preview::CsvCoverage;
use crosshook_view_model::profile::editor::{
    ArtKind, AutoPopulateResult, EditorContext, PickerSpec, ProtonInstallOption, ProtonSuggestion,
    SteamMetadataLookupResult, UmuPreference,
};
use crosshook_view_model::{ServiceError, ServiceErrorKind};
use tokio::sync::oneshot;

use crate::bridge::{
    FileChooser, LocalFuture, ProfileEditorArtHost, ProfileEditorPort, ProfileEditorTestProfile,
};

/// Every service call the editor made.
#[derive(Default)]
pub(in super::super) struct Log {
    pub(in super::super) imports: Vec<(String, ArtKind)>,
    pub(in super::super) fetches: Vec<(String, ArtKind)>,
    pub(in super::super) saves: usize,
    /// The last profile a save wrote.
    pub(in super::super) saved: Option<ProfileEditorTestProfile>,
    /// Capability snapshot reads (the Trainer gamescope gate).
    pub(in super::super) capability_reads: usize,
    /// Capability snapshot reads fail while set.
    pub(in super::super) capabilities_fail: bool,
    /// umu coverage checks: the app ids asked.
    pub(in super::super) coverage: Vec<String>,
    /// metadata lookups: the app ids asked.
    pub(in super::super) metadata: Vec<String>,
    /// suggestion lookups: `(game name, Steam root given)`.
    pub(in super::super) suggestions: Vec<(String, Option<String>)>,
    /// Proton versions an install was asked for.
    pub(in super::super) installs: Vec<String>,
    /// Proton install listings, in order.
    pub(in super::super) proton_lists: usize,
}

/// The scripted answers to the YAN-2690 hint lookups. Defaults hide every
/// extra: coverage `Found` (no note), no metadata (the bar), no suggestion
/// (the banner) and a successful install.
#[derive(Clone)]
struct Hints {
    coverage: Result<CsvCoverage, ServiceError>,
    metadata: Option<SteamMetadataLookupResult>,
    suggestion: Option<ProtonSuggestion>,
    install: Result<(), ServiceError>,
    /// Detected Proton installs every listing answers.
    installs: Vec<ProtonInstallOption>,
}

impl Default for Hints {
    fn default() -> Self {
        Self {
            coverage: Ok(CsvCoverage::Found),
            metadata: None,
            suggestion: None,
            install: Ok(()),
            installs: Vec::new(),
        }
    }
}

/// How the harness hosts the editor's overlays.
#[derive(Clone, Copy, Default)]
pub(in super::super) enum OverlaysHost {
    /// No handle passed (the bare editor).
    #[default]
    None,
    /// The editor owns and draws its overlays (a standalone workspace).
    Standalone,
    /// The editor gets the root view's handle (the embedded route).
    Embedded,
    /// The host embeds a group of section bodies, like Community adjustment.
    SectionGroup,
}

/// What one test scripts: the loaded context and profile, the cached
/// art per kind (`ArtKind::ALL` order), which is what `fetch_art` answers,
/// and the hint answers.
pub(in super::super) struct Script {
    context: EditorContext,
    profile: ProfileEditorTestProfile,
    cached: [Option<String>; 3],
    hints: Hints,
    pub(super) overlays: OverlaysHost,
}

impl Script {
    pub(in super::super) fn new(profile: ProfileEditorTestProfile) -> Self {
        Self {
            context: EditorContext {
                configured_steam_client_install_path: "/steam".to_owned(),
                discovered_steam_client_path: "/steam-default".to_owned(),
                has_writable_proton_install_root: true,
                trainer_types: Vec::new(),
                trainer_types_error: None,
                global_umu_preference: UmuPreference::Auto,
                offline_mode: false,
                has_steamgriddb_api_key: true,
                profile_names: Vec::new(),
            },
            profile,
            cached: [Some("/cache/cover.png".to_owned()), None, None],
            hints: Hints::default(),
            overlays: OverlaysHost::None,
        }
    }

    /// Offline mode and SteamGridDB key presence of the loaded context.
    pub(in super::super) fn context(mut self, offline: bool, key: bool) -> Self {
        self.context.offline_mode = offline;
        self.context.has_steamgriddb_api_key = key;
        self
    }

    /// Nothing is cached for any kind, so every fetch misses.
    pub(in super::super) fn fetch_miss(mut self) -> Self {
        self.cached = [None, None, None];
        self
    }

    /// The global runner of the loaded context (per-profile overrides win).
    pub(in super::super) fn global_runner(mut self, runner: UmuPreference) -> Self {
        self.context.global_umu_preference = runner;
        self
    }

    /// The existing profile names the context lists.
    pub(in super::super) fn names(mut self, names: &[&str]) -> Self {
        self.context.profile_names = names.iter().map(|name| (*name).to_owned()).collect();
        self
    }

    /// The umu coverage answer for every app id asked.
    pub(in super::super) fn coverage(mut self, coverage: CsvCoverage) -> Self {
        self.hints.coverage = Ok(coverage);
        self
    }

    /// The metadata lookup answer for every app id asked.
    pub(in super::super) fn metadata(mut self, lookup: SteamMetadataLookupResult) -> Self {
        self.hints.metadata = Some(lookup);
        self
    }

    /// The runtime suggestion answer for every game asked.
    pub(in super::super) fn suggestion(mut self, suggestion: ProtonSuggestion) -> Self {
        self.hints.suggestion = Some(suggestion);
        self
    }

    /// The install outcome.
    pub(in super::super) fn install(mut self, outcome: Result<(), ServiceError>) -> Self {
        self.hints.install = outcome;
        self
    }

    /// Detected Proton installs every listing answers.
    pub(in super::super) fn installs(mut self, installs: Vec<ProtonInstallOption>) -> Self {
        self.hints.installs = installs;
        self
    }

    /// No default Steam root in the context (none derived either, since the
    /// profile has no Steam prefix path).
    pub(in super::super) fn no_steam_root(mut self) -> Self {
        self.context.configured_steam_client_install_path.clear();
        self.context.discovered_steam_client_path.clear();
        self
    }

    /// The backend found no writable trusted Proton install root.
    pub(in super::super) fn no_writable_install_root(mut self) -> Self {
        self.context.has_writable_proton_install_root = false;
        self
    }

    /// How the editor gets an overlay host.
    pub(in super::super) fn overlays(mut self, host: OverlaysHost) -> Self {
        self.overlays = host;
        self
    }
}

/// A saved `proton_run` profile; `app_id` feeds automatic art, `cover` a custom file.
pub(in super::super) fn profile(app_id: &str, cover: &str) -> ProfileEditorTestProfile {
    let mut profile = crosshook_view_model::profile::editor::empty_profile();
    profile.game.name = "Alpha Quest".to_owned();
    profile.game.executable_path = "/games/alpha/alpha.exe".to_owned();
    profile.runtime.working_directory = "/games/alpha".to_owned();
    profile.runtime.steam_app_id = app_id.to_owned();
    profile.game.custom_cover_art_path = cover.to_owned();
    profile
}

fn cancelled() -> ServiceError {
    ServiceError::new(ServiceErrorKind::Cancelled, "dropped")
}

/// Answers every effect at once from the script and logs the service calls.
pub(super) struct FakePort {
    pub(super) script: Script,
    pub(super) log: Rc<RefCell<Log>>,
    pub(super) art: ProfileEditorArtHost,
    /// Installs waiting for the test's release while held.
    pub(super) install_gate: Rc<InstallGate>,
}

/// Holds installs so a test can observe the banner's installing state.
#[derive(Default)]
pub(in super::super) struct InstallGate {
    hold: std::cell::Cell<bool>,
    pending: RefCell<Vec<oneshot::Sender<()>>>,
}

impl InstallGate {
    /// Holds every later install until released.
    pub(in super::super) fn hold(&self, hold: bool) {
        self.hold.set(hold);
    }

    /// Installs waiting for a release.
    pub(in super::super) fn pending(&self) -> usize {
        self.pending.borrow().len()
    }

    /// Lets every held install finish with the scripted outcome.
    pub(in super::super) fn release(&self) {
        for reply in self.pending.borrow_mut().drain(..) {
            let _ = reply.send(());
        }
    }
}

impl ProfileEditorPort for FakePort {
    fn load_context(&self) -> LocalFuture<Result<EditorContext, ServiceError>> {
        Box::pin(ready(Ok(self.script.context.clone())))
    }

    fn load_profile(
        &self,
        _: String,
    ) -> LocalFuture<Result<ProfileEditorTestProfile, ServiceError>> {
        Box::pin(ready(Ok(self.script.profile.clone())))
    }

    fn list_proton_installs(
        &self,
        _: crosshook_view_model::profile::editor::SteamClientPathInput,
    ) -> LocalFuture<Result<Vec<ProtonInstallOption>, ServiceError>> {
        self.log.borrow_mut().proton_lists += 1;
        Box::pin(ready(Ok(self.script.hints.installs.clone())))
    }

    fn auto_populate(
        &self,
        _: String,
        _: crosshook_view_model::profile::editor::SteamClientPathInput,
    ) -> LocalFuture<Result<AutoPopulateResult, ServiceError>> {
        Box::pin(ready(Err(ServiceError::new(
            ServiceErrorKind::Internal,
            "unused",
        ))))
    }

    fn import_art(&self, path: String, kind: ArtKind) -> LocalFuture<Result<String, ServiceError>> {
        self.log.borrow_mut().imports.push((path, kind));
        Box::pin(ready(Ok(format!("/managed/media/{}.png", kind.as_str()))))
    }

    fn fetch_art(
        &self,
        app_id: String,
        kind: ArtKind,
    ) -> LocalFuture<Result<Option<String>, ServiceError>> {
        self.log.borrow_mut().fetches.push((app_id, kind));
        Box::pin(ready(Ok(self.script.cached[kind as usize].clone())))
    }

    fn save(
        &self,
        _: String,
        profile: ProfileEditorTestProfile,
    ) -> LocalFuture<Result<(), ServiceError>> {
        let mut log = self.log.borrow_mut();
        log.saves += 1;
        log.saved = Some(profile);
        Box::pin(ready(Ok(())))
    }

    fn check_umu_coverage(&self, app_id: String) -> LocalFuture<Result<CsvCoverage, ServiceError>> {
        self.log.borrow_mut().coverage.push(app_id);
        Box::pin(ready(self.script.hints.coverage.clone()))
    }

    fn fetch_game_metadata(
        &self,
        app_id: String,
    ) -> LocalFuture<Result<SteamMetadataLookupResult, ServiceError>> {
        self.log.borrow_mut().metadata.push(app_id);
        Box::pin(ready(self.script.hints.metadata.clone().ok_or_else(|| {
            ServiceError::new(ServiceErrorKind::Unavailable, "no metadata scripted")
        })))
    }

    fn proton_suggestion(
        &self,
        game_name: String,
        steam_client_path: crosshook_view_model::profile::editor::SteamClientPathInput,
    ) -> LocalFuture<Result<ProtonSuggestion, ServiceError>> {
        self.log.borrow_mut().suggestions.push((
            game_name,
            (!steam_client_path.configured_default.is_empty())
                .then_some(steam_client_path.configured_default),
        ));
        Box::pin(ready(self.script.hints.suggestion.clone().ok_or_else(
            || ServiceError::new(ServiceErrorKind::Unavailable, "no suggestion scripted"),
        )))
    }

    fn install_proton_version(&self, version: String) -> LocalFuture<Result<(), ServiceError>> {
        self.log.borrow_mut().installs.push(version);
        let outcome = self.script.hints.install.clone();
        if !self.install_gate.hold.get() {
            return Box::pin(ready(outcome));
        }
        let (reply, answer) = oneshot::channel();
        self.install_gate.pending.borrow_mut().push(reply);
        Box::pin(async move {
            answer.await.map_err(|_| cancelled())?;
            outcome
        })
    }

    fn art_host(&self) -> Option<ProfileEditorArtHost> {
        Some(self.art.clone())
    }

    /// Gamescope is available (no banner).
    fn capabilities(&self) -> LocalFuture<Result<Vec<CapabilityStatus>, ServiceError>> {
        let mut log = self.log.borrow_mut();
        log.capability_reads += 1;
        if log.capabilities_fail {
            return Box::pin(ready(Err(ServiceError::new(
                ServiceErrorKind::Internal,
                "readiness unavailable",
            ))));
        }
        Box::pin(ready(Ok(vec![CapabilityStatus {
            id: "gamescope".to_owned(),
            ..CapabilityStatus::default()
        }])))
    }
}

/// The art chooser: every request waits for the test's pick.
#[derive(Default)]
pub(in super::super) struct ScriptedChooser(
    RefCell<
        Vec<(
            PickerSpec,
            oneshot::Sender<Result<Option<String>, ServiceError>>,
        )>,
    >,
);

impl FileChooser for ScriptedChooser {
    fn choose(&self, spec: PickerSpec) -> LocalFuture<Result<Option<String>, ServiceError>> {
        let (reply, answer) = oneshot::channel();
        self.0.borrow_mut().push((spec, reply));
        Box::pin(async move { answer.await.unwrap_or(Err(cancelled())) })
    }
}

impl ScriptedChooser {
    /// Every chooser request so far.
    pub(in super::super) fn specs(&self) -> Vec<PickerSpec> {
        self.0.borrow().iter().map(|(spec, _)| *spec).collect()
    }

    /// Answers the oldest request with a picked host path.
    pub(in super::super) fn pick(&self, path: &str) {
        let (_, reply) = self.0.borrow_mut().remove(0);
        let _ = reply.send(Ok(Some(path.to_owned())));
    }
}

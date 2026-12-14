//! Page hosts for tests of the shell alone: their reads answer empty at once (an empty Proton
//! list, no bundled presets, no profiles, a nag probe that finds nothing) and every other call
//! never answers, so every page builds and draws a settled state, and nothing reaches a store,
//! the host or a Tokio runtime (the deterministic test scheduler sees no foreign wake-up).
//! Tests replace the hosts they drive.

use std::future::{pending, ready};
use std::path::PathBuf;
use std::rc::Rc;

use crosshook_view_model::community::browse::{Page, Request};
use crosshook_view_model::community::taps::{Snapshot, Tap};
use crosshook_view_model::compatibility::Loaded;
use crosshook_view_model::file_dialog::{SaveMode, TypedPath};
use crosshook_view_model::host_tools::{HostToolsSnapshot, ToolDetails};
use crosshook_view_model::install::{
    InstallGameForm, InstallStartError, InstallValidationOutcome, RunExecutableForm, RunStartError,
    RunValidationOutcome, UpdateGameForm, UpdateProfileList, UpdateProfileSource, UpdateStartError,
    UpdateValidationOutcome,
};
use crosshook_view_model::launch::options::BundledPreset;
use crosshook_view_model::launch::preview::PreviewValidation;
use crosshook_view_model::launch::LaunchPreview;
use crosshook_view_model::nags::{NagId, NagInputs, PlatformLive};
use crosshook_view_model::profile::editor::{
    AutoPopulateResult, PickerSpec, ProfileDraft, ProtonInstallOption,
};
use crosshook_view_model::{ServiceError, ViewModel};
use gpui::{App, Task};

use crate::bridge::community::{
    CatalogPort, CommunityPort, PreparedImport, ReportsPort, StartedSync, TapPort,
};
use crate::bridge::host_tools::HostToolsPort;
use crate::bridge::{
    EffectRunner, FileChooser, InstallPort, InstallReviewPort, LocalFuture, NagsPort, PickedFile,
    ProfileBase, ProfileEditorRuntime, ProgressFeeds, ReviewProfile, RunExecutablePort,
    StartedInstaller, StartedRun, StartedUpdater, UpdatePort,
};
use crate::media::{Cover, CoverFailure, CoverKey, CoverSource};
use crate::platform::clipboard::MemoryClipboard;
use crate::platform::dialogs::{
    FileDialogRequest, FileDialogs, PickOutcome, RecentList, TypedPathError,
};
use crate::platform::links::{ExternalLinks, LinkOpenError};
use crate::screens::compatibility::CompatibilityHost;
use crate::screens::discover::DiscoverHost;
use crate::screens::health::HealthHost;
use crate::screens::host_tools::HostToolsHost;
use crate::screens::install::InstallHost;
use crate::screens::library::LibraryHost;
use crate::screens::nag_board::NagBoardHost;
use crate::screens::proton_manager::ProtonManagerHost;
use crate::screens::settings::SettingsHost;

/// Every port of the idle hosts.
pub(super) struct Idle;

/// A future that never resolves.
fn never<T: 'static>() -> LocalFuture<T> {
    Box::pin(pending())
}

/// A read that finds nothing, answered at once.
fn empty<T: Default + 'static>() -> LocalFuture<Result<T, ServiceError>> {
    Box::pin(ready(Ok(T::default())))
}

/// The idle Library: no card ever loads.
pub fn idle_library_host() -> LibraryHost {
    LibraryHost {
        runner: Rc::new(Idle),
        events: Rc::new(|_| Task::ready(())),
        covers: Rc::new(Idle),
        favorites_available: true,
        open_detail: None,
        add_game: None,
        crud: None,
        selection: None,
        collections: None,
        auto_load: None,
        steam_import: None,
    }
}

/// The idle Settings page. Its appearance hook ignores the page's draft, so the page never
/// changes the test's theme.
pub fn idle_settings_host() -> SettingsHost {
    SettingsHost {
        runner: Rc::new(Idle),
        runtime_services: None,
        dialogs: Rc::new(Idle),
        links: Rc::new(Idle),
        on_section: None,
        setup_wizard: None,
        restart: None,
        on_appearance: Some(Rc::new(|_, _, _, _, _, _| {})),
        storage: None,
        diagnostics: None,
        launchers: None,
    }
}

/// The idle Proton Manager.
pub fn idle_proton_manager_host() -> ProtonManagerHost {
    ProtonManagerHost {
        runner: Rc::new(Idle),
        feeds: ProgressFeeds::default(),
    }
}

/// The idle Compatibility page (its Proton tab names the Proton Manager).
pub fn idle_compatibility_host() -> CompatibilityHost {
    CompatibilityHost {
        reports: Rc::new(Idle),
        events: None,
        proton: None,
    }
}

/// The idle Discover page.
pub fn idle_discover_host() -> DiscoverHost {
    DiscoverHost {
        runner: Rc::new(Idle),
        links: Rc::new(Idle),
    }
}

/// The idle Host Tools page.
pub fn idle_host_tools_host() -> HostToolsHost {
    HostToolsHost {
        port: Rc::new(Idle),
        clipboard: Rc::new(MemoryClipboard::default()),
        links: Rc::new(Idle),
    }
}

/// The idle Health dashboard.
pub fn idle_health_host() -> HealthHost {
    HealthHost {
        runner: Rc::new(Idle),
        events: Rc::new(|_| Task::ready(())),
        clipboard: Rc::new(MemoryClipboard::default()),
        links: Rc::new(Idle),
    }
}

/// The idle Install & Run page.
pub fn idle_install_host() -> InstallHost {
    InstallHost {
        run: Rc::new(Idle),
        install: Rc::new(Idle),
        update: Rc::new(Idle),
        review: Rc::new(Idle),
        review_editor: None,
        lutris: None,
        chooser: Rc::new(Idle),
        clipboard: Rc::new(MemoryClipboard::default()),
        on_tab: None,
        on_saved: None,
    }
}

/// The idle Community page.
pub fn idle_community() -> Rc<dyn CommunityPort> {
    Rc::new(Idle)
}

/// A nag board whose probe never answers: the board stays unloaded, so no nag, platform banner
/// or readiness result is drawn from it, and nothing depends on the machine running the test.
pub fn idle_nag_board_host() -> NagBoardHost {
    NagBoardHost {
        port: Rc::new(Idle),
        events: None,
        links: None,
    }
}

/// A nag board whose probe finds nothing at once: no nag is drawn, the platform facts are their
/// defaults, and the Host Tools page's refresh is enabled.
pub fn quiet_nag_board_host() -> NagBoardHost {
    NagBoardHost {
        port: Rc::new(Quiet),
        events: None,
        links: None,
    }
}

/// The port of [`quiet_nag_board_host`].
struct Quiet;

impl NagsPort for Quiet {
    fn load(&self) -> LocalFuture<Result<NagInputs, ServiceError>> {
        empty()
    }

    fn platform(&self) -> LocalFuture<PlatformLive> {
        Box::pin(ready(PlatformLive::default()))
    }

    fn dismiss(&self, _: NagId) -> LocalFuture<Result<(), ServiceError>> {
        Box::pin(ready(Ok(())))
    }

    fn reset(&self) -> LocalFuture<Result<(), ServiceError>> {
        Box::pin(ready(Ok(())))
    }
}

impl<M: ViewModel> EffectRunner<M> for Idle
where
    M::Intent: 'static,
{
    fn run(&self, _: M::Effect) -> LocalFuture<Option<M::Intent>> {
        never()
    }
}

impl CoverSource for Idle {
    fn load(&self, _: CoverKey) -> LocalFuture<Result<Cover, CoverFailure>> {
        never()
    }
}

impl FileDialogs for Idle {
    fn pick(&self, _: FileDialogRequest, _: &mut App) -> LocalFuture<PickOutcome> {
        never()
    }

    fn resolve_typed(
        &self,
        _: FileDialogRequest,
        _: String,
    ) -> LocalFuture<Result<TypedPath, TypedPathError>> {
        never()
    }

    fn remember(&self, _: RecentList, _: Vec<PathBuf>) {}
}

impl ExternalLinks for Idle {
    fn open(&self, _: String, _: &mut App) -> LocalFuture<Result<(), LinkOpenError>> {
        never()
    }
}

impl FileChooser for Idle {
    fn choose(&self, _: PickerSpec) -> LocalFuture<Result<Option<String>, ServiceError>> {
        never()
    }
}

impl ReportsPort for Idle {
    fn reports(&self) -> LocalFuture<Result<Loaded, ServiceError>> {
        never()
    }
}

impl HostToolsPort for Idle {
    fn cached(&self) -> LocalFuture<Result<Option<HostToolsSnapshot>, ServiceError>> {
        never()
    }

    fn live(&self) -> LocalFuture<Result<HostToolsSnapshot, ServiceError>> {
        never()
    }

    fn details(&self, _: String) -> LocalFuture<Result<ToolDetails, ServiceError>> {
        never()
    }
}

impl NagsPort for Idle {
    fn load(&self) -> LocalFuture<Result<NagInputs, ServiceError>> {
        never()
    }

    fn platform(&self) -> LocalFuture<PlatformLive> {
        never()
    }

    fn dismiss(&self, _: NagId) -> LocalFuture<Result<(), ServiceError>> {
        never()
    }

    fn reset(&self) -> LocalFuture<Result<(), ServiceError>> {
        never()
    }
}

impl RunExecutablePort for Idle {
    fn list_proton_installs(&self) -> LocalFuture<Result<Vec<ProtonInstallOption>, ServiceError>> {
        empty()
    }

    fn preview(&self, _: RunExecutableForm) -> LocalFuture<Result<LaunchPreview, ServiceError>> {
        never()
    }

    fn validate(&self, _: RunExecutableForm) -> LocalFuture<RunValidationOutcome> {
        never()
    }

    fn start(&self, _: RunExecutableForm) -> LocalFuture<Result<StartedRun, RunStartError>> {
        never()
    }

    fn cancel(&self) -> LocalFuture<()> {
        never()
    }

    fn stop(&self) -> LocalFuture<()> {
        never()
    }
}

impl InstallPort for Idle {
    fn list_proton_installs(&self) -> LocalFuture<Result<Vec<ProtonInstallOption>, ServiceError>> {
        empty()
    }

    fn resolve_default_prefix(&self, _: String) -> LocalFuture<Result<String, ServiceError>> {
        never()
    }

    fn validate(&self, _: InstallGameForm) -> LocalFuture<InstallValidationOutcome> {
        never()
    }

    fn start(
        &self,
        _: InstallGameForm,
    ) -> LocalFuture<Result<StartedInstaller, InstallStartError>> {
        never()
    }

    fn cancel(&self) -> LocalFuture<()> {
        never()
    }

    fn bundled_presets(&self) -> LocalFuture<Result<Vec<BundledPreset>, ServiceError>> {
        empty()
    }
}

impl UpdatePort for Idle {
    fn list_proton_installs(&self) -> LocalFuture<Result<Vec<ProtonInstallOption>, ServiceError>> {
        empty()
    }

    fn list_profiles(&self) -> LocalFuture<Result<UpdateProfileList, ServiceError>> {
        empty()
    }

    fn load_profile(&self, _: String) -> LocalFuture<Result<UpdateProfileSource, ServiceError>> {
        never()
    }

    fn validate(&self, _: UpdateGameForm) -> LocalFuture<UpdateValidationOutcome> {
        never()
    }

    fn start(&self, _: UpdateGameForm) -> LocalFuture<Result<StartedUpdater, UpdateStartError>> {
        never()
    }

    fn cancel(&self) -> LocalFuture<()> {
        never()
    }
}

impl InstallReviewPort for Idle {
    fn save(&self, _: String, _: ReviewProfile) -> LocalFuture<Result<(), ServiceError>> {
        never()
    }
}

impl TapPort for Idle {
    fn load(&self) -> LocalFuture<Result<Snapshot, ServiceError>> {
        never()
    }

    fn add(&self, _: Tap) -> LocalFuture<Result<Vec<Tap>, ServiceError>> {
        never()
    }

    fn remove(&self, _: Tap) -> LocalFuture<Result<Vec<Tap>, ServiceError>> {
        never()
    }

    fn sync(&self) -> LocalFuture<Result<StartedSync, ServiceError>> {
        never()
    }
}

impl CatalogPort for Idle {
    fn page(&self, _: &Request) -> LocalFuture<Result<Page, ServiceError>> {
        never()
    }
}

impl CommunityPort for Idle {
    fn prepare_catalog(&self, _: PathBuf) -> LocalFuture<Result<PreparedImport, ServiceError>> {
        never()
    }

    fn pick_import(&self, _: &App) -> LocalFuture<Result<Option<PreparedImport>, ServiceError>> {
        never()
    }

    fn editor_for(&self, _: &PreparedImport, _: &App) -> Rc<dyn ProfileEditorRuntime> {
        unreachable!("an idle port never prepares an import")
    }

    fn resolve_import(&self, _: String) -> LocalFuture<Result<AutoPopulateResult, ServiceError>> {
        never()
    }

    fn validate_import(
        &self,
        _: ProfileBase,
        _: ProfileDraft,
    ) -> LocalFuture<Result<PreviewValidation, ServiceError>> {
        never()
    }

    fn save_import(
        &self,
        _: PreparedImport,
        _: ProfileBase,
        _: ProfileDraft,
        _: String,
    ) -> LocalFuture<Result<(), ServiceError>> {
        never()
    }

    fn export_profile_names(&self) -> LocalFuture<Result<Vec<String>, ServiceError>> {
        never()
    }

    fn export_dialogs(&self) -> Rc<dyn FileDialogs> {
        Rc::new(Idle)
    }

    fn export_community_profile(
        &self,
        _: String,
        _: PickedFile,
        _: SaveMode,
    ) -> LocalFuture<Result<PathBuf, ServiceError>> {
        never()
    }
}

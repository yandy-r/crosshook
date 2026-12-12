//! Hero Detail's Profiles tab with the prefix dependency panel for the M3
//! pixel snapshots (YAN-3038): "alpha"'s prefix has one dependency installed
//! and one missing, and the last Windows-version restore failed, so the
//! panel asks for the repair. Every call answers at once with fixed data;
//! nothing is read from a store or the host.

use std::future::{pending, ready};
use std::rc::Rc;

use crosshook_ui::bridge::{
    DepGatePort, DryRun, HeroEffects, HeroPort, InstallFeed, LaunchPort, LaunchTarget, LocalFuture,
    PrefixActivityFeed, PrefixDepsPort, StartedLaunch,
};
use crosshook_ui::platform::clipboard::MemoryClipboard;
use crosshook_ui::screens::hero::HeroHost;
use crosshook_ui::screens::launch::flow::LaunchHost;
use crosshook_ui::shell::ShellLaunchHost;
use crosshook_view_model::hero::{
    HealthLevel, HeroHealth, HeroIntent, HeroProfile, HeroTab, StoreMetadata,
};
use crosshook_view_model::launch::{
    DependencyState, DependencyStatus, GateScope, LaunchAction, LaunchContext, LaunchMethod,
    PipelineProfile, RepairProton, RepairProtonSource, RepairStatus, RestoreState,
    ValidationOutcome,
};
use crosshook_view_model::library::{LibraryIntent, RunningSession};
use crosshook_view_model::prefix_deps::{ObservedDependency, Snapshot};
use crosshook_view_model::{ServiceError, ServiceErrorKind};
use futures_util::stream::StreamExt as _;
use gpui::{AnyWindowHandle, HeadlessAppContext, Task};
use gpui_kit::test::TestWindowExt as _;

use super::fake_launch::FakeLaunch;
use super::library_rails::Fixture;
use super::m3_shell;

const PROFILE: &str = "alpha";
const PREFIX: &str = "/home/gamer/.local/share/Steam/steamapps/compatdata/1245620/pfx";
const PROTON: &str = "/home/gamer/.local/share/Steam/compatibilitytools.d/GE-Proton10-4";
const GAME: &str = "/home/gamer/Games/Alpha Quest/AlphaQuest.exe";
const TRAINER: &str = "/home/gamer/Trainers/AlphaQuest/trainer.exe";
const INSTALLED: &str = "vcrun2019";
const MISSING: &str = "d3dcompiler_47";

/// Opens the shell on Hero Detail's Profiles tab for "alpha", with the
/// Windows-version repair prompt in the dependency panel.
pub(super) fn open(
    cx: &mut HeadlessAppContext,
    viewport: (u32, u32),
) -> anyhow::Result<AnyWindowHandle> {
    let mut host = m3_shell::base_host();
    if let Some(library) = host.library.as_mut() {
        // The shell fills the detail callback because a hero host is given.
        library.open_detail = None;
    }
    host.hero = Some(hero_host());
    host.launch = Some(launch_host());
    let (window, shell) = m3_shell::open(cx, viewport, host, |_, _, _| {})?;
    let library = cx.update(|cx| shell.read(cx).library().expect("the Library page").clone());
    // The grid takes focus with a click; the selection keeps the cursor on
    // "alpha"; Enter opens Hero Detail.
    cx.update_window(window, |_, window, cx| {
        window.click("library.grid", cx);
        library.update(cx, |screen, cx| {
            screen.send(LibraryIntent::Select(Some(PROFILE.into())), cx);
        });
        window.press("enter", cx);
    })?;
    m3_shell::settle(cx, window)?;
    let hero = cx.update(|cx| {
        shell
            .read(cx)
            .hero()
            .expect("the Hero Detail screen")
            .clone()
    });
    hero.update(cx, |screen, cx| {
        screen.send(HeroIntent::SelectTab(HeroTab::Profiles), cx);
    });
    m3_shell::settle(cx, window)?;
    // The panel sits below the profile cards; the page scrolls to its end so
    // the package rows and the repair action are on screen.
    cx.update(|cx| hero.read(cx).scroll_handle().scroll_to_bottom());
    m3_shell::settle(cx, window)?;
    Ok(window)
}

fn hero_host() -> HeroHost {
    HeroHost {
        runner: HeroEffects::runner(FixedHero),
        events: Rc::new(|_| Task::ready(())),
        covers: Rc::new(Fixture),
        known_good: None,
        trainer: None,
        mods: None,
        version: None,
        trainer_clipboard: None,
        dll_chooser: None,
        discover: None,
        launch_options: None,
        history: None,
    }
}

fn launch_host() -> ShellLaunchHost {
    let clipboard = Rc::new(MemoryClipboard::default());
    let port = Rc::new(Deps(FakeLaunch::default()));
    ShellLaunchHost {
        flow: LaunchHost {
            launch: port.clone(),
            gate: port.clone(),
            prefix_deps: Some(port),
            events: Rc::new(|_| Task::ready(())),
            clipboard: clipboard.clone(),
        },
        console_collapsed: true,
        persist_console: Rc::new(|_, _| {}),
        clipboard,
    }
}

fn scope() -> GateScope {
    GateScope {
        profile_name: PROFILE.into(),
        prefix_path: PREFIX.into(),
        required_packages: vec![INSTALLED.into(), MISSING.into()],
        auto_install: false,
    }
}

/// The journal row the panel shows: the restore after the last install
/// failed, and the repair would use the build that set up the prefix.
fn repair_status() -> RepairStatus {
    RepairStatus {
        required: true,
        state: Some(RestoreState::Failed),
        last_error: Some("wine: could not load kernel32.dll, status c0000135".into()),
        in_progress: false,
        repair_proton: Some(RepairProton {
            source: RepairProtonSource::PrefixBuild,
            build_name: Some("GE-Proton10-4".into()),
            sets_up_prefix: false,
        }),
    }
}

fn statuses() -> Vec<DependencyStatus> {
    [
        (INSTALLED, DependencyState::Installed),
        (MISSING, DependencyState::Missing),
    ]
    .into_iter()
    .map(|(package, state)| DependencyStatus {
        package_name: package.into(),
        state,
    })
    .collect()
}

/// The fake launch runner, with a target whose gate requires two packages
/// on "alpha"'s prefix, and the dependency service over [`repair_status`].
struct Deps(FakeLaunch);

impl LaunchPort for Deps {
    fn load_target(&self, name: String) -> LocalFuture<Result<LaunchTarget, ServiceError>> {
        Box::pin(ready(Ok(LaunchTarget {
            context: LaunchContext::new(&name, LaunchMethod::ProtonRun, true),
            pipeline: PipelineProfile {
                game_executable_path: GAME.into(),
                prefix_path: PREFIX.into(),
                proton_path: PROTON.into(),
                steam_app_id: "1245620".into(),
                trainer_path: TRAINER.into(),
                enabled_optimizations: 0,
            },
            gate: GateScope {
                profile_name: name,
                ..scope()
            },
        })))
    }

    fn offline_readiness(&self, name: String) -> LocalFuture<Result<Vec<String>, ServiceError>> {
        self.0.offline_readiness(name)
    }

    fn validate(&self, name: String, action: LaunchAction) -> LocalFuture<ValidationOutcome> {
        self.0.validate(name, action)
    }

    fn start(
        &self,
        name: String,
        action: LaunchAction,
    ) -> LocalFuture<Result<StartedLaunch, String>> {
        self.0.start(name, action)
    }

    fn preview(&self, name: String) -> LocalFuture<Result<DryRun, ServiceError>> {
        self.0.preview(name)
    }

    fn reset_sessions(&self, name: String) -> LocalFuture<Result<usize, ServiceError>> {
        self.0.reset_sessions(name)
    }

    fn running_sessions(&self) -> LocalFuture<Result<(Vec<RunningSession>, u64), ServiceError>> {
        self.0.running_sessions()
    }
}

impl DepGatePort for Deps {
    fn repair_status(
        &self,
        _profile: String,
        _prefix: String,
    ) -> LocalFuture<Result<RepairStatus, ServiceError>> {
        Box::pin(ready(Ok(repair_status())))
    }

    fn dependency_status(
        &self,
        _profile: String,
        _prefix: String,
    ) -> LocalFuture<Result<Vec<DependencyStatus>, ServiceError>> {
        Box::pin(ready(Ok(statuses())))
    }

    fn start_install(
        &self,
        _profile: String,
        _prefix: String,
        _packages: Vec<String>,
    ) -> LocalFuture<Result<InstallFeed, ServiceError>> {
        Box::pin(ready(Err(ServiceError::new(
            ServiceErrorKind::Unavailable,
            "offline mode is enabled",
        ))))
    }

    fn repair(
        &self,
        _profile: String,
        _prefix: String,
    ) -> LocalFuture<Result<RepairStatus, ServiceError>> {
        Box::pin(ready(Ok(repair_status())))
    }
}

impl PrefixDepsPort for Deps {
    fn snapshot(&self, _scope: GateScope) -> LocalFuture<Snapshot> {
        Box::pin(ready(Snapshot {
            repair: Some(repair_status()),
            recovery: None,
            packages: statuses()
                .into_iter()
                .map(|status| ObservedDependency {
                    status,
                    checked_at: None,
                })
                .collect(),
            packages_known: true,
            tool: Some("Winetricks".into()),
            tool_known: true,
            tool_notice: None,
            offline: false,
            loaded: true,
        }))
    }

    fn activity(&self, _prefix: String) -> LocalFuture<Result<PrefixActivityFeed, ServiceError>> {
        // The lock never changes: the feed stays open and never fires.
        Box::pin(ready(Ok(PrefixActivityFeed::new(
            futures_util::stream::once(pending::<()>()).boxed_local(),
        ))))
    }

    fn check(
        &self,
        _scope: GateScope,
    ) -> LocalFuture<Result<Vec<ObservedDependency>, ServiceError>> {
        Box::pin(ready(Err(ServiceError::new(
            ServiceErrorKind::Unavailable,
            "no check in the snapshots",
        ))))
    }
}

/// The summary, health and store metadata of "alpha", as hero_shell's.
struct FixedHero;

impl HeroPort for FixedHero {
    fn load_profile(&self, _: String) -> LocalFuture<Result<HeroProfile, ServiceError>> {
        Box::pin(ready(Ok(HeroProfile {
            game_name: "Alpha Quest".into(),
            art_app_id: "1245620".into(),
            method: Some(LaunchMethod::ProtonRun),
            game_path: GAME.into(),
            trainer_path: TRAINER.into(),
            prefix_path: PREFIX.into(),
            proton_path: PROTON.into(),
            ..Default::default()
        })))
    }

    fn load_health(&self, _: String) -> LocalFuture<Result<HeroHealth, ServiceError>> {
        Box::pin(ready(Ok(HeroHealth {
            level: HealthLevel::Healthy,
            launch_method: "proton_run".into(),
            checked_at: "Today at 08:30".into(),
            issues: Vec::new(),
            offline: None,
        })))
    }

    fn load_metadata(&self, _: String) -> LocalFuture<Result<StoreMetadata, ServiceError>> {
        Box::pin(ready(Ok(StoreMetadata {
            available: true,
            stale: false,
            name: Some("Alpha Quest".into()),
            description: Some("A deterministic quest for pixel snapshots.".into()),
            genres: vec!["Action".into(), "Adventure".into()],
        })))
    }
}

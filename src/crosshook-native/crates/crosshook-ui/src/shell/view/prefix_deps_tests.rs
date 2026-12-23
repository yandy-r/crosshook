//! Prefix dependency parity in the production shell: the Profiles tab's
//! native captions and the bounded install log toggle over a scripted port.

use std::cell::RefCell;
use std::future::ready;
use std::rc::Rc;
use std::time::Duration;

use crosshook_view_model::hero::{HealthLevel, HeroHealth, HeroProfile, StoreMetadata};
use crosshook_view_model::launch::{
    DependencyStatus, GateScope, InstallCompletion, LaunchAction, LaunchContext, LaunchMethod,
    LaunchPreview, PipelineProfile, RepairStatus, RestoreState, ValidationOutcome,
};
use crosshook_view_model::library::{LibraryViewMode, ProfileCard, RunningSession, SessionId};
use crosshook_view_model::prefix_deps::{ObservedDependency, Snapshot};
use crosshook_view_model::ServiceError;
use crosshook_widgets::focus::FocusId;
use futures_util::stream::{self, StreamExt as _};
use gpui::{AppContext as _, Entity, TestAppContext, VisualTestContext};
use tokio::sync::mpsc;

use super::{Shell, ShellHost, ShellLaunchHost};
use crate::bridge::{
    DepGatePort, DryRun, HeroEffects, HeroPort, InstallFeed, InstallUpdate, LaunchPort,
    LaunchTarget, LibraryEffects, LibraryPort, LocalFuture, LogUpdate, PrefixActivityFeed,
    PrefixDepsPort, SessionFeed, SessionUpdate, StartedLaunch,
};
use crate::media::{Cover, CoverFailure, CoverKey, CoverSource};
use crate::platform::clipboard::MemoryClipboard;
use crate::screens::hero::HeroHost;
use crate::screens::launch::flow::LaunchHost;
use crate::screens::library::{DetailTab, LibraryHost};
use crate::testing::Simulator;

use super::tests::{host, DEFAULTS};

const PROFILE: &str = "bench-game-0000";
const PACKAGE: &str = "vcrun2022";
const PREFIX: &str = "/fixture/pfx";

#[derive(Clone)]
struct Fake {
    scope: GateScope,
    snapshot: Snapshot,
    install: Rc<RefCell<Option<mpsc::UnboundedSender<InstallUpdate>>>>,
}

impl Fake {
    fn new(prefix_path: &str, required_packages: Vec<String>) -> Self {
        let packages = required_packages
            .iter()
            .map(|package| ObservedDependency {
                status: DependencyStatus {
                    package_name: package.clone(),
                    state: crosshook_view_model::launch::DependencyState::Missing,
                },
                checked_at: None,
            })
            .collect();
        Self {
            scope: GateScope {
                profile_name: PROFILE.into(),
                prefix_path: prefix_path.into(),
                required_packages,
                ..GateScope::default()
            },
            snapshot: Snapshot {
                repair: Some(RepairStatus::default()),
                tool: Some("Winetricks".into()),
                tool_known: true,
                packages,
                packages_known: true,
                loaded: true,
                ..Snapshot::default()
            },
            install: Rc::default(),
        }
    }
}

impl LaunchPort for Fake {
    fn load_target(&self, name: String) -> LocalFuture<Result<LaunchTarget, ServiceError>> {
        let mut scope = self.scope.clone();
        scope.profile_name = name.clone();
        Box::pin(ready(Ok(LaunchTarget {
            context: LaunchContext::new(&name, LaunchMethod::ProtonRun, true),
            pipeline: PipelineProfile {
                game_executable_path: "/games/fixture.exe".into(),
                prefix_path: scope.prefix_path.clone(),
                proton_path: "/proton".into(),
                steam_app_id: String::new(),
                trainer_path: "/trainers/fixture.exe".into(),
                enabled_optimizations: 0,
            },
            gate: scope,
        })))
    }

    fn offline_readiness(&self, _: String) -> LocalFuture<Result<Vec<String>, ServiceError>> {
        Box::pin(ready(Ok(Vec::new())))
    }

    fn validate(&self, _: String, _: LaunchAction) -> LocalFuture<ValidationOutcome> {
        Box::pin(ready(ValidationOutcome::Passed))
    }

    fn start(&self, _: String, _: LaunchAction) -> LocalFuture<Result<StartedLaunch, String>> {
        Box::pin(ready(Ok(StartedLaunch {
            session: SessionId::new("prefix-deps-shell-test"),
            feed: SessionFeed::new(stream::pending::<SessionUpdate>().boxed_local()),
            warnings: Vec::new(),
        })))
    }

    fn preview(&self, _: String) -> LocalFuture<Result<DryRun, ServiceError>> {
        // Hero Detail prepares the Overview preview even when opened on Profiles.
        Box::pin(ready(Ok(DryRun {
            preview: LaunchPreview {
                resolved_method: LaunchMethod::ProtonRun,
                validation: Default::default(),
                environment: Some(Vec::new()),
                cleared_variables: Vec::new(),
                wrappers: Some(Vec::new()),
                wrapper_details: Some(Vec::new()),
                effective_command: Some("/proton run /games/fixture.exe".into()),
                directives_error: None,
                steam_launch_options: None,
                proton_setup: None,
                game_executable: "/games/fixture.exe".into(),
                game_executable_name: "fixture.exe".into(),
                trainer: None,
                umu_decision: None,
            },
            command: Vec::new(),
        })))
    }

    fn reset_sessions(&self, _: String) -> LocalFuture<Result<usize, ServiceError>> {
        Box::pin(ready(Ok(0)))
    }

    fn running_sessions(&self) -> LocalFuture<Result<(Vec<RunningSession>, u64), ServiceError>> {
        Box::pin(ready(Ok((Vec::new(), 0))))
    }
}

impl DepGatePort for Fake {
    fn repair_status(
        &self,
        _: String,
        _: String,
    ) -> LocalFuture<Result<RepairStatus, ServiceError>> {
        Box::pin(ready(Ok(RepairStatus::default())))
    }

    fn dependency_status(
        &self,
        _: String,
        _: String,
    ) -> LocalFuture<Result<Vec<DependencyStatus>, ServiceError>> {
        let statuses = self
            .snapshot
            .packages
            .iter()
            .map(|package| package.status.clone())
            .collect();
        Box::pin(ready(Ok(statuses)))
    }

    fn start_install(
        &self,
        _: String,
        _: String,
        _: Vec<String>,
    ) -> LocalFuture<Result<InstallFeed, ServiceError>> {
        let (tx, rx) = mpsc::unbounded_channel();
        self.install.replace(Some(tx));
        Box::pin(ready(Ok(InstallFeed::new(
            "job-1".into(),
            stream::unfold(
                rx,
                |mut rx| async move { rx.recv().await.map(|row| (row, rx)) },
            )
            .boxed_local(),
        ))))
    }

    fn repair(&self, _: String, _: String) -> LocalFuture<Result<RepairStatus, ServiceError>> {
        Box::pin(ready(Ok(RepairStatus::default())))
    }
}

impl PrefixDepsPort for Fake {
    fn snapshot(&self, _: GateScope) -> LocalFuture<Snapshot> {
        Box::pin(ready(self.snapshot.clone()))
    }

    fn activity(&self, _: String) -> LocalFuture<Result<PrefixActivityFeed, ServiceError>> {
        Box::pin(ready(Ok(PrefixActivityFeed::new(
            stream::pending().boxed_local(),
        ))))
    }

    fn check(&self, _: GateScope) -> LocalFuture<Result<Vec<ObservedDependency>, ServiceError>> {
        Box::pin(ready(Ok(self.snapshot.packages.clone())))
    }
}

impl LibraryPort for Fake {
    fn load_profiles(&self) -> LocalFuture<Result<Vec<ProfileCard>, ServiceError>> {
        Box::pin(ready(Ok(vec![ProfileCard {
            name: PROFILE.into(),
            game_name: "Fixture Game".into(),
            steam_app_id: String::new(),
            custom_cover_art_path: None,
            custom_portrait_art_path: None,
            is_favorite: false,
            version: None,
        }])))
    }

    fn set_favorite(&self, _: String, _: bool) -> LocalFuture<Result<(), ServiceError>> {
        Box::pin(ready(Ok(())))
    }

    fn running_sessions(&self) -> LocalFuture<Result<(Vec<RunningSession>, u64), ServiceError>> {
        Box::pin(ready(Ok((Vec::new(), 0))))
    }

    fn favorites(&self) -> LocalFuture<Result<Vec<String>, ServiceError>> {
        Box::pin(ready(Ok(Vec::new())))
    }

    fn load_view_mode(&self) -> LocalFuture<Result<Option<LibraryViewMode>, ServiceError>> {
        Box::pin(ready(Ok(None)))
    }

    fn save_view_mode(&self, _: LibraryViewMode) -> LocalFuture<Result<(), ServiceError>> {
        Box::pin(ready(Ok(())))
    }
}

impl HeroPort for Fake {
    fn load_profile(&self, _: String) -> LocalFuture<Result<HeroProfile, ServiceError>> {
        Box::pin(ready(Ok(HeroProfile {
            game_name: "Fixture Game".into(),
            method: Some(LaunchMethod::ProtonRun),
            prefix_path: self.scope.prefix_path.clone(),
            ..HeroProfile::default()
        })))
    }

    fn load_health(&self, _: String) -> LocalFuture<Result<HeroHealth, ServiceError>> {
        Box::pin(ready(Ok(HeroHealth {
            level: HealthLevel::Healthy,
            launch_method: "proton_run".into(),
            checked_at: String::new(),
            issues: Vec::new(),
            offline: None,
        })))
    }

    fn load_metadata(&self, _: String) -> LocalFuture<Result<StoreMetadata, ServiceError>> {
        Box::pin(ready(Ok(StoreMetadata::default())))
    }
}

struct NoArt;

impl CoverSource for NoArt {
    fn load(&self, _: CoverKey) -> LocalFuture<Result<Cover, CoverFailure>> {
        Box::pin(ready(Err(CoverFailure::Unavailable)))
    }
}

struct Opened<'a> {
    sim: Simulator,
    shell: Entity<Shell>,
    fake: Fake,
    cx: &'a mut VisualTestContext,
}

fn open(cx: &mut TestAppContext, fake: Fake) -> Opened<'_> {
    let port = Rc::new(fake.clone());
    let clipboard = Rc::new(MemoryClipboard::default());
    let log = Rc::default();
    let mut host: ShellHost = host(&log, DEFAULTS);
    host.library = LibraryHost {
        runner: LibraryEffects::runner(fake.clone()),
        events: Rc::new(|_| gpui::Task::ready(())),
        covers: Rc::new(NoArt),
        favorites_available: true,
        open_detail: None,
        add_game: None,
        crud: None,
        selection: None,
        collections: None,
        auto_load: None,
        steam_import: None,
    };
    host.hero = Some(HeroHost {
        runner: HeroEffects::runner(fake.clone()),
        events: Rc::new(|_| gpui::Task::ready(())),
        covers: Rc::new(NoArt),
        backdrop: None,
        known_good: None,
        trainer: None,
        mods: None,
        version: None,
        trainer_clipboard: None,
        dll_chooser: None,
        discover: None,
        launch_options: None,
        history: None,
    });
    host.launch = Some(ShellLaunchHost {
        flow: LaunchHost {
            launch: port.clone(),
            gate: port.clone(),
            prefix_deps: Some(port),
            events: Rc::new(|_| gpui::Task::ready(())),
            clipboard: clipboard.clone(),
        },
        console_collapsed: true,
        persist_console: Rc::new(|_, _| {}),
        clipboard,
    });
    let (sim, shell) = crate::testing::open_at(cx, (1440.0, 900.0), |window, cx| {
        cx.new(|cx| Shell::new(host, window, cx))
    })
    .expect("the shell opens");
    let cx = VisualTestContext::from_window(sim.window(), cx).into_mut();
    sim.render(cx);
    shell.update_in(cx, |shell, window, cx| {
        shell.open_hero(PROFILE, DetailTab::Profiles, window, cx);
    });
    sim.render(cx);
    Opened {
        sim,
        shell,
        fake,
        cx,
    }
}

fn focus(shell: &Entity<Shell>, cx: &mut VisualTestContext, id: &'static str) {
    let id = FocusId::from(id);
    assert!(shell.update_in(cx, |shell, window, cx| {
        shell.focus_control(&id, window, cx)
    }));
    cx.run_until_parked();
}

#[gpui::test]
fn an_empty_dependency_list_draws_its_empty_state_in_the_shell(cx: &mut TestAppContext) {
    let opened = open(cx, Fake::new(PREFIX, Vec::new()));
    assert_eq!(
        opened.sim.find(opened.cx, "prefix-deps.empty").label(),
        Some("No prefix dependencies are declared for this profile.")
    );
}

#[gpui::test]
fn dependencies_without_a_prefix_draw_the_native_guidance_in_the_shell(cx: &mut TestAppContext) {
    let opened = open(cx, Fake::new("", vec![PACKAGE.into()]));
    assert_eq!(
        opened.sim.find(opened.cx, "prefix-deps.no-prefix").label(),
        Some("Set a Wine prefix or Steam compatdata path to manage dependencies.")
    );
}

// YAN-2845: the panel names the tool the check and install run with.
#[gpui::test]
fn the_panel_names_the_tool_that_runs(cx: &mut TestAppContext) {
    let opened = open(cx, Fake::new(PREFIX, vec![PACKAGE.into()]));
    assert_eq!(
        opened.sim.find(opened.cx, "prefix-deps.tool").label(),
        Some("Dependency tool · Winetricks")
    );
    assert!(
        opened
            .sim
            .try_find(opened.cx, "prefix-deps.tool-unavailable")
            .is_none(),
        "a known tool is not reported as unavailable"
    );
}

// YAN-2844: the panel says why the Settings choice does not run.
#[gpui::test]
fn the_panel_explains_a_settings_tool_fallback(cx: &mut TestAppContext) {
    const NOTICE: &str = "protontricks is set in Settings, but it only works on the Steam app's own compatdata prefix, so winetricks runs for this prefix.";
    let mut fake = Fake::new(PREFIX, vec![PACKAGE.into()]);
    fake.snapshot.tool_notice = Some(NOTICE.into());
    let opened = open(cx, fake);
    assert_eq!(
        opened
            .sim
            .find(opened.cx, "prefix-deps.tool-notice")
            .label(),
        Some(NOTICE)
    );
}

#[gpui::test]
fn the_shell_install_log_toggles_between_the_tail_and_full_log(cx: &mut TestAppContext) {
    let opened = open(cx, Fake::new(PREFIX, vec![PACKAGE.into()]));
    opened.sim.click(opened.cx, "prefix-deps.install-all");
    opened
        .cx
        .executor()
        .advance_clock(Duration::from_millis(400));
    opened.sim.tap_key(opened.cx, "tab");
    opened.sim.tap_key(opened.cx, "enter");
    let tx = opened
        .fake
        .install
        .borrow()
        .clone()
        .expect("confirmed install started");
    tx.send(InstallUpdate::Log(LogUpdate::Lines(vec![
        "install output".into()
    ])))
    .unwrap();
    opened.sim.render(opened.cx);

    focus(&opened.shell, opened.cx, "prefix-deps.log.toggle");
    opened.sim.render(opened.cx);
    assert_eq!(
        opened.sim.find(opened.cx, "prefix-deps.log.toggle").label(),
        Some("Show Full Log")
    );
    assert!(
        opened
            .sim
            .try_find(opened.cx, "prefix-deps.log.lines")
            .is_none(),
        "the full LogView starts collapsed"
    );
    opened.sim.tap_key(opened.cx, "enter");
    assert_eq!(
        opened.sim.find(opened.cx, "prefix-deps.log.toggle").label(),
        Some("Hide Full Log")
    );
    assert!(
        opened
            .sim
            .try_find(opened.cx, "prefix-deps.log.lines")
            .is_some(),
        "the full LogView is drawn when expanded"
    );
    opened.sim.tap_key(opened.cx, "enter");
    assert_eq!(
        opened.sim.find(opened.cx, "prefix-deps.log.toggle").label(),
        Some("Show Full Log")
    );
    assert!(
        opened
            .sim
            .try_find(opened.cx, "prefix-deps.log.lines")
            .is_none(),
        "the full LogView leaves when collapsed"
    );

    tx.send(InstallUpdate::Completed(InstallCompletion {
        job_id: "job-1".into(),
        profile_name: PROFILE.into(),
        prefix_path: PREFIX.into(),
        install_succeeded: true,
        restore_state: RestoreState::Succeeded,
        restore_error: None,
    }))
    .unwrap();
    opened.sim.render(opened.cx);
}

//! Headless interaction tests for the Run EXE/MSI tab in the real shell.
//!
//! The page opens on its Install tab (Classic's initial tab), so `open`
//! switches to the Run tab hostlessly; the other tabs have their own suites.

use std::cell::RefCell;
use std::future::ready;
use std::rc::Rc;
use std::time::Duration;

use crosshook_view_model::install::{
    RunCompletion, RunExecutableForm, RunField, RunResult, RunStage, RunStartError,
    RunValidationOutcome,
};
use crosshook_view_model::launch::options::BundledPreset;
use crosshook_view_model::launch::{
    preview::{EnvVar, EnvVarSource, ProtonSetup},
    LaunchPreview,
};
use crosshook_view_model::profile::editor::{PickerSpec, ProtonInstallOption};
use crosshook_view_model::{ServiceError, ServiceErrorKind};
use crosshook_widgets::focus::FocusId;
use crosshook_widgets::theme::Theme;
use futures_util::stream::StreamExt as _;
use gpui::{px, size, Entity, TestAppContext, VisualTestContext};
use tokio::sync::mpsc;

use super::*;
use crate::bridge::{
    InstallPort, InstallReviewPort, LocalFuture, LogUpdate, ReviewProfile, RunExecutablePort,
    RunFeed, RunUpdate, StartedRun,
};
use crate::platform::clipboard::{Clipboard as _, MemoryClipboard};
use crate::shell::layout::{LayoutLimits, LayoutPrefs};
use crate::shell::{Route, Shell, ShellHost};
use crosshook_view_model::install::{
    InstallGameForm, InstallStartError, InstallValidationOutcome, UpdateGameForm,
    UpdateProfileList, UpdateProfileSource, UpdateStartError, UpdateValidationOutcome,
};

const EXE: &str = "/mnt/media/setup.exe";
const PROTON: &str = "/proton/proton";

#[derive(Default)]
struct Backend {
    calls: Vec<String>,
    runs: Vec<mpsc::UnboundedSender<RunUpdate>>,
    start_error: Option<RunStartError>,
    preview_success: bool,
}

#[derive(Clone, Default)]
struct Fake(Rc<RefCell<Backend>>);

impl Fake {
    fn log(&self, call: impl Into<String>) {
        self.0.borrow_mut().calls.push(call.into());
    }

    fn calls(&self) -> Vec<String> {
        self.0.borrow().calls.clone()
    }

    fn send(&self, index: usize, update: RunUpdate) {
        let run_id = format!("run-{}", index + 1);
        let update = match update {
            RunUpdate::Log { run_id: id, update } => RunUpdate::Log {
                run_id: if id == "foreign" { id } else { run_id },
                update,
            },
            RunUpdate::Finished {
                run_id: id,
                completion,
            } => RunUpdate::Finished {
                run_id: if id == "foreign" { id } else { run_id },
                completion,
            },
        };
        // Reset may already have dropped the old feed; that is part of the
        // stale-event scenario, so a closed channel is not a harness error.
        let _ = self.0.borrow().runs[index].send(update);
    }
}

impl RunExecutablePort for Fake {
    fn list_proton_installs(&self) -> LocalFuture<Result<Vec<ProtonInstallOption>, ServiceError>> {
        self.log("proton");
        Box::pin(ready(Ok(vec![ProtonInstallOption {
            name: "Proton Test".to_owned(),
            path: PROTON.to_owned(),
            is_official: true,
        }])))
    }

    fn preview(
        &self,
        _request: RunExecutableForm,
    ) -> LocalFuture<Result<LaunchPreview, ServiceError>> {
        self.log("preview");
        if self.0.borrow().preview_success {
            return Box::pin(ready(Ok(preview())));
        }
        Box::pin(ready(Err(ServiceError::new(
            ServiceErrorKind::Unavailable,
            "preview unavailable",
        ))))
    }

    fn validate(&self, _request: RunExecutableForm) -> LocalFuture<RunValidationOutcome> {
        self.log("validate");
        Box::pin(ready(RunValidationOutcome::Passed))
    }

    fn start(&self, _request: RunExecutableForm) -> LocalFuture<Result<StartedRun, RunStartError>> {
        self.log("start");
        if let Some(error) = self.0.borrow_mut().start_error.take() {
            return Box::pin(ready(Err(error)));
        }
        let (tx, rx) = mpsc::unbounded_channel();
        let mut backend = self.0.borrow_mut();
        backend.runs.push(tx);
        let run_id = format!("run-{}", backend.runs.len());
        drop(backend);
        let result = RunResult {
            message: "Executable launched.".to_owned(),
            helper_log_path: format!("/logs/{run_id}.log"),
            resolved_prefix_path: format!("/prefixes/_run-adhoc/{run_id}"),
            run_id: run_id.clone(),
        };
        let feed = RunFeed::new(
            futures_util::stream::unfold(rx, |mut rx| async move {
                rx.recv().await.map(|update| (update, rx))
            })
            .boxed_local(),
        );
        Box::pin(ready(Ok(StartedRun { result, feed })))
    }

    fn cancel(&self) -> LocalFuture<()> {
        self.log("cancel");
        Box::pin(ready(()))
    }

    fn stop(&self) -> LocalFuture<()> {
        self.log("stop");
        Box::pin(ready(()))
    }
}

#[derive(Clone)]
struct Chooser;

impl FileChooser for Chooser {
    fn choose(&self, _spec: PickerSpec) -> LocalFuture<Result<Option<String>, ServiceError>> {
        Box::pin(ready(Ok(Some(EXE.to_owned()))))
    }
}

/// The Install and Update services are not exercised by the Run suite: the
/// page mounts the Install tab beside Run, so these answer without logging.
#[derive(Clone, Default)]
struct Unused;

impl InstallPort for Unused {
    fn bundled_presets(&self) -> LocalFuture<Result<Vec<BundledPreset>, ServiceError>> {
        Box::pin(ready(Ok(Vec::new())))
    }
    fn list_proton_installs(&self) -> LocalFuture<Result<Vec<ProtonInstallOption>, ServiceError>> {
        Box::pin(ready(Ok(Vec::new())))
    }
    fn resolve_default_prefix(&self, _: String) -> LocalFuture<Result<String, ServiceError>> {
        Box::pin(ready(Ok(String::new())))
    }
    fn validate(&self, _: InstallGameForm) -> LocalFuture<InstallValidationOutcome> {
        Box::pin(ready(InstallValidationOutcome::Passed))
    }
    fn start(
        &self,
        _: InstallGameForm,
    ) -> LocalFuture<Result<crate::bridge::StartedInstaller, InstallStartError>> {
        Box::pin(ready(Err(InstallStartError::Cancelled)))
    }
    fn cancel(&self) -> LocalFuture<()> {
        Box::pin(ready(()))
    }
}

impl UpdatePort for Unused {
    fn list_proton_installs(&self) -> LocalFuture<Result<Vec<ProtonInstallOption>, ServiceError>> {
        Box::pin(ready(Ok(Vec::new())))
    }
    fn list_profiles(&self) -> LocalFuture<Result<UpdateProfileList, ServiceError>> {
        Box::pin(ready(Ok(UpdateProfileList::default())))
    }
    fn load_profile(&self, _: String) -> LocalFuture<Result<UpdateProfileSource, ServiceError>> {
        Box::pin(ready(Ok(UpdateProfileSource::default())))
    }
    fn validate(&self, _: UpdateGameForm) -> LocalFuture<UpdateValidationOutcome> {
        Box::pin(ready(UpdateValidationOutcome::Passed))
    }
    fn start(
        &self,
        _: UpdateGameForm,
    ) -> LocalFuture<Result<crate::bridge::StartedUpdater, UpdateStartError>> {
        Box::pin(ready(Err(UpdateStartError::Cancelled)))
    }
    fn cancel(&self) -> LocalFuture<()> {
        Box::pin(ready(()))
    }
}

impl InstallReviewPort for Unused {
    fn save(&self, _: String, _: ReviewProfile) -> LocalFuture<Result<(), ServiceError>> {
        Box::pin(ready(Err(ServiceError::new(
            ServiceErrorKind::Unavailable,
            "unused",
        ))))
    }
}

fn preview() -> LaunchPreview {
    LaunchPreview {
        resolved_method: crosshook_view_model::launch::LaunchMethod::ProtonRun,
        validation: Default::default(),
        environment: Some(vec![EnvVar {
            key: "STEAM_COMPAT_DATA_PATH".to_owned(),
            value: "/pfx".to_owned(),
            source: EnvVarSource::ProtonRuntime,
        }]),
        cleared_variables: Vec::new(),
        wrappers: Some(Vec::new()),
        wrapper_details: Some(Vec::new()),
        effective_command: Some("proton run setup.exe".to_owned()),
        directives_error: None,
        steam_launch_options: None,
        proton_setup: Some(ProtonSetup {
            wine_prefix_path: "/pfx".to_owned(),
            proton_executable: PROTON.to_owned(),
        }),
        game_executable: EXE.to_owned(),
        game_executable_name: "setup.exe".to_owned(),
        trainer: None,
        umu_decision: None,
    }
}

struct Opened<'a> {
    shell: Entity<Shell>,
    screen: Entity<InstallScreen>,
    fake: Fake,
    clipboard: Rc<MemoryClipboard>,
    cx: &'a mut VisualTestContext,
}

fn open(cx: &mut TestAppContext) -> Opened<'_> {
    cx.update(|cx| {
        gpui_component::init(cx);
        Theme::set_global(Theme::default(), cx);
        crosshook_widgets::focus::bind_keys(cx);
        crosshook_widgets::overlay::bind_keys(cx);
        crosshook_widgets::r#virtual::bind_keys(cx);
        crosshook_widgets::form::bind_keys(cx);
        crate::shell::actions::bind_keys(cx);
    });
    let fake = Fake::default();
    let clipboard = Rc::new(MemoryClipboard::default());
    let host = ShellHost {
        prefs: LayoutPrefs {
            sidebar_collapsed: false,
            inspector_width: 320,
            console_drawer_height: 280,
        },
        limits: LayoutLimits {
            inspector_width: (240, 640),
            console_drawer_height: (120, 800),
        },
        persist: Rc::new(|_| {}),
        open_classic: Rc::new(|_, _, _| panic!("Install is ported")),
        detail: "test".into(),
        library: None,
        hero: None,
        launch: None,
        proton_manager: None,
        community: None,
        health: None,
        compatibility: None,
        discover: None,
        host_tools: None,
        settings: None,
        nags: None,
        install: Some(InstallHost {
            run: Rc::new(fake.clone()),
            install: Rc::new(Unused),
            update: Rc::new(Unused),
            review: Rc::new(Unused),
            review_editor: None,
            lutris: None,
            chooser: Rc::new(Chooser),
            clipboard: clipboard.clone(),
            on_tab: None,
            on_saved: None,
        }),
        onboarding: None,
        instance_unguarded: false,
        controller_mode: false,
        collections: None,
        pad_layout: crosshook_widgets::icons::PadLayout::Xbox,
    };
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(host, window, cx));
    cx.simulate_resize(size(px(1440.), px(900.)));
    shell.update_in(cx, |shell, window, cx| {
        shell.navigate(Route::Install, window, cx);
    });
    cx.run_until_parked();
    let screen = shell
        .read_with(cx, |shell, _| shell.install().cloned())
        .expect("the native Install screen is built on its first visit");
    // The page opens on Install; the Run suite shows the Run tab.
    screen.update(cx, |screen, cx| {
        screen.restore_tab(crosshook_view_model::install::InstallTab::RunExecutable, cx);
    });
    cx.run_until_parked();
    Opened {
        shell,
        screen,
        fake,
        clipboard,
        cx,
    }
}

impl Opened<'_> {
    fn send(&mut self, intent: RunIntent) {
        self.screen
            .update(self.cx, |screen, cx| screen.send(intent, cx));
        self.cx.run_until_parked();
    }

    fn fill(&mut self) {
        for (field, value) in [
            (RunField::ExecutablePath, EXE),
            (RunField::ProtonPath, PROTON),
        ] {
            self.screen.update(self.cx, |screen, cx| {
                screen.send(
                    RunIntent::SetField {
                        field,
                        value: value.to_owned(),
                    },
                    cx,
                );
            });
        }
        self.cx.run_until_parked();
    }

    fn start(&mut self) {
        self.fill();
        self.send(RunIntent::RunPressed);
        assert_eq!(self.overlay_depth(), 1, "Run asks for confirmation");
        self.send(RunIntent::StartConfirmed);
        self.cx.simulate_keystrokes("escape");
        self.cx.run_until_parked();
        assert_eq!(self.stage(), RunStage::Running);
    }

    fn stage(&self) -> RunStage {
        self.screen
            .read_with(self.cx, |screen, _| screen.model.stage())
    }

    fn overlay_depth(&self) -> usize {
        self.shell
            .read_with(self.cx, |shell, cx| shell.overlays().depth(cx))
    }

    fn log_text(&self) -> String {
        self.screen
            .read_with(self.cx, |screen, _| screen.log.shown_text())
    }

    fn run_tasks(&self) -> usize {
        self.screen
            .read_with(self.cx, |screen, _| screen.run_task_count())
    }
}

#[gpui::test]
fn mount_discovers_proton_and_immediate_log_then_finish_is_not_lost(cx: &mut TestAppContext) {
    let mut o = open(cx);
    assert_eq!(o.fake.calls(), ["proton"]);
    let default_drawn = o.shell.update_in(o.cx, |shell, window, cx| {
        shell.focus_control(&FocusId::from("install.executable_path"), window, cx)
    });
    assert!(default_drawn, "the host-backed default field is drawn");
    o.start();
    assert_eq!(o.run_tasks(), 1);
    o.fake.send(
        0,
        RunUpdate::Log {
            run_id: "ignored".to_owned(),
            update: LogUpdate::Lines(vec!["instant output".to_owned()]),
        },
    );
    o.fake.send(
        0,
        RunUpdate::Finished {
            run_id: "ignored".to_owned(),
            completion: Some(RunCompletion {
                code: Some(0),
                signal: None,
            }),
        },
    );
    o.cx.run_until_parked();
    assert_eq!(o.stage(), RunStage::Succeeded);
    assert!(o.log_text().contains("instant output"));
    assert_eq!(o.run_tasks(), 0, "Finished closes the job subscription");
}

#[gpui::test]
fn foreign_events_are_ignored_and_failure_keeps_the_log(cx: &mut TestAppContext) {
    let mut o = open(cx);
    o.start();
    o.fake.send(
        0,
        RunUpdate::Finished {
            run_id: "foreign".to_owned(),
            completion: Some(RunCompletion {
                code: Some(99),
                signal: None,
            }),
        },
    );
    o.cx.run_until_parked();
    assert_eq!(o.stage(), RunStage::Running);
    o.fake.send(
        0,
        RunUpdate::Log {
            run_id: "ignored".to_owned(),
            update: LogUpdate::Lines(vec!["retained failure output".to_owned()]),
        },
    );
    o.fake.send(
        0,
        RunUpdate::Finished {
            run_id: "ignored".to_owned(),
            completion: Some(RunCompletion {
                code: Some(3),
                signal: None,
            }),
        },
    );
    o.cx.run_until_parked();
    assert_eq!(o.stage(), RunStage::Failed);
    assert!(o.log_text().contains("retained failure output"));
    assert!(o.screen.read_with(o.cx, |screen, _| {
        screen
            .model
            .error()
            .is_some_and(|error| error.contains("code 3"))
    }));
}

#[gpui::test]
fn cancel_during_validation_starts_nothing_and_stop_ends_a_running_job(cx: &mut TestAppContext) {
    let mut o = open(cx);
    o.fill();
    o.screen.update(o.cx, |screen, cx| {
        // Cancel before the validation answer is allowed to arrive.
        screen.send(RunIntent::StartConfirmed, cx);
        screen.send(RunIntent::Cancel, cx);
    });
    o.cx.run_until_parked();
    assert_eq!(o.stage(), RunStage::Cancelled);
    assert!(!o.fake.calls().iter().any(|call| call == "start"));
    assert!(o.fake.calls().iter().any(|call| call == "cancel"));

    o.send(RunIntent::Reset);
    o.start();
    o.send(RunIntent::Stop);
    o.fake.send(
        0,
        RunUpdate::Finished {
            run_id: "ignored".to_owned(),
            completion: Some(RunCompletion {
                code: None,
                signal: Some(9),
            }),
        },
    );
    o.cx.run_until_parked();
    assert_eq!(o.stage(), RunStage::Cancelled);
    assert!(o.fake.calls().iter().any(|call| call == "stop"));
    assert_eq!(o.run_tasks(), 0);
}

#[gpui::test]
fn busy_cancel_and_reset_detach_the_old_feed(cx: &mut TestAppContext) {
    let mut o = open(cx);
    o.fake.0.borrow_mut().start_error = Some(RunStartError::Busy);
    o.fill();
    o.send(RunIntent::StartConfirmed);
    assert_eq!(o.stage(), RunStage::Busy);
    o.send(RunIntent::Cancel);
    assert_eq!(o.stage(), RunStage::Idle);

    o.start();
    o.send(RunIntent::Reset);
    o.fake.send(
        0,
        RunUpdate::Log {
            run_id: "ignored".to_owned(),
            update: LogUpdate::Lines(vec!["stale output".to_owned()]),
        },
    );
    o.cx.run_until_parked();
    assert_eq!(o.stage(), RunStage::Idle);
    assert!(!o.log_text().contains("stale output"));
    assert_eq!(o.run_tasks(), 0);
}

#[gpui::test]
fn browse_uses_the_host_normalized_path_and_preview_waits_for_the_debounce(
    cx: &mut TestAppContext,
) {
    let mut o = open(cx);
    o.send(RunIntent::Browse(RunField::ExecutablePath));
    assert_eq!(
        o.screen.read_with(o.cx, |screen, _| {
            screen.model.field_text(RunField::ExecutablePath).to_owned()
        }),
        EXE
    );
    assert!(!o.fake.calls().iter().any(|call| call == "preview"));
    o.send(RunIntent::SetField {
        field: RunField::ProtonPath,
        value: PROTON.to_owned(),
    });
    o.cx.executor().advance_clock(Duration::from_millis(399));
    o.cx.run_until_parked();
    assert!(!o.fake.calls().iter().any(|call| call == "preview"));
    o.cx.executor().advance_clock(Duration::from_millis(1));
    o.cx.run_until_parked();
    assert!(o.fake.calls().iter().any(|call| call == "preview"));
}

#[gpui::test]
fn preview_details_copy_and_close_when_the_preview_clears(cx: &mut TestAppContext) {
    let mut o = open(cx);
    o.fake.0.borrow_mut().preview_success = true;
    o.fill();
    o.cx.executor().advance_clock(Duration::from_millis(400));
    o.cx.run_until_parked();
    assert!(o
        .screen
        .read_with(o.cx, |screen, _| screen.model.preview().is_some()));
    o.screen.update(o.cx, super::InstallScreen::toggle_detail);
    assert!(o.screen.read_with(o.cx, |screen, _| screen.detail_open));
    o.screen.update(o.cx, |screen, cx| screen.copy_group(0, cx));
    let copied = o.cx.update(|_, cx| o.clipboard.read_text(cx));
    assert_eq!(copied.as_deref(), Some("STEAM_COMPAT_DATA_PATH=/pfx"));
    assert!(o
        .screen
        .read_with(o.cx, |screen, _| screen.copy_status.is_some()));
    o.send(RunIntent::SetField {
        field: RunField::WorkingDirectory,
        value: "/changed".to_owned(),
    });
    assert!(!o.screen.read_with(o.cx, |screen, _| screen.detail_open));
    assert!(o
        .screen
        .read_with(o.cx, |screen, _| screen.copy_status.is_none()));
}

#[gpui::test]
fn navigating_away_and_back_preserves_the_running_job(cx: &mut TestAppContext) {
    let mut o = open(cx);
    o.start();
    o.shell.update_in(o.cx, |shell, window, cx| {
        shell.navigate(Route::Health, window, cx);
    });
    o.cx.run_until_parked();
    o.shell.update_in(o.cx, |shell, window, cx| {
        shell.navigate(Route::Install, window, cx);
    });
    o.cx.run_until_parked();
    assert_eq!(o.stage(), RunStage::Running);
    assert_eq!(o.run_tasks(), 1);
    o.fake.send(
        0,
        RunUpdate::Finished {
            run_id: "ignored".to_owned(),
            completion: Some(RunCompletion {
                code: Some(0),
                signal: None,
            }),
        },
    );
    o.cx.run_until_parked();
    assert_eq!(o.stage(), RunStage::Succeeded);
}

mod run_keys;

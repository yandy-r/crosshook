//! Fakes the Install, Update and tab suites share: ports that answer at once
//! and keep each run's channel (so a test can stream output and end the run),
//! a chooser, and a shell opened on the page with the shell's tab and save
//! hooks wired as in production.

use std::cell::RefCell;
use std::collections::HashMap;
use std::future::ready;
use std::rc::Rc;

use crosshook_view_model::install::{
    InstallField, InstallGameForm, InstallStage, InstallStartError, InstallTab,
    InstallValidationOutcome, RunExecutableForm, RunStartError, RunValidationOutcome,
    UpdateCompletion, UpdateGameForm, UpdateProfileList, UpdateProfileSource, UpdateResult,
    UpdateStage, UpdateStartError, UpdateValidationOutcome,
};
use crosshook_view_model::launch::options::BundledPreset;
use crosshook_view_model::launch::LaunchPreview;
use crosshook_view_model::profile::editor::{PickerSpec, ProtonInstallOption};
use crosshook_view_model::{ServiceError, ServiceErrorKind};
use crosshook_widgets::theme::Theme;
use futures_util::stream::StreamExt as _;
use gpui::{px, size, Entity, TestAppContext, VisualTestContext};
use tokio::sync::mpsc;

use super::*;
use crate::bridge::{
    FileChooser, InstalledGame, InstallerFeed, InstallerUpdate, LocalFuture, LogUpdate,
    ReviewProfile, StartedRun, UpdaterFeed, UpdaterUpdate,
};
use crate::platform::clipboard::MemoryClipboard;
use crate::shell::layout::{LayoutLimits, LayoutPrefs};
use crate::shell::{Route, Shell, ShellHost};

pub(super) const PROTON: &str = "/proton/proton";
pub(super) const PREFIX: &str = "/prefixes/game";
pub(super) const INSTALLER: &str = "/mnt/media/setup.exe";
pub(super) const UPDATER: &str = "/mnt/media/update.exe";
pub(super) const LOG: &str = "/logs/run.log";

pub(super) fn error(kind: ServiceErrorKind, message: &str) -> ServiceError {
    ServiceError::new(kind, message)
}

/// A stream over an unbounded channel, as the production feeds wrap a
/// `ProcessRun`.
pub(super) fn channel_feed<T: 'static>(
    rx: mpsc::UnboundedReceiver<T>,
) -> futures_util::stream::LocalBoxStream<'static, T> {
    futures_util::stream::unfold(rx, |mut rx| async move {
        rx.recv().await.map(|update| (update, rx))
    })
    .boxed_local()
}

// ---------------------------------------------------------------- Install

#[derive(Default)]
pub(super) struct InstallBackend {
    pub calls: Vec<String>,
    pub runs: Vec<mpsc::UnboundedSender<InstallerUpdate>>,
    pub start_error: Option<InstallStartError>,
    pub validate: Option<InstallValidationOutcome>,
    pub prefix_error: bool,
    pub prefix: Option<String>,
    pub forms: Vec<InstallGameForm>,
    pub proton_installs: Vec<ProtonInstallOption>,
    /// Bundled presets the preset picker lists.
    pub bundled_presets: Vec<BundledPreset>,
}

#[derive(Clone, Default)]
pub(super) struct InstallFake(pub(super) Rc<RefCell<InstallBackend>>);

impl InstallFake {
    pub(super) fn calls(&self) -> Vec<String> {
        self.0.borrow().calls.clone()
    }

    fn log(&self, call: &str) {
        self.0.borrow_mut().calls.push(call.to_owned());
    }

    /// Sends `update` to run `index` (0-based) as that run's id.
    pub(super) fn send(&self, index: usize, update: InstallerUpdate) {
        let run_id = format!("install-{}", index + 1);
        let update = match update {
            InstallerUpdate::Log { run_id: id, update } => InstallerUpdate::Log {
                run_id: keep_foreign(id, &run_id),
                update,
            },
            InstallerUpdate::Finished {
                run_id: id,
                completion,
            } => InstallerUpdate::Finished {
                run_id: keep_foreign(id, &run_id),
                completion,
            },
        };
        let _ = self.0.borrow().runs[index].send(update);
    }

    pub(super) fn lines(&self, index: usize, lines: &[&str]) {
        self.send(
            index,
            InstallerUpdate::Log {
                run_id: String::new(),
                update: LogUpdate::Lines(lines.iter().map(|l| (*l).to_owned()).collect()),
            },
        );
    }

    pub(super) fn finish(
        &self,
        index: usize,
        completion: Option<Result<InstalledGame, ServiceError>>,
    ) {
        self.send(
            index,
            InstallerUpdate::Finished {
                run_id: String::new(),
                completion: completion.map(|done| done.map(Box::new)),
            },
        );
    }
}

fn keep_foreign(id: String, run_id: &str) -> String {
    if id == "foreign" {
        id
    } else {
        run_id.to_owned()
    }
}

impl InstallPort for InstallFake {
    fn bundled_presets(&self) -> LocalFuture<Result<Vec<BundledPreset>, ServiceError>> {
        let presets = self.0.borrow().bundled_presets.clone();
        Box::pin(ready(Ok(presets)))
    }

    fn list_proton_installs(&self) -> LocalFuture<Result<Vec<ProtonInstallOption>, ServiceError>> {
        self.log("proton");
        let installs = self.0.borrow().proton_installs.clone();
        Box::pin(ready(Ok(installs)))
    }

    fn resolve_default_prefix(&self, name: String) -> LocalFuture<Result<String, ServiceError>> {
        self.log("prefix");
        let backend = self.0.borrow();
        if backend.prefix_error {
            return Box::pin(ready(Err(error(
                ServiceErrorKind::Unavailable,
                "home directory unavailable",
            ))));
        }
        let path = backend
            .prefix
            .clone()
            .unwrap_or_else(|| format!("/prefixes/{name}"));
        Box::pin(ready(Ok(path)))
    }

    fn validate(&self, request: InstallGameForm) -> LocalFuture<InstallValidationOutcome> {
        self.log("validate");
        self.0.borrow_mut().forms.push(request);
        let outcome = self
            .0
            .borrow()
            .validate
            .clone()
            .unwrap_or(InstallValidationOutcome::Passed);
        Box::pin(ready(outcome))
    }

    fn start(
        &self,
        request: InstallGameForm,
    ) -> LocalFuture<Result<crate::bridge::StartedInstaller, InstallStartError>> {
        self.log("start");
        self.0.borrow_mut().forms.push(request);
        if let Some(failure) = self.0.borrow_mut().start_error.take() {
            return Box::pin(ready(Err(failure)));
        }
        let (tx, rx) = mpsc::unbounded_channel();
        let mut backend = self.0.borrow_mut();
        backend.runs.push(tx);
        let run_id = format!("install-{}", backend.runs.len());
        drop(backend);
        Box::pin(ready(Ok(crate::bridge::StartedInstaller {
            run_id,
            feed: InstallerFeed::new(channel_feed(rx)),
        })))
    }

    fn cancel(&self) -> LocalFuture<()> {
        self.log("cancel");
        Box::pin(ready(()))
    }
}

// ---------------------------------------------------------------- Update

#[derive(Default)]
pub(super) struct UpdateBackend {
    pub calls: Vec<String>,
    pub runs: Vec<mpsc::UnboundedSender<UpdaterUpdate>>,
    /// The saved names.
    pub list: Vec<String>,
    /// Fails the whole list with this message.
    pub list_error: Option<String>,
    /// Per-name load answers; a name without an entry loads cleanly.
    pub loads: HashMap<String, Result<UpdateProfileSource, String>>,
    pub start_error: Option<UpdateStartError>,
    pub validate: Option<UpdateValidationOutcome>,
    pub forms: Vec<UpdateGameForm>,
}

#[derive(Clone, Default)]
pub(super) struct UpdateFake(pub(super) Rc<RefCell<UpdateBackend>>);

impl UpdateFake {
    pub(super) fn calls(&self) -> Vec<String> {
        self.0.borrow().calls.clone()
    }

    fn log(&self, call: &str) {
        self.0.borrow_mut().calls.push(call.to_owned());
    }

    pub(super) fn send(&self, index: usize, update: UpdaterUpdate) {
        let run_id = format!("update-{}", index + 1);
        let update = match update {
            UpdaterUpdate::Log { run_id: id, update } => UpdaterUpdate::Log {
                run_id: keep_foreign(id, &run_id),
                update,
            },
            UpdaterUpdate::Finished {
                run_id: id,
                completion,
            } => UpdaterUpdate::Finished {
                run_id: keep_foreign(id, &run_id),
                completion,
            },
        };
        let _ = self.0.borrow().runs[index].send(update);
    }

    pub(super) fn finish(&self, index: usize, code: Option<i32>, signal: Option<i32>) {
        self.send(
            index,
            UpdaterUpdate::Finished {
                run_id: String::new(),
                completion: Some(UpdateCompletion { code, signal }),
            },
        );
    }
}

impl UpdatePort for UpdateFake {
    fn list_proton_installs(&self) -> LocalFuture<Result<Vec<ProtonInstallOption>, ServiceError>> {
        self.log("proton");
        Box::pin(ready(Ok(vec![ProtonInstallOption {
            name: "Proton Test".to_owned(),
            path: PROTON.to_owned(),
            is_official: true,
        }])))
    }

    fn list_profiles(&self) -> LocalFuture<Result<UpdateProfileList, ServiceError>> {
        self.log("list");
        let backend = self.0.borrow();
        let list = match &backend.list_error {
            Some(message) => Err(error(ServiceErrorKind::Io, message)),
            None => Ok(UpdateProfileList {
                proton_run_profiles: backend.list.clone(),
                skipped: backend
                    .loads
                    .values()
                    .filter(|result| result.is_err())
                    .count(),
            }),
        };
        Box::pin(ready(list))
    }

    fn load_profile(&self, name: String) -> LocalFuture<Result<UpdateProfileSource, ServiceError>> {
        self.log(&format!("load:{name}"));
        let backend = self.0.borrow();
        let result = match backend.loads.get(&name) {
            Some(Err(message)) => Err(error(ServiceErrorKind::Io, message)),
            Some(Ok(source)) => Ok(source.clone()),
            None => Ok(source()),
        };
        Box::pin(ready(result))
    }

    fn validate(&self, request: UpdateGameForm) -> LocalFuture<UpdateValidationOutcome> {
        self.log("validate");
        self.0.borrow_mut().forms.push(request);
        let outcome = self
            .0
            .borrow()
            .validate
            .clone()
            .unwrap_or(UpdateValidationOutcome::Passed);
        Box::pin(ready(outcome))
    }

    fn start(
        &self,
        request: UpdateGameForm,
    ) -> LocalFuture<Result<crate::bridge::StartedUpdater, UpdateStartError>> {
        self.log("start");
        self.0.borrow_mut().forms.push(request);
        if let Some(failure) = self.0.borrow_mut().start_error.take() {
            return Box::pin(ready(Err(failure)));
        }
        let (tx, rx) = mpsc::unbounded_channel();
        let mut backend = self.0.borrow_mut();
        backend.runs.push(tx);
        let run_id = format!("update-{}", backend.runs.len());
        drop(backend);
        Box::pin(ready(Ok(crate::bridge::StartedUpdater {
            result: UpdateResult {
                succeeded: true,
                message: "Update executable launched.".to_owned(),
                helper_log_path: format!("/logs/{run_id}.log"),
                run_id,
            },
            feed: UpdaterFeed::new(channel_feed(rx)),
        })))
    }

    fn cancel(&self) -> LocalFuture<()> {
        self.log("cancel");
        Box::pin(ready(()))
    }
}

pub(super) fn source() -> UpdateProfileSource {
    UpdateProfileSource {
        proton_path: PROTON.to_owned(),
        prefix_path: PREFIX.to_owned(),
        steam_app_id: "1599470".to_owned(),
        custom_cover_art_path: "/covers/game.png".to_owned(),
    }
}

// ---------------------------------------------------------------- Review

#[derive(Default)]
pub(super) struct ReviewBackend {
    pub calls: Vec<String>,
    pub names: Vec<String>,
    pub profiles: Vec<ReviewProfile>,
    /// The next save's answer; `None` saves cleanly.
    pub result: Option<Result<(), String>>,
    /// Hold saves until the test resolves them explicitly.
    pub hold: bool,
    pub pending: Vec<mpsc::UnboundedSender<Result<(), ServiceError>>>,
}

#[derive(Clone, Default)]
pub(super) struct ReviewFake(pub(super) Rc<RefCell<ReviewBackend>>);

impl ReviewFake {
    pub(super) fn calls(&self) -> Vec<String> {
        self.0.borrow().calls.clone()
    }

    pub(super) fn resolve(&self, index: usize) {
        let _ = self.0.borrow().pending[index].send(Ok(()));
    }
}

impl InstallReviewPort for ReviewFake {
    fn save(&self, name: String, profile: ReviewProfile) -> LocalFuture<Result<(), ServiceError>> {
        let mut backend = self.0.borrow_mut();
        backend.calls.push(format!("save:{name}"));
        backend.names.push(name);
        backend.profiles.push(profile);
        let result =
            backend.result.take().unwrap_or(Ok(())).map_err(|message| {
                error(ServiceErrorKind::Validation { field: "profile" }, &message)
            });
        if backend.hold {
            let (tx, mut rx) = mpsc::unbounded_channel();
            backend.pending.push(tx);
            Box::pin(async move { rx.recv().await.unwrap_or(result) })
        } else {
            Box::pin(ready(result))
        }
    }
}

// ---------------------------------------------------------------- Run (unused)

/// The Run service is not exercised by these suites; the page mounts the Run
/// model beside the others, so this answers Proton discovery and nothing else.
#[derive(Clone, Default)]
pub(super) struct RunUnused;

impl RunExecutablePort for RunUnused {
    fn list_proton_installs(&self) -> LocalFuture<Result<Vec<ProtonInstallOption>, ServiceError>> {
        Box::pin(ready(Ok(Vec::new())))
    }
    fn preview(&self, _: RunExecutableForm) -> LocalFuture<Result<LaunchPreview, ServiceError>> {
        Box::pin(ready(Err(error(ServiceErrorKind::Unavailable, "unused"))))
    }
    fn validate(&self, _: RunExecutableForm) -> LocalFuture<RunValidationOutcome> {
        Box::pin(ready(RunValidationOutcome::Passed))
    }
    fn start(&self, _: RunExecutableForm) -> LocalFuture<Result<StartedRun, RunStartError>> {
        Box::pin(ready(Err(RunStartError::Cancelled)))
    }
    fn cancel(&self) -> LocalFuture<()> {
        Box::pin(ready(()))
    }
    fn stop(&self) -> LocalFuture<()> {
        Box::pin(ready(()))
    }
}

#[derive(Clone)]
pub(super) struct Chooser(pub(super) &'static str);

impl FileChooser for Chooser {
    fn choose(&self, _spec: PickerSpec) -> LocalFuture<Result<Option<String>, ServiceError>> {
        Box::pin(ready(Ok(Some(self.0.to_owned()))))
    }
}

// ---------------------------------------------------------------- Harness

pub(super) struct Opened<'a> {
    pub shell: Entity<Shell>,
    pub screen: Entity<InstallScreen>,
    pub install: InstallFake,
    pub update: UpdateFake,
    pub review: ReviewFake,
    pub cx: &'a mut VisualTestContext,
}

/// Opens the real shell on the Install & Run page with the three fakes; the
/// shell wires the page's tab and save hooks as in production.
pub(super) fn open(
    cx: &mut TestAppContext,
    install: InstallFake,
    update: UpdateFake,
    review: ReviewFake,
) -> Opened<'_> {
    let host = shell_host(&install, &update, &review);
    let (shell, cx) = open_shell(cx, host, Route::Install);
    let screen = shell
        .read_with(cx, |shell, _| shell.install().cloned())
        .expect("the native Install screen is built on its first visit");
    Opened {
        shell,
        screen,
        install,
        update,
        review,
        cx,
    }
}

/// Opens the real shell over `host` on `route` (keys bound, desk width).
pub(super) fn open_shell(
    cx: &mut TestAppContext,
    host: ShellHost,
    route: Route,
) -> (Entity<Shell>, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_component::init(cx);
        Theme::set_global(Theme::default(), cx);
        crosshook_widgets::focus::bind_keys(cx);
        crosshook_widgets::overlay::bind_keys(cx);
        crosshook_widgets::r#virtual::bind_keys(cx);
        crosshook_widgets::form::bind_keys(cx);
        crate::shell::actions::bind_keys(cx);
    });
    let (shell, cx) = cx.add_window_view(|window, cx| Shell::new(host, window, cx));
    cx.simulate_resize(size(px(1440.), px(900.)));
    shell.update_in(cx, |shell, window, cx| {
        shell.navigate(route, window, cx);
    });
    cx.run_until_parked();
    (shell, cx)
}

/// The shell host with only the Install & Run page's fakes.
pub(super) fn shell_host(
    install: &InstallFake,
    update: &UpdateFake,
    review: &ReviewFake,
) -> ShellHost {
    let clipboard = Rc::new(MemoryClipboard::default());
    ShellHost {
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
            run: Rc::new(RunUnused),
            install: Rc::new(install.clone()),
            update: Rc::new(update.clone()),
            review: Rc::new(review.clone()),
            review_editor: None,
            lutris: None,
            chooser: Rc::new(Chooser(INSTALLER)),
            clipboard,
            on_tab: None,
            on_saved: None,
        }),
        onboarding: None,
        instance_unguarded: false,
        controller_mode: false,
        collections: None,
        pad_layout: crosshook_widgets::icons::PadLayout::Xbox,
    }
}

impl Opened<'_> {
    pub(super) fn send_install(&mut self, intent: InstallIntent) {
        self.screen
            .update(self.cx, |screen, cx| screen.send_install(intent, cx));
        self.cx.run_until_parked();
    }

    pub(super) fn send_update(&mut self, intent: UpdateIntent) {
        self.screen
            .update(self.cx, |screen, cx| screen.send_update(intent, cx));
        self.cx.run_until_parked();
    }

    pub(super) fn set(&mut self, field: InstallField, value: &str) {
        self.send_install(InstallIntent::SetField {
            field,
            value: value.to_owned(),
        });
    }

    /// Fills the required inputs of a `proton_run` install and answers the
    /// suggested prefix (after the debounce) so the gate is ready.
    pub(super) fn fill(&mut self) {
        self.set(InstallField::ProfileName, "game");
        self.cx.executor().advance_clock(PREFIX_DELAY);
        self.cx.run_until_parked();
        for (field, value) in [
            (InstallField::DisplayName, "Game"),
            (InstallField::InstallerPath, INSTALLER),
            (InstallField::ProtonPath, PROTON),
        ] {
            self.set(field, value);
        }
    }

    /// Selects an Install form step sub-tab.
    pub(super) fn step(&mut self, step: crosshook_view_model::install::InstallStep) {
        self.screen
            .update(self.cx, |screen, cx| screen.select_install_step(step, cx));
        self.cx.run_until_parked();
    }

    /// Confirms and starts: validate, then start.
    pub(super) fn start(&mut self) {
        self.send_install(InstallIntent::StartConfirmed);
    }

    pub(super) fn stage(&self) -> InstallStage {
        self.screen
            .read_with(self.cx, |screen, _| screen.install_model().stage())
    }

    pub(super) fn update_stage(&self) -> UpdateStage {
        self.screen
            .read_with(self.cx, |screen, _| screen.update_model().stage())
    }

    pub(super) fn tab(&self) -> InstallTab {
        self.screen.read_with(self.cx, |screen, _| screen.tab())
    }

    /// Selects a tab as the strip does: through the shell, so the selection
    /// is a history push.
    pub(super) fn select_tab(&mut self, tab: InstallTab) {
        self.screen.update_in(self.cx, |screen, window, cx| {
            screen.select_tab(tab, window, cx);
        });
        self.cx.run_until_parked();
    }

    pub(super) fn overlay_depth(&self) -> usize {
        self.shell
            .read_with(self.cx, |shell, cx| shell.overlays().depth(cx))
    }

    pub(super) fn install_log_text(&self) -> String {
        self.screen
            .read_with(self.cx, |screen, _| screen.install.log.shown_text())
    }

    pub(super) fn update_log_text(&self) -> String {
        self.screen
            .read_with(self.cx, |screen, _| screen.update.log.shown_text())
    }

    pub(super) fn review_open(&self) -> bool {
        self.screen
            .read_with(self.cx, |screen, _| screen.install.review.is_open())
    }

    pub(super) fn run_tasks(&self) -> usize {
        self.screen
            .read_with(self.cx, |screen, _| screen.run_task_count())
    }

    /// Simulates a keystroke (down and up through the keymap, as the window
    /// would) and lets the shell settle.
    /// Tabs to the install review's candidate list (bounded).
    pub(super) fn focus_review_candidates(&mut self) {
        let mut seen = Vec::new();
        for _ in 0..80 {
            let focused = self.shell.read_with(self.cx, |shell, _| {
                shell
                    .focus()
                    .zones()
                    .focused()
                    .map(|id| id.as_str().to_owned())
            });
            if focused
                .as_deref()
                .is_some_and(|id| id.ends_with(super::review_modal::CANDIDATES))
            {
                return;
            }
            seen.extend(focused);
            self.key("tab");
        }
        panic!("the candidate list is not reached by Tab; walk {seen:?}");
    }

    pub(super) fn key(&mut self, key: &str) {
        self.cx.simulate_keystrokes(key);
        self.cx.run_until_parked();
    }

    /// Answers the confirm dialog on top: waits for its arm delay, moves to
    /// Confirm (it opens on Cancel) and activates it.
    pub(super) fn confirm(&mut self) {
        self.cx
            .executor()
            .advance_clock(crosshook_widgets::overlay::CONFIRM_ARM_DELAY);
        self.cx.run_until_parked();
        self.key("tab");
        self.key("enter");
    }
}

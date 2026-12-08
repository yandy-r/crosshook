//! The Install & Run page for the M3 pixel snapshots (YAN-3038): the real
//! shell on one of the page's three tabs over fakes that answer at once.
//! Each tab is driven to a settled, filled-in state through the screen's
//! public intents: the Install form named, pointed at its installer and a
//! detected Proton build, with the suggested prefix resolved; the Update
//! form with a saved profile selected and loaded; the Run executable form
//! with an executable and its command preview. The prefix and preview
//! debounces settle on the simulated clock. Nothing runs or streams.

use std::future::ready;
use std::rc::Rc;
use std::time::Duration;

use crosshook_ui::bridge::{
    InstallPort, InstallReviewPort, LocalFuture, ReviewProfile, RunExecutablePort,
    StartedInstaller, StartedRun, StartedUpdater, UnavailableChooser, UpdatePort,
};
use crosshook_ui::platform::clipboard::MemoryClipboard;
use crosshook_ui::screens::install::{InstallHost, InstallScreen, PREFIX_DELAY};
use crosshook_view_model::install::{
    InstallField, InstallGameForm, InstallIntent, InstallStartError, InstallStep, InstallTab,
    InstallValidationOutcome, RunExecutableForm, RunField, RunIntent, RunStartError,
    RunValidationOutcome, UpdateField, UpdateGameForm, UpdateIntent, UpdateProfileList,
    UpdateProfileSource, UpdateStartError, UpdateValidationOutcome,
};
use crosshook_view_model::launch::options::BundledPreset;
use crosshook_view_model::launch::preview::{EnvVar, EnvVarSource, ProtonSetup};
use crosshook_view_model::launch::{LaunchMethod, LaunchPreview};
use crosshook_view_model::profile::editor::ProtonInstallOption;
use crosshook_view_model::{ServiceError, ServiceErrorKind};
use gpui::{AnyWindowHandle, Entity, HeadlessAppContext};

use super::m3_shell;

/// The Run tab's preview debounce (the screen's private `PREVIEW_DELAY`,
/// Classic's 400 ms), plus a margin so the timer has surely fired.
const PREVIEW_SETTLE: Duration = Duration::from_millis(500);

const PROFILE: &str = "alpha-quest";
const GE_PROTON: &str = "/home/gamer/.local/share/Steam/compatibilitytools.d/GE-Proton10-4/proton";
const PREFIX: &str = "/home/gamer/.local/share/crosshook/prefixes/alpha-quest";
const INSTALLER: &str = "/home/gamer/Downloads/AlphaQuest/setup_alpha_quest_1.4.2.exe";
const UPDATER: &str = "/home/gamer/Downloads/AlphaQuest/patch_alpha_quest_1.4.3.exe";
const RUN_EXE: &str = "/home/gamer/Downloads/AlphaQuest/redist/vc_redist.x64.exe";
const RUN_PREFIX: &str = "/home/gamer/.local/share/crosshook/prefixes/alpha-quest/pfx";

/// Opens the shell on the Install & Run page's `tab`, filled in.
pub(super) fn open(
    cx: &mut HeadlessAppContext,
    viewport: (u32, u32),
    tab: InstallTab,
) -> anyhow::Result<AnyWindowHandle> {
    let mut host = m3_shell::base_host();
    host.install = Some(install_host());
    // The page is built when its route first draws, so a tab requested
    // before that is dropped (the shell's restore finds no page yet). Open
    // the page first, then select the tab as the strip does: a history push.
    let (window, shell) = m3_shell::open(cx, viewport, host, |shell, window, cx| {
        shell.navigate_to_install_tab(InstallTab::Install, window, cx);
    })?;
    if tab != InstallTab::Install {
        cx.update_window(window, |_, window, cx| {
            shell.update(cx, |shell, cx| {
                shell.navigate_to_install_tab(tab, window, cx);
            });
        })?;
        m3_shell::settle(cx, window)?;
    }
    let screen = cx
        .update(|cx| shell.read(cx).install().cloned())
        .ok_or_else(|| anyhow::anyhow!("the Install & Run page was not built"))?;
    m3_shell::ensure_route(cx, &shell, crosshook_ui::shell::Route::Install)?;
    let shown = cx.update(|cx| screen.read(cx).tab());
    anyhow::ensure!(shown == tab, "Install & Run shows {shown:?}, not {tab:?}");
    match tab {
        InstallTab::Install => fill_install(cx, &screen),
        InstallTab::Update => fill_update(cx, &screen),
        InstallTab::RunExecutable => fill_run(cx, &screen),
    }
    m3_shell::settle(cx, window)?;
    Ok(window)
}

/// Names the profile (and lets the suggested prefix resolve), then points
/// the form at its installer and a detected Proton build, on the Runtime
/// step so the detected builds and the resolved prefix show.
fn fill_install(cx: &mut HeadlessAppContext, screen: &Entity<InstallScreen>) {
    send_install(cx, screen, InstallField::ProfileName, PROFILE);
    cx.advance_clock(PREFIX_DELAY);
    cx.run_until_parked();
    for (field, value) in [
        (InstallField::DisplayName, "Alpha Quest"),
        (InstallField::SteamAppId, "1245620"),
        (InstallField::InstallerPath, INSTALLER),
        (InstallField::ProtonPath, GE_PROTON),
    ] {
        send_install(cx, screen, field, value);
    }
    cx.update(|cx| {
        screen.update(cx, |screen, cx| {
            screen.select_install_step(InstallStep::Runtime, cx);
        });
    });
    cx.run_until_parked();
}

fn send_install(
    cx: &mut HeadlessAppContext,
    screen: &Entity<InstallScreen>,
    field: InstallField,
    value: &str,
) {
    let intent = InstallIntent::SetField {
        field,
        value: value.to_owned(),
    };
    cx.update(|cx| screen.update(cx, |screen, cx| screen.send_install(intent, cx)));
    cx.run_until_parked();
}

/// Selects the saved profile (its runtime paths load at once) and names the
/// updater.
fn fill_update(cx: &mut HeadlessAppContext, screen: &Entity<InstallScreen>) {
    for intent in [
        UpdateIntent::SelectProfile {
            name: PROFILE.to_owned(),
        },
        UpdateIntent::SetField {
            field: UpdateField::UpdaterPath,
            value: UPDATER.to_owned(),
        },
    ] {
        cx.update(|cx| screen.update(cx, |screen, cx| screen.send_update(intent, cx)));
        cx.run_until_parked();
    }
}

/// Fills the executable, Proton and prefix, then lets the debounced
/// preview answer.
fn fill_run(cx: &mut HeadlessAppContext, screen: &Entity<InstallScreen>) {
    for (field, value) in [
        (RunField::ExecutablePath, RUN_EXE),
        (RunField::ProtonPath, GE_PROTON),
        (RunField::PrefixPath, RUN_PREFIX),
    ] {
        let intent = RunIntent::SetField {
            field,
            value: value.to_owned(),
        };
        cx.update(|cx| screen.update(cx, |screen, cx| screen.send(intent, cx)));
        cx.run_until_parked();
    }
    cx.advance_clock(PREVIEW_SETTLE);
    cx.run_until_parked();
    // The preview sits below the form: scroll the page to its end (layout
    // clamps the offset) so the launch pipeline and actions show.
    cx.update(|cx| {
        screen
            .read(cx)
            .scroll_handle()
            .set_offset(gpui::point(gpui::px(0.), gpui::px(-100_000.)));
    });
}

fn install_host() -> InstallHost {
    InstallHost {
        run: Rc::new(Fake),
        install: Rc::new(Fake),
        update: Rc::new(Fake),
        review: Rc::new(Fake),
        review_editor: None,
        lutris: None,
        chooser: Rc::new(UnavailableChooser),
        clipboard: Rc::new(MemoryClipboard::default()),
        on_tab: None,
        on_saved: None,
    }
}

/// Detected Proton builds, as the default Steam root reports them.
fn proton_installs() -> Vec<ProtonInstallOption> {
    vec![
        ProtonInstallOption {
            name: "GE-Proton10-4".to_owned(),
            path: GE_PROTON.to_owned(),
            is_official: false,
        },
        ProtonInstallOption {
            name: "Proton 9.0 (Beta)".to_owned(),
            path: "/home/gamer/.local/share/Steam/steamapps/common/Proton 9.0 (Beta)/proton"
                .to_owned(),
            is_official: true,
        },
        ProtonInstallOption {
            name: "Proton Experimental".to_owned(),
            path: "/home/gamer/.local/share/Steam/steamapps/common/Proton - Experimental/proton"
                .to_owned(),
            is_official: true,
        },
    ]
}

fn unused<T: 'static>(message: &str) -> LocalFuture<Result<T, ServiceError>> {
    Box::pin(ready(Err(ServiceError::new(
        ServiceErrorKind::Unavailable,
        message,
    ))))
}

/// One fake behind all four ports: every answer is immediate, and nothing
/// can start a run.
#[derive(Clone, Copy)]
struct Fake;

impl InstallPort for Fake {
    fn list_proton_installs(&self) -> LocalFuture<Result<Vec<ProtonInstallOption>, ServiceError>> {
        Box::pin(ready(Ok(proton_installs())))
    }

    fn resolve_default_prefix(&self, name: String) -> LocalFuture<Result<String, ServiceError>> {
        Box::pin(ready(Ok(format!(
            "/home/gamer/.local/share/crosshook/prefixes/{name}"
        ))))
    }

    fn validate(&self, _: InstallGameForm) -> LocalFuture<InstallValidationOutcome> {
        Box::pin(ready(InstallValidationOutcome::Passed))
    }

    fn start(
        &self,
        _: InstallGameForm,
    ) -> LocalFuture<Result<StartedInstaller, InstallStartError>> {
        Box::pin(ready(Err(InstallStartError::Cancelled)))
    }

    fn cancel(&self) -> LocalFuture<()> {
        Box::pin(ready(()))
    }

    fn bundled_presets(&self) -> LocalFuture<Result<Vec<BundledPreset>, ServiceError>> {
        Box::pin(ready(Ok(Vec::new())))
    }
}

impl UpdatePort for Fake {
    fn list_proton_installs(&self) -> LocalFuture<Result<Vec<ProtonInstallOption>, ServiceError>> {
        Box::pin(ready(Ok(proton_installs())))
    }

    fn list_profiles(&self) -> LocalFuture<Result<UpdateProfileList, ServiceError>> {
        Box::pin(ready(Ok(UpdateProfileList {
            proton_run_profiles: vec![
                PROFILE.to_owned(),
                "beta-frontier".to_owned(),
                "gamma-drift".to_owned(),
            ],
            skipped: 0,
        })))
    }

    fn load_profile(&self, _: String) -> LocalFuture<Result<UpdateProfileSource, ServiceError>> {
        Box::pin(ready(Ok(UpdateProfileSource {
            proton_path: GE_PROTON.to_owned(),
            prefix_path: PREFIX.to_owned(),
            steam_app_id: "1245620".to_owned(),
            custom_cover_art_path: String::new(),
        })))
    }

    fn validate(&self, _: UpdateGameForm) -> LocalFuture<UpdateValidationOutcome> {
        Box::pin(ready(UpdateValidationOutcome::Passed))
    }

    fn start(&self, _: UpdateGameForm) -> LocalFuture<Result<StartedUpdater, UpdateStartError>> {
        Box::pin(ready(Err(UpdateStartError::Cancelled)))
    }

    fn cancel(&self) -> LocalFuture<()> {
        Box::pin(ready(()))
    }
}

impl RunExecutablePort for Fake {
    fn list_proton_installs(&self) -> LocalFuture<Result<Vec<ProtonInstallOption>, ServiceError>> {
        Box::pin(ready(Ok(proton_installs())))
    }

    fn preview(&self, _: RunExecutableForm) -> LocalFuture<Result<LaunchPreview, ServiceError>> {
        Box::pin(ready(Ok(run_preview())))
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

impl InstallReviewPort for Fake {
    fn save(&self, _: String, _: ReviewProfile) -> LocalFuture<Result<(), ServiceError>> {
        unused("the review is not part of the snapshot")
    }
}

fn run_preview() -> LaunchPreview {
    let env = |key: &str, value: &str| EnvVar {
        key: key.to_owned(),
        value: value.to_owned(),
        source: EnvVarSource::ProtonRuntime,
    };
    LaunchPreview {
        resolved_method: LaunchMethod::ProtonRun,
        validation: Default::default(),
        environment: Some(vec![
            env(
                "STEAM_COMPAT_DATA_PATH",
                "/home/gamer/.local/share/crosshook/prefixes/alpha-quest",
            ),
            env(
                "STEAM_COMPAT_CLIENT_INSTALL_PATH",
                "/home/gamer/.local/share/Steam",
            ),
            env("WINEPREFIX", RUN_PREFIX),
        ]),
        cleared_variables: Vec::new(),
        wrappers: Some(Vec::new()),
        wrapper_details: Some(Vec::new()),
        effective_command: Some(format!("\"{GE_PROTON}\" run \"{RUN_EXE}\"")),
        directives_error: None,
        steam_launch_options: None,
        proton_setup: Some(ProtonSetup {
            wine_prefix_path: RUN_PREFIX.to_owned(),
            proton_executable: GE_PROTON.to_owned(),
        }),
        game_executable: RUN_EXE.to_owned(),
        game_executable_name: "vc_redist.x64.exe".to_owned(),
        trainer: None,
        umu_decision: None,
    }
}

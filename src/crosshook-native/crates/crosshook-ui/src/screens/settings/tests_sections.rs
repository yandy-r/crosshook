//! Settings through the real shell (M3-06): section controls send typed
//! partial patches and dedicated effects, and load or save failures surface
//! in the page.

use std::cell::RefCell;
use std::future::ready;
use std::rc::Rc;

use crosshook_view_model::error::{ServiceError, ServiceErrorKind};
use crosshook_view_model::settings::live_lists::LiveData;
use crosshook_view_model::settings::{
    ContrastChoice, ControllerChoice, MotionChoice, PageEffect, PageIntent, RendererChoice,
    RunnerChoice, SectionSave, SettingsPageModel, SettingsPatch, SettingsSection, SettingsSnapshot,
};
use crosshook_widgets::focus::FocusId;
use gpui::{Entity, TestAppContext, VisualTestContext};
use gpui_kit::test::TestWindowExt;

use super::nav_focus_id;
use super::tests::{open_with_runner, page, press};
use crate::bridge::{EffectRunner, LocalFuture};
use crate::shell::Shell;

/// What the fake settings service saw, and whether its saves fail.
#[derive(Default)]
pub(super) struct PageLog {
    pub(super) effects: Vec<PageEffect>,
    /// When set, every section save answers with this message.
    pub(super) fail: Option<&'static str>,
    /// When set, the initial load answers with this message.
    pub(super) load_fail: Option<&'static str>,
    /// Snapshot returned by loads and successful section saves.
    pub(super) snapshot: SettingsSnapshot,
    /// Live lists answer; `None` answers with the shared fixture.
    pub(super) live: Option<LiveData>,
}

/// The page's effect runner: loads defaults and answers each section save
/// at once (the bridge's debounce is not part of the page).
struct FakeService(Rc<RefCell<PageLog>>);

impl EffectRunner<SettingsPageModel> for FakeService {
    fn run(&self, effect: PageEffect) -> LocalFuture<Option<PageIntent>> {
        let mut log = self.0.borrow_mut();
        log.effects.push(effect.clone());
        let answer = match effect {
            PageEffect::Load => Some(match log.load_fail {
                Some(message) => {
                    PageIntent::LoadFailed(ServiceError::new(ServiceErrorKind::Io, message))
                }
                None => PageIntent::Loaded(log.snapshot.clone()),
            }),
            PageEffect::SaveSection { section, id, .. } => Some(PageIntent::SaveFinished {
                section,
                id,
                result: match log.fail {
                    Some(message) => Err(ServiceError::new(ServiceErrorKind::Io, message)),
                    None => Ok(log.snapshot.clone()),
                },
            }),
            PageEffect::LoadLiveData { seq } => Some(PageIntent::LiveDataLoaded {
                seq,
                data: log.live.clone().unwrap_or_else(super::tests::live_fixture),
            }),
            PageEffect::LoadRecentFiles => Some(PageIntent::RecentRefreshed(Ok(log
                .snapshot
                .recent_files
                .clone()))),
            PageEffect::SaveSteamKey { ref key } => Some(PageIntent::SteamKeyFinished(
                Ok(key.is_some()),
                key.clone().unwrap_or_default(),
            )),
            _ => None,
        };
        Box::pin(ready(answer))
    }
}

pub(super) fn open_page(
    cx: &mut TestAppContext,
    section: SettingsSection,
) -> (Entity<Shell>, &mut VisualTestContext, Rc<RefCell<PageLog>>) {
    let (view, cx, log, _) = open_page_with(cx, section, |_| {});
    (view, cx, log)
}

pub(super) fn open_page_with(
    cx: &mut TestAppContext,
    section: SettingsSection,
    configure: impl FnOnce(&mut PageLog),
) -> (
    Entity<Shell>,
    &mut VisualTestContext,
    Rc<RefCell<PageLog>>,
    super::tests::Shared,
) {
    let log = Rc::new(RefCell::new(PageLog::default()));
    configure(&mut log.borrow_mut());
    let (view, cx, shell_log) = open_with_runner(cx, section, Rc::new(FakeService(log.clone())));
    (view, cx, log, shell_log)
}

/// The patches of every save the page sent for `section`, in order.
pub(super) fn patches(log: &Rc<RefCell<PageLog>>, wanted: SettingsSection) -> Vec<SettingsPatch> {
    log.borrow()
        .effects
        .iter()
        .filter_map(|effect| match effect {
            PageEffect::SaveSection { section, patch, .. } if *section == wanted => {
                Some((**patch).clone())
            }
            _ => None,
        })
        .collect()
}

fn save_state(
    view: &Entity<Shell>,
    cx: &mut VisualTestContext,
    section: SettingsSection,
) -> SectionSave {
    page(view, cx).read_with(cx, |s, _| s.view_model().save_state(section))
}

fn section(view: &Entity<Shell>, cx: &mut VisualTestContext) -> SettingsSection {
    page(view, cx).read_with(cx, |s, _| s.view_model().section())
}

pub(super) fn drawn(view: &Entity<Shell>, cx: &mut VisualTestContext, id: &str) -> bool {
    let id = FocusId::from(id.to_owned());
    view.update_in(cx, |shell, window, cx| shell.focus_control(&id, window, cx))
}

pub(super) fn pick_select(view: &Entity<Shell>, cx: &mut VisualTestContext, id: &'static str) {
    press(view, cx, id);
    cx.simulate_keystrokes("down enter");
    cx.run_until_parked();
}

fn replace_text(view: &Entity<Shell>, cx: &mut VisualTestContext, id: &str, text: &str) {
    assert!(drawn(view, cx, id), "{id} is drawn");
    cx.run_until_parked();
    cx.simulate_keystrokes("secondary-a backspace");
    cx.simulate_input(text);
    cx.run_until_parked();
}

#[gpui::test]
fn edits_through_the_controls_send_each_sections_patch(cx: &mut TestAppContext) {
    let (view, cx, log) = open_page(cx, SettingsSection::General);
    assert_eq!(
        log.borrow().effects,
        [PageEffect::Load, PageEffect::LoadLiveData { seq: 1 }]
    );

    // General: Enter on the auto-load checkbox saves only that field.
    press(&view, cx, "settings.general.auto-load");
    assert_eq!(
        patches(&log, SettingsSection::General),
        [SettingsPatch {
            auto_load_last_profile: Some(true),
            ..SettingsPatch::default()
        }]
    );
    assert_eq!(
        save_state(&view, cx, SettingsSection::General),
        SectionSave::Saved
    );

    // Appearance through its nav entry, then the renderer select: open, Down, pick.
    press(&view, cx, nav_focus_id(SettingsSection::Appearance));
    assert_eq!(section(&view, cx), SettingsSection::Appearance);
    press(&view, cx, "settings.appearance.renderer");
    cx.simulate_keystrokes("down enter");
    cx.run_until_parked();
    let renderer = patches(&log, SettingsSection::Appearance);
    assert_eq!(
        renderer,
        [SettingsPatch {
            renderer: Some(RendererChoice::Vulkan),
            ..SettingsPatch::default()
        }],
        "the renderer pick is the only Appearance field saved"
    );
    let restart = page(&view, cx).read_with(cx, |s, _| s.view_model().restart_needed());
    assert!(restart, "a renderer change asks for a restart");

    // UI scale: replace the text by keystrokes; the last save carries 1.25.
    assert!(drawn(&view, cx, "settings.appearance.scale"));
    cx.run_until_parked();
    cx.simulate_keystrokes("secondary-a backspace");
    cx.simulate_input("1.25");
    cx.run_until_parked();
    let last = patches(&log, SettingsSection::Appearance)
        .pop()
        .expect("an Appearance save");
    assert_eq!(last.ui_scale, Some(1.25), "{last:?}");
    assert_eq!(
        save_state(&view, cx, SettingsSection::Appearance),
        SectionSave::Saved
    );
    assert!(
        patches(&log, SettingsSection::General).len() == 1,
        "Appearance edits never resave General"
    );
}

#[gpui::test]
fn a_failed_save_shows_the_section_error_and_retry_resends(cx: &mut TestAppContext) {
    let (view, cx, log) = open_page(cx, SettingsSection::General);
    log.borrow_mut().fail = Some("the settings file is read-only");

    press(&view, cx, "settings.general.auto-load");
    assert_eq!(
        save_state(&view, cx, SettingsSection::General),
        SectionSave::Failed("the settings file is read-only".into())
    );
    let retry = "settings.general.retry";
    assert!(drawn(&view, cx, retry), "the failed section offers Retry");

    // Retry while the service still fails: still failed, one more attempt.
    press(&view, cx, retry);
    assert_eq!(patches(&log, SettingsSection::General).len(), 2);
    assert!(matches!(
        save_state(&view, cx, SettingsSection::General),
        SectionSave::Failed(_)
    ));

    // The service recovers: Retry resends the same patch and the error clears.
    log.borrow_mut().fail = None;
    press(&view, cx, retry);
    let sent = patches(&log, SettingsSection::General);
    assert_eq!(sent.len(), 3);
    let expected = SettingsPatch {
        auto_load_last_profile: Some(true),
        ..SettingsPatch::default()
    };
    assert!(sent.iter().all(|patch| *patch == expected), "{sent:?}");
    assert_eq!(
        save_state(&view, cx, SettingsSection::General),
        SectionSave::Saved
    );
    assert!(!drawn(&view, cx, retry), "Retry leaves with the error");
}

#[gpui::test]
fn a_failed_load_draws_the_page_error_banner(cx: &mut TestAppContext) {
    let (view, cx, _, _) = open_page_with(cx, SettingsSection::General, |log| {
        log.load_fail = Some("settings.toml is unreadable");
    });
    let error = page(&view, cx).read_with(cx, |screen, _| {
        screen.view_model().load_error().map(str::to_owned)
    });
    assert_eq!(error.as_deref(), Some("settings.toml is unreadable"));

    cx.update(TestWindowExt::render_frame);
    let banner = cx.update(|window, _| window.find("settings.load-error"));
    assert_eq!(
        banner.label(),
        Some(
            "Settings could not be loaded: settings.toml is unreadable. Showing defaults; the file was not changed."
        )
    );
}

#[gpui::test]
fn the_runner_select_saves_the_global_runner_choice(cx: &mut TestAppContext) {
    let (view, cx, log) = open_page(cx, SettingsSection::Runner);
    pick_select(&view, cx, "settings.runner.preference");
    assert_eq!(
        patches(&log, SettingsSection::Runner),
        [SettingsPatch {
            runner: Some(RunnerChoice::Umu),
            ..SettingsPatch::default()
        }]
    );
}

#[gpui::test]
fn the_accessibility_selects_save_contrast_motion_and_controller_mode(cx: &mut TestAppContext) {
    let (view, cx, log) = open_page(cx, SettingsSection::Accessibility);
    pick_select(&view, cx, "settings.accessibility.contrast");
    pick_select(&view, cx, "settings.accessibility.motion");
    pick_select(&view, cx, "settings.accessibility.controller");
    assert_eq!(
        patches(&log, SettingsSection::Accessibility),
        [
            SettingsPatch {
                contrast: Some(ContrastChoice::On),
                ..SettingsPatch::default()
            },
            SettingsPatch {
                contrast: Some(ContrastChoice::On),
                motion: Some(MotionChoice::Reduced),
                ..SettingsPatch::default()
            },
            SettingsPatch {
                contrast: Some(ContrastChoice::On),
                motion: Some(MotionChoice::Reduced),
                controller: Some(ControllerChoice::On),
                ..SettingsPatch::default()
            },
        ]
    );
}

#[gpui::test]
fn prefix_dependency_path_browse_and_auto_install_save_through_the_controls(
    cx: &mut TestAppContext,
) {
    let (view, cx, log, shell_log) = open_page_with(cx, SettingsSection::PrefixDeps, |_| {});
    replace_text(
        &view,
        cx,
        "settings.prefix-deps.binary-path",
        "/usr/bin/winetricks",
    );
    shell_log.borrow_mut().pick = Some("/opt/tools/protontricks".into());
    press(&view, cx, "settings.prefix-deps.browse");
    press(&view, cx, "settings.prefix-deps.auto-install");
    let sent = patches(&log, SettingsSection::PrefixDeps);
    assert!(sent
        .iter()
        .any(|patch| { patch.protontricks_path.as_deref() == Some("/usr/bin/winetricks") }));
    assert!(sent
        .iter()
        .any(|patch| { patch.protontricks_path.as_deref() == Some("/opt/tools/protontricks") }));
    let last = sent.last().expect("auto-install save");
    assert_eq!(
        last.protontricks_path.as_deref(),
        Some("/opt/tools/protontricks")
    );
    assert_eq!(last.auto_install_prefix_deps, Some(true));
}

#[gpui::test]
fn include_prereleases_saves_the_proton_manager_default(cx: &mut TestAppContext) {
    let (view, cx, log) = open_page(cx, SettingsSection::ProtonDefaults);
    press(&view, cx, "settings.proton.prereleases");
    assert_eq!(
        patches(&log, SettingsSection::ProtonDefaults),
        [SettingsPatch {
            proton_include_prereleases: Some(true),
            ..SettingsPatch::default()
        }]
    );
}

#[gpui::test]
fn profiles_directory_browse_and_history_limit_save_through_the_controls(cx: &mut TestAppContext) {
    let (view, cx, log, shell_log) = open_page_with(cx, SettingsSection::Profiles, |log| {
        log.snapshot.active_profiles_directory = "/active/profiles".into();
        log.snapshot.resolved_profiles_directory = "/resolved/profiles".into();
    });
    replace_text(&view, cx, "settings.profiles.directory", "/typed/profiles");
    shell_log.borrow_mut().pick = Some("/picked/profiles".into());
    press(&view, cx, "settings.profiles.browse");
    replace_text(&view, cx, "settings.profiles.history-limit", "30");
    let paths = page(&view, cx).read_with(cx, |screen, _| {
        (
            screen
                .view_model()
                .snapshot()
                .active_profiles_directory
                .clone(),
            screen
                .view_model()
                .snapshot()
                .resolved_profiles_directory
                .clone(),
        )
    });
    assert_eq!(
        paths,
        (
            "/active/profiles".to_owned(),
            "/resolved/profiles".to_owned()
        )
    );
    let sent = patches(&log, SettingsSection::Profiles);
    assert!(sent
        .iter()
        .any(|patch| { patch.profiles_directory.as_deref() == Some("/typed/profiles") }));
    assert!(sent
        .iter()
        .any(|patch| { patch.profiles_directory.as_deref() == Some("/picked/profiles") }));
    let last = sent.last().expect("history-limit save");
    assert_eq!(last.profiles_directory.as_deref(), Some("/picked/profiles"));
    assert_eq!(last.config_history_max, Some(30));
}

#[gpui::test]
fn steamgriddb_controls_reveal_save_clear_and_open_the_key_link(cx: &mut TestAppContext) {
    let (view, cx, log, shell_log) = open_page_with(cx, SettingsSection::SteamGridDb, |log| {
        log.snapshot.has_steamgriddb_key = true;
    });
    assert!(drawn(&view, cx, "settings.steamgriddb.key"));
    assert!(drawn(&view, cx, "settings.steamgriddb.clear"));
    assert!(drawn(&view, cx, "settings.steamgriddb.get-key"));

    let revealed = |view: &Entity<Shell>, cx: &mut VisualTestContext| {
        page(view, cx).read_with(cx, |screen, cx| screen.secret.read(cx).revealed())
    };
    assert!(!revealed(&view, cx));
    press(&view, cx, "settings.steamgriddb.key.reveal");
    assert!(revealed(&view, cx));
    press(&view, cx, "settings.steamgriddb.key.reveal");
    assert!(!revealed(&view, cx));

    press(&view, cx, "settings.steamgriddb.get-key");
    assert_eq!(
        shell_log.borrow().links,
        ["https://www.steamgriddb.com/".to_owned()]
    );

    press(&view, cx, "settings.steamgriddb.clear");
    assert!(!drawn(&view, cx, "settings.steamgriddb.clear"));
    assert!(drawn(&view, cx, "settings.steamgriddb.key"));
    cx.simulate_input("replacement-key");
    cx.run_until_parked();
    press(&view, cx, "settings.steamgriddb.save");
    assert!(drawn(&view, cx, "settings.steamgriddb.clear"));

    let key_saves: Vec<Option<String>> = log
        .borrow()
        .effects
        .iter()
        .filter_map(|effect| match effect {
            PageEffect::SaveSteamKey { key } => {
                Some(key.as_ref().map(|key| key.expose().to_owned()))
            }
            _ => None,
        })
        .collect();
    assert_eq!(key_saves, [None, Some("replacement-key".to_owned())]);
}

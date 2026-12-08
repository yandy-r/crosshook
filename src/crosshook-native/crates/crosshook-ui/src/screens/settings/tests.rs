//! Storage Health and Diagnostic Export through the shell, driven like a
//! keyboard or controller user: scan → select → confirm → result → history,
//! and export → Open folder / Copy path; and General's Run setup wizard row.

use std::cell::RefCell;
use std::future::ready;
use std::path::PathBuf;
use std::rc::Rc;

use crosshook_view_model::error::ServiceError;
use crosshook_view_model::file_dialog::TypedPath;
use crosshook_view_model::settings::diagnostics::{
    DiagnosticsEffect, DiagnosticsIntent, DiagnosticsModel, ExportDone, ExportPhase,
};
use crosshook_view_model::settings::live_lists::{
    LiveData, ProviderEntry, RootEntry, ToolDetection,
};
use crosshook_view_model::settings::prefix_storage::{
    CleanupKind, CleanupOutcome, CleanupTarget, History, HistoryKind, HistoryRow, PrefixRow,
    PrefixStorageModel, StorageEffect, StorageIntent, StorageScan,
};
use crosshook_view_model::settings::{
    PageEffect, PageIntent, SettingsPageModel, SettingsSection, SettingsSnapshot,
};
use crosshook_widgets::focus::FocusId;
use crosshook_widgets::overlay::DismissOverlayBack;
use crosshook_widgets::theme::Theme;
use gpui::{px, size, App, Entity, TestAppContext, VisualTestContext};

use super::diagnostics::{COPY_PATH_ID, EXPORT_ID, OPEN_FOLDER_ID};
use super::prefix_storage::{target_focus_id, REMOVE_ID, SCAN_ID, SORT_ID};
use super::{DiagnosticsHost, SettingsHost, SettingsScreen};
use crate::bridge::{EffectRunner, LocalFuture};
use crate::platform::clipboard::Clipboard;
use crate::platform::dialogs::{
    FileDialogRequest, FileDialogs, PickOutcome, RecentList, TypedPathError,
};
use crate::platform::links::{ExternalLinks, LinkOpenError};
use crate::shell::layout::{LayoutLimits, LayoutPrefs};
use crate::shell::{Route, Shell, ShellHost};

const ORPHAN: &str = "/home/u/prefixes/orphan";
const STALE: &str = "/home/u/prefixes/active/drive_c/CrossHook/StagedTrainers/old";

#[derive(Default)]
pub(super) struct Log {
    storage: Vec<StorageEffect>,
    /// Synthetic prefixes (each with a stale staged trainer) that the scan
    /// reports after the two fixed ones.
    pub(super) extra_prefixes: usize,
    cleaned: bool,
    pub(super) exports: Vec<DiagnosticsEffect>,
    copied: Vec<String>,
    opened: Vec<PathBuf>,
    pub(super) links: Vec<String>,
    pub(super) pick: Option<PathBuf>,
    /// When set, the export runner answers with this error instead of a bundle.
    pub(super) export_error: Option<ServiceError>,
    /// Manage Launchers effects, and the launchers the fake lists.
    pub(super) launcher_effects: Vec<crosshook_view_model::settings::launchers::LaunchersEffect>,
    pub(super) launchers: Vec<crosshook_view_model::settings::launchers::LauncherRow>,
    pub(super) pending_launcher_list: Option<tokio::sync::oneshot::Receiver<()>>,
}

pub(super) type Shared = Rc<RefCell<Log>>;

fn target(kind: CleanupKind, path: &str, bytes: u64) -> CleanupTarget {
    CleanupTarget {
        kind,
        prefix_path: path.into(),
        target_path: path.into(),
        display: path.replace("/home/u", "~"),
        bytes,
    }
}

fn scan(extra_prefixes: usize) -> StorageScan {
    let mut scan = StorageScan {
        scanned_at: "2026-12-01T00:00:00Z".into(),
        prefixes: vec![
            PrefixRow {
                path: ORPHAN.into(),
                display: "~/prefixes/orphan".into(),
                total_bytes: 4096,
                staged_bytes: 0,
                is_orphan: true,
                profiles: Vec::new(),
                stale_count: 0,
            },
            PrefixRow {
                path: "/home/u/prefixes/active".into(),
                display: "~/prefixes/active".into(),
                total_bytes: 8192,
                staged_bytes: 512,
                is_orphan: false,
                profiles: vec!["Game".into()],
                stale_count: 1,
            },
        ],
        targets: vec![
            target(CleanupKind::OrphanPrefix, ORPHAN, 4096),
            target(CleanupKind::StaleStagedTrainer, STALE, 512),
        ],
        inventory_incomplete: false,
    };
    for n in 0..extra_prefixes {
        let path = format!("/home/u/prefixes/game-{n:04}");
        let stale = format!("{path}/drive_c/CrossHook/StagedTrainers/old");
        scan.prefixes.push(PrefixRow {
            display: path.replace("/home/u", "~"),
            path: path.clone(),
            total_bytes: 1_000_000 + n as u64,
            staged_bytes: 256,
            is_orphan: false,
            profiles: vec![format!("Game {n}")],
            stale_count: 1,
        });
        scan.targets.push(CleanupTarget {
            kind: CleanupKind::StaleStagedTrainer,
            prefix_path: path,
            display: stale.replace("/home/u", "~"),
            target_path: stale,
            bytes: 256,
        });
    }
    scan
}

struct FakeStorage(Shared);

impl EffectRunner<PrefixStorageModel> for FakeStorage {
    fn run(&self, effect: StorageEffect) -> LocalFuture<Option<StorageIntent>> {
        let mut log = self.0.borrow_mut();
        log.storage.push(effect.clone());
        let answer = match effect {
            StorageEffect::LoadHistory => {
                let rows = if log.cleaned {
                    vec![HistoryRow {
                        created_at: "2026-12-01T00:00:00Z".into(),
                        kind: HistoryKind::Target(CleanupKind::OrphanPrefix),
                        display: "~/prefixes/orphan".into(),
                        result: "deleted".into(),
                        reason: None,
                        bytes: 0,
                    }]
                } else {
                    Vec::new()
                };
                Some(StorageIntent::HistoryLoaded(Ok(History::Rows(rows))))
            }
            StorageEffect::Scan => Some(StorageIntent::Scanned(Ok(scan(log.extra_prefixes)))),
            StorageEffect::CancelScan => None,
            StorageEffect::Cleanup(targets) => {
                log.cleaned = true;
                Some(StorageIntent::CleanedUp(Ok(CleanupOutcome {
                    deleted: targets.len(),
                    reclaimed_bytes: targets.iter().map(|t| t.bytes).sum(),
                    skipped: Vec::new(),
                })))
            }
        };
        Box::pin(ready(answer))
    }
}

struct FakeExport(Shared);

impl EffectRunner<DiagnosticsModel> for FakeExport {
    fn run(&self, effect: DiagnosticsEffect) -> LocalFuture<Option<DiagnosticsIntent>> {
        self.0.borrow_mut().exports.push(effect.clone());
        let failure = self.0.borrow().export_error.clone();
        let answer = match effect {
            DiagnosticsEffect::Export { .. } if failure.is_some() => {
                failure.map(|error| DiagnosticsIntent::Exported(Err(error)))
            }
            DiagnosticsEffect::Export { path, .. } => {
                Some(DiagnosticsIntent::Exported(Ok(ExportDone {
                    display: path.display().to_string().replace("/home/u", "~"),
                    path,
                    summary: "1 profiles, 2 log files, 0 Proton installs".into(),
                })))
            }
            _ => None,
        };
        Box::pin(ready(answer))
    }
}

struct FakeClipboard(Shared);

impl Clipboard for FakeClipboard {
    fn write_text(&self, text: &str, _: &mut App) {
        self.0.borrow_mut().copied.push(text.to_owned());
    }
    fn read_text(&self, _: &App) -> Option<String> {
        None
    }
}

struct FakeDialogs(Shared);

impl FileDialogs for FakeDialogs {
    fn pick(&self, _: FileDialogRequest, _: &mut App) -> LocalFuture<PickOutcome> {
        let outcome = match self.0.borrow().pick.clone() {
            Some(path) => PickOutcome::Picked(vec![path.into()]),
            None => PickOutcome::Cancelled,
        };
        Box::pin(ready(outcome))
    }
    fn resolve_typed(
        &self,
        _: FileDialogRequest,
        _: String,
    ) -> LocalFuture<Result<TypedPath, TypedPathError>> {
        Box::pin(ready(Err(TypedPathError::NotFound)))
    }
    fn remember(&self, _: RecentList, _: Vec<PathBuf>) {}
}

struct FakeLinks(Shared);

impl ExternalLinks for FakeLinks {
    fn open(&self, url: String, _: &mut App) -> LocalFuture<Result<(), LinkOpenError>> {
        self.0.borrow_mut().links.push(url);
        Box::pin(ready(Ok(())))
    }
}

struct Defaults;

/// Live lists the fake runners answer with: two installable providers,
/// one writable and one read-only root, and a detected protontricks.
pub(super) fn live_fixture() -> LiveData {
    LiveData {
        providers: Some(vec![
            ProviderEntry {
                id: "ge-proton".into(),
                display_name: "GE-Proton".into(),
                supports_install: true,
            },
            ProviderEntry {
                id: "proton-cachyos".into(),
                display_name: "Proton-CachyOS".into(),
                supports_install: true,
            },
        ]),
        roots: Some(vec![
            RootEntry {
                path: "/home/u/.steam/root/compatibilitytools.d".into(),
                writable: true,
            },
            RootEntry {
                path: "/usr/share/steam/compatibilitytools.d".into(),
                writable: false,
            },
        ]),
        protontricks: Some(ToolDetection::Found {
            binary_name: "protontricks".into(),
            source: "path".into(),
        }),
    }
}

impl EffectRunner<SettingsPageModel> for Defaults {
    fn run(&self, effect: PageEffect) -> LocalFuture<Option<PageIntent>> {
        let answer = match effect {
            PageEffect::Load => Some(PageIntent::Loaded(SettingsSnapshot::default())),
            PageEffect::LoadLiveData { seq } => Some(PageIntent::LiveDataLoaded {
                seq,
                data: live_fixture(),
            }),
            _ => None,
        };
        Box::pin(ready(answer))
    }
}

pub(super) fn open(
    cx: &mut TestAppContext,
    section: SettingsSection,
) -> (Entity<Shell>, &mut VisualTestContext, Shared) {
    open_with(cx, section, None, Rc::new(Defaults))
}

/// [`open`] with `runner` answering the page's effects (load, saves).
pub(super) fn open_with_runner(
    cx: &mut TestAppContext,
    section: SettingsSection,
    runner: Rc<dyn EffectRunner<SettingsPageModel>>,
) -> (Entity<Shell>, &mut VisualTestContext, Shared) {
    open_with(cx, section, None, runner)
}

fn open_with(
    cx: &mut TestAppContext,
    section: SettingsSection,
    setup_wizard: Option<super::SetupWizardFn>,
    runner: Rc<dyn EffectRunner<SettingsPageModel>>,
) -> (Entity<Shell>, &mut VisualTestContext, Shared) {
    let log: Shared = Rc::default();
    let opened = log.clone();
    let settings = SettingsHost {
        runner,
        dialogs: Rc::new(FakeDialogs(log.clone())),
        links: Rc::new(FakeLinks(log.clone())),
        on_section: None,
        setup_wizard,
        restart: None,
        on_appearance: None,
        runtime_services: None,
        storage: Some(Rc::new(FakeStorage(log.clone()))),
        diagnostics: Some(DiagnosticsHost {
            runner: Rc::new(FakeExport(log.clone())),
            open_folder: Rc::new(move |path, _| {
                opened.borrow_mut().opened.push(path);
                Box::pin(ready(Ok(())))
            }),
            clipboard: Rc::new(FakeClipboard(log.clone())),
        }),
        launchers: Some(Rc::new(super::tests_launchers::FakeLaunchers(log.clone()))),
    };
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
        open_classic: Rc::new(|_, _, _| panic!("Settings is ported")),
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
        settings: Some(settings),
        install: None,
        onboarding: None,
        nags: None,
        instance_unguarded: false,
        controller_mode: false,
        collections: None,
        pad_layout: crosshook_widgets::icons::PadLayout::Xbox,
    };
    cx.update(|cx| {
        Theme::set_global(Theme::default(), cx);
        gpui_kit::init(cx);
        crate::platform::kit_theme::apply(&Theme::default(), cx);
        crosshook_widgets::focus::bind_keys(cx);
        crosshook_widgets::overlay::bind_keys(cx);
        crosshook_widgets::r#virtual::bind_keys(cx);
        crate::shell::actions::bind_keys(cx);
    });
    let (view, cx) = cx.add_window_view(|window, cx| Shell::new(host, window, cx));
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    view.update_in(cx, |shell, window, cx| {
        shell.navigate(Route::Settings, window, cx);
    });
    cx.run_until_parked();
    view.update_in(cx, |shell, window, cx| {
        shell.navigate_to_settings_section(section, window, cx);
    });
    cx.run_until_parked();
    (view, cx, log)
}

pub(super) fn page(view: &Entity<Shell>, cx: &mut VisualTestContext) -> Entity<SettingsScreen> {
    view.read_with(cx, |shell, _| shell.settings().cloned().expect("settings"))
}

pub(super) fn press(view: &Entity<Shell>, cx: &mut VisualTestContext, id: impl Into<FocusId>) {
    let id = id.into();
    let done = view.update_in(cx, |shell, window, cx| shell.focus_control(&id, window, cx));
    assert!(done, "could not focus {id}");
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
}

pub(super) fn depth(view: &Entity<Shell>, cx: &mut VisualTestContext) -> usize {
    view.read_with(cx, |shell, cx| shell.overlays().depth(cx))
}

fn cleanups(log: &Shared) -> Vec<Vec<CleanupTarget>> {
    log.borrow()
        .storage
        .iter()
        .filter_map(|effect| match effect {
            StorageEffect::Cleanup(targets) => Some(targets.clone()),
            _ => None,
        })
        .collect()
}

#[gpui::test]
fn scan_select_confirm_cleans_up_and_the_history_row_appears(cx: &mut TestAppContext) {
    let (view, cx, log) = open(cx, SettingsSection::StorageHealth);
    assert_eq!(log.borrow().storage, [StorageEffect::LoadHistory]);

    press(&view, cx, SCAN_ID);
    let screen = page(&view, cx);
    assert!(screen.read_with(cx, |s, _| s.storage_model().scan().is_some()));
    press(&view, cx, SORT_ID);
    let order = screen.read_with(cx, |s, _| s.storage_model().size_order());
    assert_eq!(
        order,
        crosshook_view_model::settings::prefix_storage::SizeOrder::SmallestFirst
    );

    // Select the orphan (largest first), then ask for the cleanup.
    press(&view, cx, target_focus_id(0));
    press(&view, cx, REMOVE_ID);
    assert_eq!(depth(&view, cx), 1, "the confirmation is open");
    // B (gamepad back) closes it and answers no: nothing is deleted.
    cx.dispatch_action(DismissOverlayBack);
    cx.run_until_parked();
    assert_eq!(depth(&view, cx), 0);
    assert!(cleanups(&log).is_empty());
    // Escape closes it the same way.
    press(&view, cx, REMOVE_ID);
    assert_eq!(depth(&view, cx), 1);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(depth(&view, cx), 0);
    assert!(cleanups(&log).is_empty(), "Escape deletes nothing");

    press(&view, cx, REMOVE_ID);
    assert_eq!(depth(&view, cx), 1);
    // Focus opens on Cancel: Enter (A) answers no.
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(cleanups(&log).is_empty(), "Cancel deletes nothing");

    press(&view, cx, REMOVE_ID);
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    cx.simulate_keystrokes("tab enter");
    cx.run_until_parked();
    assert_eq!(
        cleanups(&log),
        [vec![target(CleanupKind::OrphanPrefix, ORPHAN, 4096)]],
        "exactly the confirmed target"
    );
    let (outcome, history) = screen.read_with(cx, |s, _| {
        let vm = s.storage_model();
        (vm.outcome().cloned(), vm.history().clone())
    });
    assert_eq!(
        outcome.map(|o| (o.deleted, o.reclaimed_bytes)),
        Some((1, 4096))
    );
    let History::Rows(rows) = history else {
        panic!("history rows expected");
    };
    assert_eq!(rows.len(), 1, "the cleanup's audit row appears");
    // The cleanup is followed by a fresh scan.
    assert_eq!(
        log.borrow().storage.last(),
        Some(&StorageEffect::LoadHistory)
    );
    assert!(
        log.borrow()
            .storage
            .iter()
            .filter(|e| **e == StorageEffect::Scan)
            .count()
            >= 2
    );
}

#[gpui::test]
fn export_writes_the_picked_file_then_open_folder_and_copy_path_work(cx: &mut TestAppContext) {
    let (view, cx, log) = open(cx, SettingsSection::DiagnosticExport);
    let file = PathBuf::from("/home/u/bug/crosshook-diagnostics.tar.gz");
    log.borrow_mut().pick = Some(file.clone());

    press(&view, cx, EXPORT_ID);
    assert_eq!(
        log.borrow().exports,
        [DiagnosticsEffect::Export {
            path: file.clone(),
            // The portal's save dialog owns overwrite confirmation.
            replace: true,
            redact_paths: true,
        }]
    );
    let screen = page(&view, cx);
    let done = screen.read_with(cx, |s, _| s.diagnostics_model().done().cloned());
    assert_eq!(
        done.map(|d| d.display),
        Some("~/bug/crosshook-diagnostics.tar.gz".into())
    );

    press(&view, cx, OPEN_FOLDER_ID);
    assert_eq!(log.borrow().opened, std::slice::from_ref(&file));
    press(&view, cx, COPY_PATH_ID);
    assert_eq!(log.borrow().copied, [file.display().to_string()]);
}

#[gpui::test]
fn a_cancelled_save_dialog_exports_nothing(cx: &mut TestAppContext) {
    let (view, cx, log) = open(cx, SettingsSection::DiagnosticExport);
    press(&view, cx, EXPORT_ID);
    assert!(log.borrow().exports.is_empty());
    let phase = page(&view, cx).read_with(cx, |s, _| s.diagnostics_model().phase());
    assert_eq!(phase, ExportPhase::Idle);
}

#[gpui::test]
fn general_runs_the_setup_wizard_only_when_the_shell_can_open_it(cx: &mut TestAppContext) {
    use super::general::SETUP_WIZARD_ID;

    let (view, cx, _) = open(cx, SettingsSection::General);
    let drawn = view.update_in(cx, |shell, window, cx| {
        shell.focus_control(&FocusId::from(SETUP_WIZARD_ID), window, cx)
    });
    assert!(!drawn, "no callback, no row");
}

#[gpui::test]
fn the_setup_wizard_button_calls_the_shell_callback(cx: &mut TestAppContext) {
    use super::general::SETUP_WIZARD_ID;

    let runs = Rc::new(std::cell::Cell::new(0));
    let counted = runs.clone();
    let (view, cx, _) = open_with(
        cx,
        SettingsSection::General,
        Some(Rc::new(move |_, _| counted.set(counted.get() + 1))),
        Rc::new(Defaults),
    );
    press(&view, cx, SETUP_WIZARD_ID);
    assert_eq!(runs.get(), 1, "Enter on the button opens the wizard once");
}

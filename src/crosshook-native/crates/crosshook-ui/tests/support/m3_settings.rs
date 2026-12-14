//! Settings sections over deterministic fakes for the M3 pixel snapshots
//! (YAN-3038): Storage Health after a scan (with a past cleanup in the
//! history), Diagnostic Export after a finished export, and Advanced with no
//! runtime session (its static cards). Nothing is read from a store or the
//! host.

use std::future::ready;
use std::path::PathBuf;
use std::rc::Rc;

use crosshook_ui::bridge::{EffectRunner, LocalFuture};
use crosshook_ui::platform::clipboard::Clipboard;
use crosshook_ui::platform::dialogs::{
    FileDialogRequest, FileDialogs, PickOutcome, RecentList, TypedPathError,
};
use crosshook_ui::platform::links::{ExternalLinks, LinkOpenError};
use crosshook_ui::screens::settings::{DiagnosticsHost, SettingsHost};
use crosshook_ui::shell::Route;
use crosshook_view_model::file_dialog::TypedPath;
use crosshook_view_model::settings::diagnostics::{
    DiagnosticsEffect, DiagnosticsIntent, DiagnosticsModel, ExportDone,
};
use crosshook_view_model::settings::prefix_storage::{
    CleanupKind, CleanupTarget, History, HistoryKind, HistoryRow, PrefixRow, PrefixStorageModel,
    StorageEffect, StorageIntent, StorageScan,
};
use crosshook_view_model::settings::{
    PageEffect, PageIntent, SettingsPageModel, SettingsSection, SettingsSnapshot,
};
use gpui::{AnyWindowHandle, App, HeadlessAppContext};

use super::m3_shell;

const HOME: &str = "/home/gamer";
const BUNDLE: &str = "/home/gamer/Documents/crosshook-diagnostics-2026-12-01.tar.gz";

/// Opens the shell on `section` of Settings, driven to its settled state.
pub(super) fn open(
    cx: &mut HeadlessAppContext,
    viewport: (u32, u32),
    section: SettingsSection,
) -> anyhow::Result<AnyWindowHandle> {
    let mut host = m3_shell::base_host();
    host.settings = settings_host();
    let (window, shell) = m3_shell::open(cx, viewport, host, |shell, window, cx| {
        shell.navigate(Route::Settings, window, cx);
        shell.navigate_to_settings_section(section, window, cx);
    })?;
    let screen = cx.update(|cx| shell.read(cx).settings().clone());
    m3_shell::ensure_route(cx, &shell, Route::Settings)?;
    let shown = cx.update(|cx| screen.read(cx).view_model().section());
    anyhow::ensure!(
        shown == section,
        "Settings shows {shown:?}, not {section:?}"
    );
    match section {
        SettingsSection::StorageHealth => {
            cx.update(|cx| {
                screen.update(cx, |screen, cx| {
                    screen.storage_send(StorageIntent::Scan, cx);
                });
            });
            cx.run_until_parked();
            cx.update(|cx| {
                screen.update(cx, |screen, cx| {
                    screen.storage_send(StorageIntent::ToggleTarget(stale_trainer(0)), cx);
                });
            });
        }
        SettingsSection::DiagnosticExport => {
            cx.update(|cx| {
                screen.update(cx, |screen, cx| {
                    screen.diagnostics_send(DiagnosticsIntent::Export, cx);
                });
            });
        }
        _ => {}
    }
    m3_shell::settle(cx, window)?;
    Ok(window)
}

/// The deterministic Settings page: default settings, a past storage scan and export, and no
/// appearance change to the snapshot's theme.
pub(super) fn settings_host() -> SettingsHost {
    SettingsHost {
        runner: Rc::new(Page),
        runtime_services: None,
        dialogs: Rc::new(Dialogs),
        links: Rc::new(Links),
        on_section: None,
        setup_wizard: None,
        restart: None,
        // The theme is the snapshot's (standard or high contrast): without
        // this hook the page would apply the default settings' appearance
        // to the global theme and undo the high-contrast run.
        on_appearance: Some(Rc::new(|_, _, _, _, _, _| {})),
        storage: Some(Rc::new(Storage)),
        diagnostics: Some(DiagnosticsHost {
            runner: Rc::new(Export),
            open_folder: Rc::new(|_, _| Box::pin(ready(Ok(())))),
            clipboard: Rc::new(NoClipboard),
        }),
        launchers: None,
    }
}

/// The page runner: default settings, nothing else answers.
struct Page;

impl EffectRunner<SettingsPageModel> for Page {
    fn run(&self, effect: PageEffect) -> LocalFuture<Option<PageIntent>> {
        let answer = match effect {
            PageEffect::Load => Some(PageIntent::Loaded(SettingsSnapshot::default())),
            _ => None,
        };
        Box::pin(ready(answer))
    }
}

fn home(path: &str) -> String {
    path.replacen(HOME, "~", 1)
}

fn prefix(name: &str) -> String {
    format!("{HOME}/Games/prefixes/{name}")
}

const GAMES: [(&str, &str, u64, u64); 3] = [
    ("alpha-quest", "Alpha Quest", 7_812_345_678, 48_234_496),
    ("beacon-run", "Beacon Run", 3_221_225_472, 12_582_912),
    ("cinder-fall", "Cinder Fall", 1_610_612_736, 0),
];
const ORPHAN: (&str, u64) = ("delta-legacy", 2_469_606_195);

fn stale_trainer(index: usize) -> String {
    format!(
        "{}/drive_c/CrossHook/StagedTrainers/old-trainer",
        prefix(GAMES[index].0)
    )
}

fn scan() -> StorageScan {
    let mut prefixes = Vec::new();
    let mut targets = Vec::new();
    for (index, (dir, game, total, staged)) in GAMES.iter().enumerate() {
        let path = prefix(dir);
        let stale = usize::from(*staged > 0);
        prefixes.push(PrefixRow {
            display: home(&path),
            path: path.clone(),
            total_bytes: *total,
            staged_bytes: *staged,
            is_orphan: false,
            profiles: vec![(*game).to_owned()],
            stale_count: stale,
        });
        if *staged > 0 {
            let target = stale_trainer(index);
            targets.push(CleanupTarget {
                kind: CleanupKind::StaleStagedTrainer,
                prefix_path: path,
                display: home(&target),
                target_path: target,
                bytes: *staged,
            });
        }
    }
    let orphan = prefix(ORPHAN.0);
    prefixes.push(PrefixRow {
        display: home(&orphan),
        path: orphan.clone(),
        total_bytes: ORPHAN.1,
        staged_bytes: 0,
        is_orphan: true,
        profiles: Vec::new(),
        stale_count: 0,
    });
    targets.insert(
        0,
        CleanupTarget {
            kind: CleanupKind::OrphanPrefix,
            prefix_path: orphan.clone(),
            display: home(&orphan),
            target_path: orphan,
            bytes: ORPHAN.1,
        },
    );
    StorageScan {
        scanned_at: "2026-12-01T14:30:00Z".into(),
        prefixes,
        targets,
        inventory_incomplete: false,
    }
}

/// A past cleanup: its total and the one prefix it removed.
fn history() -> History {
    History::Rows(vec![
        HistoryRow {
            created_at: "2026-11-24T09:15:00Z".into(),
            kind: HistoryKind::Summary,
            display: String::new(),
            result: "deleted".into(),
            reason: None,
            bytes: 1_073_741_824,
        },
        HistoryRow {
            created_at: "2026-11-24T09:15:00Z".into(),
            kind: HistoryKind::Target(CleanupKind::OrphanPrefix),
            display: home(&prefix("echo-old")),
            result: "deleted".into(),
            reason: None,
            bytes: 0,
        },
    ])
}

struct Storage;

impl EffectRunner<PrefixStorageModel> for Storage {
    fn run(&self, effect: StorageEffect) -> LocalFuture<Option<StorageIntent>> {
        let answer = match effect {
            StorageEffect::LoadHistory => Some(StorageIntent::HistoryLoaded(Ok(history()))),
            StorageEffect::Scan => Some(StorageIntent::Scanned(Ok(scan()))),
            StorageEffect::CancelScan | StorageEffect::Cleanup(_) => None,
        };
        Box::pin(ready(answer))
    }
}

struct Export;

impl EffectRunner<DiagnosticsModel> for Export {
    fn run(&self, effect: DiagnosticsEffect) -> LocalFuture<Option<DiagnosticsIntent>> {
        let answer = match effect {
            DiagnosticsEffect::Export { path, .. } => {
                Some(DiagnosticsIntent::Exported(Ok(ExportDone {
                    display: home(&path.display().to_string()),
                    path,
                    summary: "3 profiles, 6 log files, 2 Proton installs".into(),
                })))
            }
            _ => None,
        };
        Box::pin(ready(answer))
    }
}

/// The save dialog picks the bundle path at once.
struct Dialogs;

impl FileDialogs for Dialogs {
    fn pick(&self, _: FileDialogRequest, _: &mut App) -> LocalFuture<PickOutcome> {
        Box::pin(ready(PickOutcome::Picked(vec![
            PathBuf::from(BUNDLE).into()
        ])))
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

struct Links;

impl ExternalLinks for Links {
    fn open(&self, _: String, _: &mut App) -> LocalFuture<Result<(), LinkOpenError>> {
        Box::pin(ready(Ok(())))
    }
}

struct NoClipboard;

impl Clipboard for NoClipboard {
    fn write_text(&self, _: &str, _: &mut App) {}
    fn read_text(&self, _: &App) -> Option<String> {
        None
    }
}

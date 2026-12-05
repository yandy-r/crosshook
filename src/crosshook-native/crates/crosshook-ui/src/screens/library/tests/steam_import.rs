//! Import from Steam in the real shell, driven by keys, on Classic's mock Steam library
//! (`src/lib/mocks/handlers/steam-library.ts`): the gpui counterpart of the Classic smoke test
//! `library steam import › Import from Steam opens the dialog, imports one game, and shows the
//! summary`, plus the empty library's button, the import lock and a failed scan.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::future::ready;
use std::rc::Rc;

use crosshook_view_model::library::steam_import::{
    SteamGame, SteamImportResult, SteamImportStage, SteamImportedProfile, SteamScan,
    SteamSkipReason, SteamSkippedApp,
};
use crosshook_view_model::{ServiceError, ServiceErrorKind};
use crosshook_widgets::focus::FocusId;
use gpui::{Entity, TestAppContext, VisualTestContext};
use tokio::sync::oneshot;

use super::{
    card, focus, library_backend, open_host, screen, shell_host, visible, Backend, Harness,
};
use crate::bridge::{LocalFuture, SteamImportPort, UiEvent};
use crate::screens::library::steam_import::{row_suffix, CLEAR_ALL, CLOSE, CONFIRM, SKIPPED};
use crate::shell::Shell;

pub(super) const TOOLBAR: &str = "library.import-steam";
const EMPTY: &str = "library.empty.import-steam";

fn game(app_id: &str, name: &str, exe: bool, proton: bool) -> SteamGame {
    SteamGame {
        app_id: app_id.to_owned(),
        name: name.to_owned(),
        existing_profile: None,
        has_executable: exe,
        has_proton: proton,
    }
}

/// Classic's mock scan: three games in backend order and two skipped apps.
fn classic_fixture() -> SteamScan {
    SteamScan {
        games: vec![
            game("9999020", "Dev Arena", false, true),
            game("9999030", "Mock Racer", true, false),
            game("9999010", "Synthetic Odyssey", true, true),
        ],
        skipped: vec![
            SteamSkippedApp {
                app_id: "9999040".to_owned(),
                name: "Synthetic Redistributables".to_owned(),
                reason: SteamSkipReason::Tool,
            },
            SteamSkippedApp {
                app_id: "9999050".to_owned(),
                name: "Native Penguin".to_owned(),
                reason: SteamSkipReason::NativeLinux,
            },
        ],
        diagnostics: Vec::new(),
    }
}

#[derive(Default)]
pub(super) struct SteamBackend {
    pub(super) scans: VecDeque<Result<SteamScan, ServiceError>>,
    scan_calls: usize,
    imports: Vec<Vec<String>>,
    /// Holds the next import open until the test answers it.
    pub(super) hold_import: bool,
    /// Leaves every scan unanswered, so the dialog stays on Scanning.
    pub(super) hold_scan: bool,
    pub(super) held: Option<oneshot::Sender<Result<SteamImportResult, ServiceError>>>,
}

/// A fake `SteamLibraryService`: answers scans from a queue (the Classic fixture by default)
/// and writes one profile per imported App ID, as the real service does.
#[derive(Clone, Default)]
pub(super) struct SteamFake(pub(super) Rc<RefCell<SteamBackend>>);

impl SteamImportPort for SteamFake {
    fn scan(&self) -> LocalFuture<Result<SteamScan, ServiceError>> {
        let mut backend = self.0.borrow_mut();
        backend.scan_calls += 1;
        if backend.hold_scan {
            return Box::pin(std::future::pending());
        }
        let scan = backend
            .scans
            .pop_front()
            .unwrap_or_else(|| Ok(classic_fixture()));
        Box::pin(ready(scan))
    }

    fn import(&self, app_ids: Vec<String>) -> LocalFuture<Result<SteamImportResult, ServiceError>> {
        let mut backend = self.0.borrow_mut();
        backend.imports.push(app_ids.clone());
        if backend.hold_import {
            let (tx, rx) = oneshot::channel();
            backend.held = Some(tx);
            return Box::pin(async move {
                rx.await.unwrap_or_else(|_| {
                    Err(ServiceError::new(ServiceErrorKind::Internal, "dropped"))
                })
            });
        }
        let imported = app_ids
            .iter()
            .map(|app_id| SteamImportedProfile {
                app_id: app_id.clone(),
                profile_name: format!("steam-{app_id}"),
            })
            .collect();
        Box::pin(ready(Ok(SteamImportResult {
            imported,
            skipped: 0,
            failed: Vec::new(),
        })))
    }
}

pub(super) fn open_with(
    cx: &mut TestAppContext,
    backend: Backend,
    fake: SteamFake,
) -> (Entity<Shell>, &mut VisualTestContext, Harness) {
    let (mut host, harness) = shell_host(backend, true);
    host.library.as_mut().expect("a library host").steam_import = Some(Rc::new(fake));
    let (view, cx) = open_host(cx, host);
    (view, cx, harness)
}

pub(super) fn stage(view: &Entity<Shell>, cx: &mut VisualTestContext) -> SteamImportStage {
    screen(view, cx).read_with(cx, |s, _| s.steam_import_model().stage())
}

fn depth(view: &Entity<Shell>, cx: &mut VisualTestContext) -> usize {
    view.read_with(cx, |shell, cx| shell.overlays().depth(cx))
}

fn focused(view: &Entity<Shell>, cx: &mut VisualTestContext) -> Option<String> {
    view.read_with(cx, |shell, _| {
        shell
            .focus()
            .zones()
            .focused()
            .map(|id| id.as_str().to_owned())
    })
}

/// The dialog's focus-id prefix (`overlay.<id>.`), read from the focused control.
pub(super) fn dialog_prefix(view: &Entity<Shell>, cx: &mut VisualTestContext) -> String {
    let id = focused(view, cx).expect("focus is in the dialog");
    assert!(id.starts_with("overlay."), "focus is in the dialog: {id}");
    let end = id.rfind('.').expect("a suffix");
    id[..=end].to_owned()
}

/// Focuses the dialog control `suffix` and presses Enter. Returns whether it could be focused.
pub(super) fn press(
    view: &Entity<Shell>,
    cx: &mut VisualTestContext,
    prefix: &str,
    suffix: &str,
) -> bool {
    let id = FocusId::new(format!("{prefix}{suffix}"));
    let done = view.update_in(cx, |shell, window, cx| shell.focus_control(&id, window, cx));
    if done {
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
    }
    done
}

/// Classic smoke parity: open from the toolbar, review the fixture, Clear all, check one game,
/// import it, read the summary and close back to the toolbar button.
#[gpui::test]
fn import_from_steam_opens_the_dialog_imports_one_game_and_shows_the_summary(
    cx: &mut TestAppContext,
) {
    let fake = SteamFake::default();
    let (view, cx, harness) = open_with(cx, library_backend(), fake.clone());
    focus(&view, cx, TOOLBAR);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();

    assert_eq!(depth(&view, cx), 1, "the dialog is open");
    assert_eq!(stage(&view, cx), SteamImportStage::Reviewing);
    assert_eq!(fake.0.borrow().scan_calls, 1);
    let library = screen(&view, cx);
    library.read_with(cx, |s, _| {
        let model = s.steam_import_model();
        let names: Vec<_> = model.games().iter().map(|g| g.name.as_str()).collect();
        assert_eq!(names, ["Dev Arena", "Mock Racer", "Synthetic Odyssey"]);
        assert_eq!(model.skipped_label(), "Skipped (2)");
        assert_eq!(model.selected_count(), 3, "every new game starts selected");
    });

    let prefix = dialog_prefix(&view, cx);
    assert!(press(&view, cx, &prefix, SKIPPED), "Skipped is reachable");
    for app_id in ["9999020", "9999030", "9999010"] {
        let id = FocusId::new(format!("{prefix}{}", row_suffix(app_id)));
        assert!(
            view.update_in(cx, |shell, window, cx| shell.focus_control(&id, window, cx)),
            "row {app_id} is reachable"
        );
    }
    assert!(press(&view, cx, &prefix, CLEAR_ALL));
    assert!(
        !press(&view, cx, &prefix, CONFIRM),
        "Import is disabled with nothing selected"
    );
    assert!(press(&view, cx, &prefix, &row_suffix("9999010")));
    library.read_with(cx, |s, _| {
        assert_eq!(
            s.steam_import_model().import_button_label(),
            "Import 1 game"
        );
    });
    assert!(press(&view, cx, &prefix, CONFIRM));

    assert_eq!(fake.0.borrow().imports, [vec!["9999010".to_owned()]]);
    assert_eq!(stage(&view, cx), SteamImportStage::Results);
    let line = library.read_with(cx, |s, _| {
        s.steam_import_model().summary().map(|summary| summary.line)
    });
    assert_eq!(
        line.as_deref(),
        Some("Created 1 profile, skipped 0, failed 0.")
    );
    assert_eq!(
        focused(&view, cx).as_deref(),
        Some(format!("{prefix}{CLOSE}").as_str()),
        "the summary lands focus on Close"
    );

    // The service's profiles-changed event reloads the Library with the new card.
    harness
        .backend
        .borrow_mut()
        .cards
        .push(card("steam-9999010", "Synthetic Odyssey", "9999010"));
    harness
        .events
        .send(UiEvent::ProfilesChanged {
            names: vec!["steam-9999010".to_owned()],
            favorite_only: false,
        })
        .unwrap();
    cx.run_until_parked();
    assert!(visible(&view, cx).contains(&"steam-9999010".to_owned()));

    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(depth(&view, cx), 0, "Close closes the dialog");
    assert_eq!(stage(&view, cx), SteamImportStage::Idle);
    assert_eq!(
        focused(&view, cx).as_deref(),
        Some(TOOLBAR),
        "focus returns to the button that opened it"
    );
}

#[gpui::test]
fn the_empty_library_button_opens_the_dialog(cx: &mut TestAppContext) {
    let fake = SteamFake::default();
    let (view, cx, _) = open_with(cx, Backend::default(), fake.clone());
    focus(&view, cx, EMPTY);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(depth(&view, cx), 1);
    assert_eq!(stage(&view, cx), SteamImportStage::Reviewing);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(depth(&view, cx), 0, "Escape cancels the review");
    assert_eq!(stage(&view, cx), SteamImportStage::Idle);
    assert!(fake.0.borrow().imports.is_empty(), "cancel writes nothing");
}

#[gpui::test]
fn the_dialog_cannot_close_while_an_import_runs(cx: &mut TestAppContext) {
    let fake = SteamFake::default();
    fake.0.borrow_mut().hold_import = true;
    let (view, cx, _) = open_with(cx, library_backend(), fake.clone());
    focus(&view, cx, TOOLBAR);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let prefix = dialog_prefix(&view, cx);
    assert!(press(&view, cx, &prefix, CONFIRM));
    assert_eq!(stage(&view, cx), SteamImportStage::Importing);

    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(depth(&view, cx), 1, "Escape is ignored while importing");
    assert!(
        !press(&view, cx, &prefix, CLOSE),
        "Cancel is disabled while importing"
    );

    let held = fake.0.borrow_mut().held.take().expect("a held import");
    held.send(Err(ServiceError::new(
        ServiceErrorKind::Unavailable,
        "profile store is unavailable",
    )))
    .unwrap();
    cx.run_until_parked();
    let library = screen(&view, cx);
    library.read_with(cx, |s, _| {
        let model = s.steam_import_model();
        assert_eq!(model.stage(), SteamImportStage::Reviewing);
        assert_eq!(model.error(), Some("profile store is unavailable"));
        assert_eq!(
            model.selected_count(),
            3,
            "the selection is kept for a retry"
        );
    });
    let after = focused(&view, cx);
    assert!(
        after.as_deref().is_some_and(|id| id.starts_with(&prefix)),
        "focus stays in the dialog after the failed import, got {after:?}"
    );
}

#[gpui::test]
fn a_failed_scan_shows_its_error_and_imports_nothing(cx: &mut TestAppContext) {
    let fake = SteamFake::default();
    fake.0.borrow_mut().scans.push_back(Err(ServiceError::new(
        ServiceErrorKind::Internal,
        "scan task failed",
    )));
    let (view, cx, _) = open_with(cx, library_backend(), fake.clone());
    focus(&view, cx, TOOLBAR);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let prefix = dialog_prefix(&view, cx);
    let library = screen(&view, cx);
    library.read_with(cx, |s, _| {
        assert_eq!(s.steam_import_model().error(), Some("scan task failed"));
    });
    assert!(!press(&view, cx, &prefix, CONFIRM), "nothing to import");
    assert!(press(&view, cx, &prefix, CLOSE));
    assert_eq!(depth(&view, cx), 0);

    // Reopening scans again, cleanly.
    focus(&view, cx, TOOLBAR);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(fake.0.borrow().scan_calls, 2);
    library.read_with(cx, |s, _| {
        assert_eq!(s.steam_import_model().error(), None);
        assert_eq!(s.steam_import_model().games().len(), 3);
    });
}

/// The flow by controller only: A opens it from the toolbar, the D-pad moves inside the dialog
/// (focus stays trapped there), A toggles a row, and B cancels back to the opener.
#[gpui::test]
fn the_controller_opens_reviews_and_cancels_the_dialog(cx: &mut TestAppContext) {
    use crate::input::gamepad::{Gamepad, GamepadDeviceId, PadControl, PadEvent};
    use gpui::AppContext as _;

    let fake = SteamFake::default();
    let (view, cx, _) = open_with(cx, library_backend(), fake.clone());
    let (tx, rx) = tokio::sync::mpsc::channel(crate::bridge::gamepad::CHANNEL_CAPACITY);
    let gamepad = cx.update(|_, cx| cx.new(|cx| Gamepad::from_receiver(rx, cx)));
    view.update_in(cx, |shell, window, cx| {
        shell.attach_gamepad(&gamepad, window, cx);
    });
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    let tap = |button: PadControl, cx: &mut VisualTestContext| {
        let device = GamepadDeviceId(1);
        for event in [
            PadEvent::ButtonPressed { device, button },
            PadEvent::ButtonReleased { device, button },
        ] {
            tx.try_send(event)
                .expect("the synthetic channel is never full");
            cx.run_until_parked();
        }
    };

    focus(&view, cx, TOOLBAR);
    tap(PadControl::South, cx);
    assert_eq!(
        stage(&view, cx),
        SteamImportStage::Reviewing,
        "A opens the dialog"
    );
    let prefix = dialog_prefix(&view, cx);

    let mut seen = Vec::new();
    for _ in 0..6 {
        tap(PadControl::DPadUp, cx);
        let id = focused(&view, cx).expect("focus stays put");
        assert!(
            id.starts_with(&prefix),
            "the D-pad stays in the dialog, got {id}"
        );
        seen.push(id);
    }
    let row = format!("{prefix}{}", row_suffix("9999010"));
    assert!(seen.contains(&row), "the D-pad reaches the rows: {seen:?}");
    let id = FocusId::new(row);
    view.update_in(cx, |shell, window, cx| shell.focus_control(&id, window, cx));
    cx.run_until_parked();
    tap(PadControl::South, cx);
    let checked =
        screen(&view, cx).read_with(cx, |s, _| s.steam_import_model().is_checked("9999010"));
    assert!(!checked, "A toggles the focused row");

    tap(PadControl::East, cx);
    assert_eq!(depth(&view, cx), 0, "B cancels the dialog");
    assert_eq!(focused(&view, cx).as_deref(), Some(TOOLBAR));
    assert!(fake.0.borrow().imports.is_empty());
}

/// Importing from the empty library replaces the empty state with the new card, so the button
/// that opened the dialog is gone when it closes; focus must still land on a live Library
/// control (Classic falls back to the toolbar's Import from Steam).
#[gpui::test]
fn closing_after_an_import_from_the_empty_library_keeps_focus_on_the_page(cx: &mut TestAppContext) {
    let fake = SteamFake::default();
    let (view, cx, harness) = open_with(cx, Backend::default(), fake.clone());
    focus(&view, cx, EMPTY);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let prefix = dialog_prefix(&view, cx);
    assert!(press(&view, cx, &prefix, CONFIRM));
    assert_eq!(stage(&view, cx), SteamImportStage::Results);
    harness
        .backend
        .borrow_mut()
        .cards
        .push(card("steam-9999010", "Synthetic Odyssey", "9999010"));
    harness
        .events
        .send(UiEvent::ProfilesChanged {
            names: Vec::new(),
            favorite_only: false,
        })
        .unwrap();
    cx.run_until_parked();
    assert!(press(&view, cx, &prefix, CLOSE));
    assert_eq!(depth(&view, cx), 0);
    assert_eq!(focused(&view, cx).as_deref(), Some(TOOLBAR));
}

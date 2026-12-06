use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use crosshook_view_model::file_dialog::TypedPath;
use crosshook_widgets::focus::{FocusId, Zone};
use crosshook_widgets::overlay::DismissOverlayBack;
use gpui::{App, AppContext as _, Entity, TestAppContext};

mod a11y;

use super::super::tests::{host, DEFAULTS};
use super::super::ShellHost;
use super::Shell;
use crate::bridge::community::AppCommunity;
use crate::bridge::LocalFuture;
use crate::platform::dialogs::{
    DialogKind, FileDialogRequest, FileDialogs, PickOutcome, PickedFile, RecentList, TypedPathError,
};
use crate::screens::community::ProfileChosen;
use crate::shell::Route;
use crate::testing::{self, Simulator};

fn open(cx: &mut TestAppContext, app: &testing::FixtureApp) -> (Simulator, Entity<Shell>) {
    // The production bridge completes on the fixture's Tokio worker.
    cx.executor().allow_parking();
    let session = testing::fixture_session(app);
    let mut host = testing::fixture_shell_host(&session, None);
    host.community = Some(Rc::new(AppCommunity::new(&session)));
    open_community(cx, host)
}

fn open_community(cx: &mut TestAppContext, host: ShellHost) -> (Simulator, Entity<Shell>) {
    let (sim, shell) = testing::open_at(cx, (1440., 900.), |window, cx| {
        cx.new(|cx| Shell::new(host, window, cx))
    })
    .unwrap();
    sim.click(cx, "nav.community");
    (sim, shell)
}

#[gpui::test]
fn community_route_mounts_native_taps_browse_and_exchange(cx: &mut TestAppContext) {
    let app = testing::fixture_app().unwrap();
    let (sim, shell) = open(cx, &app);
    shell.update(cx, |shell, _| assert_eq!(shell.route(), Route::Community));
    assert!(sim.try_find(cx, "community.search").is_some());
    assert_eq!(sim.find(cx, "community.tap.add").label(), Some("Add tap"));
    assert_eq!(
        sim.find(cx, "community.export").label(),
        Some("Export profile…")
    );
    assert!(sim.try_find(cx, super::super::OPEN_CLASSIC_ID).is_none());
}

fn activate(shell: &Entity<Shell>, cx: &mut TestAppContext, path: std::path::PathBuf) {
    shell.update(cx, |shell, cx| {
        shell.community_page().unwrap().update(cx, |_, cx| {
            cx.emit(ProfileChosen(path));
        });
    });
}

#[allow(clippy::disallowed_methods)] // The test driver waits for the separate Tokio runtime.
fn settle(
    sim: &Simulator,
    cx: &mut TestAppContext,
    expected: &str,
    ready: impl Fn(&mut TestAppContext) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        sim.render(cx);
        if ready(cx) {
            return;
        }
        assert!(Instant::now() < deadline, "{expected} did not settle");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn await_element(sim: &Simulator, cx: &mut TestAppContext, id: &'static str) {
    settle(sim, cx, id, |cx| sim.try_find(cx, id).is_some());
}

fn wizard_modal(shell: &Entity<Shell>, cx: &mut TestAppContext) -> u64 {
    shell.update(cx, |shell, cx| {
        shell
            .community_import
            .wizard
            .as_ref()
            .unwrap()
            .read(cx)
            .modal_id()
            .unwrap()
            .get()
    })
}

#[gpui::test]
fn community_path_error_is_attached_to_the_import_source(cx: &mut TestAppContext) {
    let app = testing::fixture_app().unwrap();
    let session = testing::fixture_session(&app).with_synchronous_worker_results();
    let mut host = host(&Rc::default(), DEFAULTS);
    host.community = Some(Rc::new(AppCommunity::new(&session)));
    let (sim, shell) = open_community(cx, host);
    activate(&shell, cx, app.root().join("child/../outside.json"));
    sim.render(cx);
    let error = sim.find(cx, "field-error:community.import.file");
    assert_eq!(
        error.label(),
        Some("community profile path is not inside a known tap workspace")
    );
}

#[gpui::test]
fn community_import_opens_the_editor_in_a_dismissible_modal(cx: &mut TestAppContext) {
    let app = testing::fixture_app().unwrap();
    let manifest = app.community_manifest().unwrap();
    let (sim, shell) = open(cx, &app);
    activate(&shell, cx, manifest.clone());
    await_element(&sim, cx, "profile-editor.profile");
    assert!(sim.drawn(cx, "community.import.reset-settings").is_some());
    assert!(sim
        .drawn(cx, "field-label:community.import.trainer-digest")
        .is_some());
    assert!(sim
        .drawn(cx, "community.import.prefix-dependencies")
        .is_none());
    let modal = wizard_modal(&shell, cx);
    let next = format!("overlay.{modal}.next");
    let focused = shell.read_with(cx, |shell, _| {
        assert_eq!(shell.focus.zones().zone(), Zone::Overlay);
        assert!(!shell.focus.zones().modal_cycles_sections());
        shell.focus.zones().focused().cloned()
    });
    sim.tap_key(cx, "f6");
    sim.tap_key(cx, "shift-f6");
    shell.read_with(cx, |shell, _| {
        assert_eq!(shell.focus.zones().focused(), focused.as_ref());
    });
    assert!(sim.try_find(cx, "profile-editor.profile").is_some());
    sim.click(cx, next.clone());
    sim.click(cx, next.clone());
    assert!(sim
        .try_find(cx, "profile-editor.game.executable_path")
        .is_some());
    assert!(sim
        .try_find(cx, "profile-editor.runtime.working_directory")
        .is_none());
    sim.click(cx, next);
    await_element(&sim, cx, "community.import.error");
    assert_eq!(
        sim.find(cx, "community.import.error").label(),
        Some("Select the game executable.")
    );
    sim.tap_key(cx, "escape");
    assert!(sim.try_find(cx, "profile-editor.profile").is_none());

    activate(&shell, cx, manifest);
    await_element(&sim, cx, "profile-editor.profile");
    cx.update_window(sim.window(), |_, window, cx| {
        window.dispatch_action(Box::new(DismissOverlayBack), cx);
    })
    .unwrap();
    sim.render(cx);
    shell.read_with(cx, |shell, _| {
        assert!(shell.community_import.wizard.is_none());
        assert_eq!(shell.route(), Route::Community);
    });
}

#[gpui::test]
fn community_wizard_saves_a_validated_draft_from_the_summary(cx: &mut TestAppContext) {
    const DIGEST: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    let app = testing::fixture_app().unwrap();
    let manifest = app.community_manifest().unwrap();
    let (sim, shell) = open(cx, &app);
    activate(&shell, cx, manifest);
    await_element(&sim, cx, "profile-editor.profile");

    sim.click(cx, "profile-editor.profile");
    sim.tap_key(cx, "ctrl-a");
    sim.type_text(cx, "ui-community-fixture");
    sim.click(cx, "community.import.trainer-digest");
    sim.type_text(cx, DIGEST);
    let modal = wizard_modal(&shell, cx);
    let next = format!("overlay.{modal}.next");
    sim.click(cx, next.clone());
    sim.click(cx, next.clone());
    let executable = "profile-editor.game.executable_path";
    sim.click(cx, executable);
    sim.type_text(cx, "/bin/true");
    sim.click(cx, next.clone());
    settle(&sim, cx, "launch validation", |cx| {
        sim.try_find(cx, next.clone())
            .is_some_and(|button| button.disabled() != Some(true))
    });
    sim.click(cx, next);

    let save = format!("overlay.{modal}.save");
    assert_eq!(
        sim.find(cx, save.clone()).label(),
        Some("Save imported profile")
    );
    cx.update_window(sim.window(), |_, window, cx| {
        shell.update(cx, |shell, cx| {
            assert!(shell.focus.focus(&FocusId::new(save), window, cx));
        });
    })
    .unwrap();
    sim.tap_key(cx, "enter");
    settle(&sim, cx, "wizard save", |cx| {
        shell.read_with(cx, |shell, _| shell.community_import.wizard.is_none())
    });
    assert_eq!(
        app.saved_import_values("ui-community-fixture").unwrap(),
        ("/bin/true".to_owned(), DIGEST.to_owned())
    );
}

struct SaveDialog {
    path: PickedFile,
    request: RefCell<Option<FileDialogRequest>>,
}

impl FileDialogs for SaveDialog {
    fn pick(&self, request: FileDialogRequest, _: &mut App) -> LocalFuture<PickOutcome> {
        self.request.replace(Some(request));
        Box::pin(std::future::ready(PickOutcome::Picked(vec![self
            .path
            .clone()])))
    }

    fn resolve_typed(
        &self,
        _: FileDialogRequest,
        _: String,
    ) -> LocalFuture<Result<TypedPath, TypedPathError>> {
        unreachable!("the scripted portal returns a resolved path")
    }

    fn remember(&self, _: RecentList, _: Vec<PathBuf>) {}
}

#[gpui::test]
#[allow(clippy::disallowed_methods)] // The test driver waits for the separate Tokio runtime.
fn export_chooses_a_profile_then_saves_its_community_json(cx: &mut TestAppContext) {
    let app = testing::fixture_app().unwrap();
    let (sim, shell) = open(cx, &app);
    let grant = tempfile::tempdir_in(app.root()).unwrap();
    let portal = grant.path().join("fixture-community-export.json");
    let host = app
        .root()
        .join("var/tmp/outside-grants/fixture-community-export.json");
    let dialog = Rc::new(SaveDialog {
        path: PickedFile::simulated_grant(host.clone(), portal.clone()),
        request: RefCell::new(None),
    });
    shell.update(cx, |shell, cx| {
        shell.open_community_export(dialog.clone(), cx);
    });
    await_element(&sim, cx, "community.export.profiles");
    cx.update_window(sim.window(), |_, window, cx| {
        shell.update(cx, |shell, cx| {
            assert!(shell
                .focus
                .focus(&FocusId::from("community.export.profiles"), window, cx));
        });
    })
    .unwrap();
    sim.tap_key(cx, "home");
    sim.tap_key(cx, "enter");

    let deadline = Instant::now() + Duration::from_secs(5);
    let manifest = loop {
        sim.render(cx);
        if shell.read_with(cx, |shell, _| shell.community_export.is_none()) {
            break app
                .exported_manifest(&portal)
                .unwrap()
                .expect("save wrote the manifest");
        }
        assert!(Instant::now() < deadline, "the export never completed");
        std::thread::sleep(Duration::from_millis(5));
    };
    let request = dialog.request.borrow();
    let request = request.as_ref().unwrap();
    assert_eq!(
        request.kind,
        DialogKind::SaveFile {
            suggested_name: Some("bench-game-0000.json".to_owned())
        }
    );
    assert_eq!(request.filters.len(), 1);
    assert_eq!(request.filters[0].label, "JSON");
    assert!(manifest["metadata"]["game_name"].is_string());
    assert!(app.exported_manifest(&host).unwrap().is_none());
}

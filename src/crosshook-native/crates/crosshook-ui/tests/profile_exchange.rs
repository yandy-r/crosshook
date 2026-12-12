//! Profile exchange (YAN-861) against the real application services on
//! fixture stores, with a scripted file dialog: Export TOML matches Classic
//! `profile_export_toml` byte for byte, Community Export writes the M1-34
//! service's manifest, Import Legacy reviews then imports through
//! `ProfileWriter` and opens the profile, a taken name is refused, Mark
//! Known-Good tags the newest revision, and a favorite toggle never asks for
//! a health re-validation.

// Test driver: fixture files and waiting on the app runtime from test
// threads, never a UI thread.
#![allow(clippy::disallowed_methods)]

use std::cell::RefCell;
use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use crosshook_app::bootstrap::BootstrappedApp;
use crosshook_ui::bridge::{
    hero_intents, library_intents, ui_event, AppProfileActions, AppProfileAutosave,
    AppProfileEditor, AppProfileExchange, LocalFuture, ProfileChanges, ProfileEditorEffects,
    ProfileEditorIntent as I, UnavailableChooser,
};
use crosshook_ui::platform::dialogs::{
    DialogKind, FileDialogRequest, FileDialogs, PickOutcome, PickedFile, PortalProblem, RecentList,
    TypedPathError,
};
use crosshook_ui::screens::profiles::workspace::{
    FavoriteState, ProfileWorkspaceView, WorkspaceEvent,
};
use crosshook_ui::testing::{fixture_app, open, FixtureApp, Simulator};
use crosshook_view_model::file_dialog::TypedPath;
use crosshook_view_model::library::LibraryIntent;
use crosshook_view_model::profile::editor::{LoadState, OpenTarget, ProfileField};
use gpui::{AppContext as _, Entity, TestAppContext};

const PROFILE: &str = "bench-game-0000";
const EXE: &str = "/games/bench/game.exe";

/// A file dialog answering from a script; records every request.
#[derive(Default)]
struct ScriptedDialogs {
    answers: RefCell<VecDeque<PickOutcome>>,
    requests: RefCell<Vec<FileDialogRequest>>,
    typed: RefCell<VecDeque<Result<TypedPath, TypedPathError>>>,
}

/// The shared script, as the view's dialog backend.
struct Dialogs(Rc<ScriptedDialogs>);

impl FileDialogs for Dialogs {
    fn pick(&self, request: FileDialogRequest, _: &mut gpui::App) -> LocalFuture<PickOutcome> {
        self.0.requests.borrow_mut().push(request);
        let answer = self
            .0
            .answers
            .borrow_mut()
            .pop_front()
            .unwrap_or(PickOutcome::Cancelled);
        Box::pin(std::future::ready(answer))
    }

    fn resolve_typed(
        &self,
        _: FileDialogRequest,
        input: String,
    ) -> LocalFuture<Result<TypedPath, TypedPathError>> {
        let answer = self
            .0
            .typed
            .borrow_mut()
            .pop_front()
            .unwrap_or(Err(TypedPathError::NotFound));
        if let Ok(TypedPath::Ready(path) | TypedPath::ExistingFile(path)) = &answer {
            assert_eq!(Path::new(&input), path);
        }
        Box::pin(std::future::ready(answer))
    }

    fn remember(&self, _: RecentList, _: Vec<PathBuf>) {}
}

struct Harness {
    fixture: FixtureApp,
    sim: Simulator,
    view: Entity<ProfileWorkspaceView>,
    dialogs: Rc<ScriptedDialogs>,
    out: tempfile::TempDir,
}

fn harness(cx: &mut TestAppContext) -> Harness {
    cx.executor().allow_parking();
    let fixture = fixture_app().unwrap();
    let runner = ProfileEditorEffects::runner(
        AppProfileEditor::for_fixture(&fixture),
        Rc::new(UnavailableChooser),
    );
    let autosave = AppProfileAutosave::for_fixture(&fixture);
    let changes = ProfileChanges::for_fixture(&fixture);
    let actions = AppProfileActions::for_fixture(&fixture);
    let exchange = AppProfileExchange::for_fixture(&fixture);
    let dialogs = Rc::new(ScriptedDialogs::default());
    let shared: Rc<dyn FileDialogs> = Rc::new(Dialogs(dialogs.clone()));
    let (sim, view) = open(cx, move |window, cx| {
        cx.new(|cx| {
            let mut view =
                ProfileWorkspaceView::new(runner, autosave, changes, actions, None, window, cx);
            view.attach_exchange(exchange, shared, cx);
            view
        })
    })
    .unwrap();
    Harness {
        fixture,
        sim,
        view,
        dialogs,
        out: tempfile::tempdir().unwrap(),
    }
}

fn block_on<T: Send + 'static>(
    app: &BootstrappedApp,
    work: impl std::future::Future<Output = T> + Send + 'static,
) -> T {
    let (tx, rx) = std::sync::mpsc::channel();
    drop(app.spawn(async move {
        let _ = tx.send(work.await);
    }));
    rx.recv_timeout(Duration::from_secs(10))
        .expect("app work finished")
}

impl Harness {
    fn app(&self) -> &BootstrappedApp {
        self.fixture.app()
    }

    fn dir(&self) -> PathBuf {
        self.fixture.root().join("config/crosshook/profiles")
    }

    fn settle(
        &self,
        cx: &mut TestAppContext,
        done: impl Fn(&ProfileWorkspaceView, &gpui::App) -> bool,
    ) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            cx.run_until_parked();
            self.sim.render(cx);
            if self.view.read_with(cx, |view, cx| done(view, cx)) {
                return;
            }
            cx.executor().advance_clock(Duration::from_millis(50));
            cx.run_until_parked();
            if self.view.read_with(cx, |view, cx| done(view, cx)) {
                return;
            }
            assert!(Instant::now() < deadline, "workspace did not settle");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn idle(&self, cx: &mut TestAppContext) {
        self.settle(cx, |view, _| {
            view.exchange().is_some_and(|model| model.busy().is_none())
        });
    }

    /// Opens `name` with the executable set and written.
    fn ready(&self, cx: &mut TestAppContext, name: &str) {
        let target = OpenTarget::Existing(name.to_owned());
        self.view.update(cx, |view, cx| view.open(target, cx));
        let owned = name.to_owned();
        self.settle(cx, move |view, cx| {
            let editor = view.editor().read(cx).editor();
            editor.load_state() == &LoadState::Ready && editor.saved_name() == Some(owned.as_str())
        });
        let intent = I::SetText {
            field: ProfileField::ExecutablePath,
            value: EXE.to_owned(),
        };
        self.view.update(cx, |view, cx| {
            view.editor()
                .update(cx, |editor, cx| editor.send(intent, cx));
        });
        let path = self.dir().join(format!("{name}.toml"));
        self.settle(cx, move |view, cx| {
            !view.editor().read(cx).has_unsaved_changes()
                && fs::read_to_string(&path).is_ok_and(|text| text.contains(EXE))
        });
    }

    fn answer(&self, outcome: PickOutcome) {
        self.dialogs.answers.borrow_mut().push_back(outcome);
    }
}

#[gpui::test]
fn export_toml_writes_classic_bytes_through_a_save_dialog(cx: &mut TestAppContext) {
    let h = harness(cx);
    h.ready(cx, PROFILE);
    let target = h.out.path().join("bench.toml");
    fs::write(&target, b"original").unwrap();
    h.answer(PickOutcome::Picked(vec![target.clone().into()]));

    h.sim.click(cx, "profile-workspace.export-toml");
    h.idle(cx);
    h.view
        .read_with(cx, |view, cx| assert_eq!(view.overlays().depth(cx), 0));

    let request = h.dialogs.requests.borrow()[0].clone();
    assert_eq!(
        request.kind,
        DialogKind::SaveFile {
            suggested_name: Some("bench-game-0000.toml".into())
        }
    );
    let app = h.app().clone();
    let classic = block_on(h.app(), async move {
        let profiles = &app.services().profiles;
        let mut saved = profiles.load(PROFILE.to_owned()).await?;
        saved.clear_extra();
        profiles.export_toml(PROFILE.to_owned(), saved, false).await
    })
    .unwrap();
    assert_eq!(fs::read_to_string(&target).unwrap(), classic);
}

#[gpui::test]
fn typed_save_keeps_the_file_until_replacement_is_confirmed(cx: &mut TestAppContext) {
    let h = harness(cx);
    h.ready(cx, PROFILE);
    let target = h.out.path().join("typed.toml");
    fs::write(&target, b"original").unwrap();
    h.answer(PickOutcome::PortalUnavailable(PortalProblem::Missing));
    h.dialogs.typed.borrow_mut().extend([
        Ok(TypedPath::ExistingFile(target.clone())),
        Ok(TypedPath::ExistingFile(target.clone())),
    ]);

    h.sim.click(cx, "profile-workspace.export-toml");
    h.settle(cx, |view, cx| view.overlays().depth(cx) == 1);
    h.sim.type_text(cx, target.to_str().unwrap());
    h.sim.tap_key(cx, "enter");
    h.settle(cx, |view, cx| view.overlays().depth(cx) == 2);
    assert_eq!(fs::read(&target).unwrap(), b"original");

    // Cancel is focused by default. The path field regains focus and keeps
    // its value, so Enter can submit the same path again.
    h.sim.tap_key(cx, "enter");
    h.settle(cx, |view, cx| view.overlays().depth(cx) == 1);
    assert_eq!(fs::read(&target).unwrap(), b"original");
    h.sim.tap_key(cx, "enter");
    h.settle(cx, |view, cx| view.overlays().depth(cx) == 2);

    cx.executor().advance_clock(Duration::from_millis(400));
    h.sim.tap_key(cx, "tab");
    h.sim.tap_key(cx, "enter");
    h.idle(cx);
    h.view
        .read_with(cx, |view, cx| assert_eq!(view.overlays().depth(cx), 0));
    assert_ne!(fs::read(&target).unwrap(), b"original");
}

#[gpui::test]
fn typed_save_uses_create_new_for_an_available_path(cx: &mut TestAppContext) {
    let h = harness(cx);
    h.ready(cx, PROFILE);
    let target = h.out.path().join("typed.toml");

    for appeared_after_probe in [false, true] {
        h.answer(PickOutcome::PortalUnavailable(PortalProblem::Missing));
        h.dialogs
            .typed
            .borrow_mut()
            .push_back(Ok(TypedPath::Ready(target.clone())));
        h.sim.click(cx, "profile-workspace.export-toml");
        h.settle(cx, |view, cx| view.overlays().depth(cx) == 1);
        h.sim.type_text(cx, target.to_str().unwrap());
        if appeared_after_probe {
            // The scripted probe already classified the path as available.
            fs::write(&target, b"new arrival").unwrap();
        }
        h.sim.tap_key(cx, "enter");
        h.idle(cx);
        h.view
            .read_with(cx, |view, cx| assert_eq!(view.overlays().depth(cx), 0));
        if appeared_after_probe {
            assert_eq!(fs::read(&target).unwrap(), b"new arrival");
        } else {
            assert!(target.is_file());
            fs::remove_file(&target).unwrap();
        }
    }
}

#[gpui::test]
fn community_export_writes_the_service_manifest(cx: &mut TestAppContext) {
    let h = harness(cx);
    h.ready(cx, PROFILE);
    let target = h.out.path().join("bench.json");
    h.answer(PickOutcome::Picked(vec![target.clone().into()]));

    h.sim.click(cx, "profile-workspace.export-community");
    h.settle(cx, |_, _| target.is_file());
    h.idle(cx);

    let text = fs::read_to_string(&target).unwrap();
    assert!(text.contains("\"schema_version\""), "{text}");
    assert!(!text.contains(EXE), "local paths are stripped: {text}");
    assert!(!text.contains(h.fixture.root().to_str().unwrap()));
}

#[gpui::test]
fn exports_write_to_the_portal_when_the_host_folder_is_inaccessible(cx: &mut TestAppContext) {
    let h = harness(cx);
    h.ready(cx, PROFILE);
    let docs = h.out.path().join("run/user/1000/doc");
    for (action, document, file, expected) in [
        ("profile-workspace.export-toml", "abc", "bench.toml", EXE),
        (
            "profile-workspace.export-community",
            "def",
            "bench.json",
            "\"schema_version\"",
        ),
    ] {
        let portal = docs.join(document).join(file);
        fs::create_dir_all(portal.parent().unwrap()).unwrap();
        let host = h.out.path().join("var/tmp/outside-grants").join(file);
        h.answer(PickOutcome::Picked(vec![PickedFile::simulated_grant(
            host.clone(),
            portal.clone(),
        )]));
        h.sim.click(cx, action);
        h.idle(cx);

        let text = fs::read_to_string(portal).expect("export through the portal grant");
        assert!(text.contains(expected), "{text}");
        assert!(!host.exists());
    }
}

#[gpui::test]
fn a_cancelled_dialog_ends_the_flow_without_writing(cx: &mut TestAppContext) {
    let h = harness(cx);
    h.ready(cx, PROFILE);
    h.answer(PickOutcome::Cancelled);
    h.sim.click(cx, "profile-workspace.export-toml");
    h.idle(cx);
    // Focus goes back to the button that started the flow.
    h.settle(cx, |view, cx| {
        view.focused(cx).map(|id| id.as_str().to_owned()).as_deref()
            == Some("profile-workspace.export-toml")
    });
    assert_eq!(h.dialogs.requests.borrow().len(), 1);
    assert_eq!(fs::read_dir(h.out.path()).unwrap().count(), 0);
}

fn legacy_file(h: &Harness, name: &str) -> PathBuf {
    let path = h.out.path().join(name);
    fs::write(
        &path,
        "GamePath=Z:\\games\\legacy\\game.exe\nLaunchMethod=proton_run\nSteamAppId=4242\n",
    )
    .unwrap();
    path
}

#[gpui::test]
fn legacy_import_reviews_imports_and_opens_the_profile(cx: &mut TestAppContext) {
    let h = harness(cx);
    h.ready(cx, PROFILE);
    let legacy = legacy_file(&h, "legacy-game.profile");
    h.answer(PickOutcome::Picked(vec![legacy.clone().into()]));

    h.sim.click(cx, "profile-workspace.import-legacy");
    h.settle(cx, |view, cx| view.overlays().depth(cx) == 1);
    assert!(
        !h.dir().join("legacy-game.toml").exists(),
        "the review writes nothing"
    );
    // Focus opens on Cancel; Tab to Import Profile.
    h.sim.tap_key(cx, "tab");
    h.sim.tap_key(cx, "enter");
    h.settle(cx, |view, cx| {
        view.editor().read(cx).editor().saved_name() == Some("legacy-game")
    });

    // Same file as the core conversion of the legacy file.
    let oracle = tempfile::tempdir().unwrap();
    let store = crosshook_core::profile::ProfileStore::with_base_path(oracle.path().to_owned());
    store
        .import_legacy_content("legacy-game", &fs::read_to_string(&legacy).unwrap())
        .unwrap();
    assert_eq!(
        fs::read(h.dir().join("legacy-game.toml")).unwrap(),
        fs::read(oracle.path().join("legacy-game.toml")).unwrap()
    );
    let app = h.app().clone();
    let history = block_on(h.app(), async move {
        app.services()
            .profiles
            .config_history("legacy-game".into(), None)
            .await
    })
    .unwrap();
    assert_eq!(history[0].source, "import");
}

#[gpui::test]
fn legacy_import_reads_the_portal_when_the_host_file_is_inaccessible(cx: &mut TestAppContext) {
    let h = harness(cx);
    h.ready(cx, PROFILE);
    let portal = h
        .out
        .path()
        .join("run/user/1000/doc/abc/Portal Game.profile");
    fs::create_dir_all(portal.parent().unwrap()).unwrap();
    fs::write(&portal, "SteamAppId=4242\n").unwrap();
    let host = h
        .out
        .path()
        .join("var/tmp/outside-grants/Portal Game.profile");
    h.answer(PickOutcome::Picked(vec![PickedFile::simulated_grant(
        host.clone(),
        portal,
    )]));

    h.sim.click(cx, "profile-workspace.import-legacy");
    h.settle(cx, |view, cx| {
        view.overlays().depth(cx) == 1 || view.exchange().unwrap().busy().is_none()
    });
    h.view.read_with(cx, |view, cx| {
        assert_eq!(
            view.overlays().depth(cx),
            1,
            "the portal file reaches review"
        );
    });
    h.sim.tap_key(cx, "tab");
    h.sim.tap_key(cx, "enter");
    h.idle(cx);

    let saved = fs::read_to_string(h.dir().join("Portal Game.toml"))
        .expect("the reviewed portal file is imported");
    assert!(saved.contains("4242"), "{saved}");
    assert!(!host.exists());
}

#[gpui::test]
fn legacy_import_refuses_a_taken_name_before_any_review(cx: &mut TestAppContext) {
    let h = harness(cx);
    h.ready(cx, PROFILE);
    let before = fs::read(h.dir().join(format!("{PROFILE}.toml"))).unwrap();
    let legacy = legacy_file(&h, &format!("{PROFILE}.profile"));
    h.answer(PickOutcome::Picked(vec![legacy.into()]));

    h.sim.click(cx, "profile-workspace.import-legacy");
    h.idle(cx);

    h.view
        .read_with(cx, |view, cx| assert_eq!(view.overlays().depth(cx), 0));
    assert_eq!(
        fs::read(h.dir().join(format!("{PROFILE}.toml"))).unwrap(),
        before
    );
}

#[gpui::test]
fn mark_known_good_tags_the_newest_revision(cx: &mut TestAppContext) {
    let h = harness(cx);
    h.ready(cx, PROFILE);
    h.sim.click(cx, "profile-workspace.mark-known-good");
    h.idle(cx);

    let app = h.app().clone();
    let history = block_on(h.app(), async move {
        app.services()
            .profiles
            .config_history(PROFILE.into(), None)
            .await
    })
    .unwrap();
    assert!(history[0].is_last_known_working, "{history:?}");
    assert!(history[1..].iter().all(|r| !r.is_last_known_working));
}

#[gpui::test]
fn the_favorite_toggle_goes_to_the_library_and_never_rescans_health(cx: &mut TestAppContext) {
    let h = harness(cx);
    h.ready(cx, PROFILE);
    let events = Rc::new(RefCell::new(Vec::new()));
    let seen = events.clone();
    cx.update(|cx| {
        cx.subscribe(&h.view, move |_, event: &WorkspaceEvent, _| {
            seen.borrow_mut().push(event.clone());
        })
        .detach();
    });
    h.view.update(cx, |view, cx| {
        view.set_favorite(
            Some(FavoriteState {
                is_favorite: false,
                available: true,
            }),
            cx,
        );
    });

    h.sim.click(cx, "profile-workspace.favorite");
    cx.run_until_parked();
    assert_eq!(
        *events.borrow(),
        [WorkspaceEvent::ToggleFavorite(PROFILE.to_owned())]
    );

    // The host's Library toggle saves through `ProfileWriter::set_favorite`;
    // the event it publishes refreshes favorites only and reloads no hero
    // or health.
    let mut bus = h.app().subscribe();
    let app = h.app().clone();
    block_on(h.app(), async move {
        app.services()
            .profiles
            .set_favorite(PROFILE.to_owned(), true)
            .await
    })
    .unwrap();
    let event = block_on(h.app(), async move { bus.recv().await }).unwrap();
    let ui = ui_event(&event).unwrap();
    assert_eq!(
        library_intents(ui.clone()),
        [LibraryIntent::RefreshFavorites]
    );
    assert!(hero_intents(ui).is_empty());
}

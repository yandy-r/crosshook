//! Profile workspace (M2-05) against the real application services on
//! fixture stores: autosave timing and the YAN-1987 sequence, a failed
//! write and its retry, conflicts with outside writes, and rename,
//! duplicate and delete producing the same files and metadata as Classic.
//!
//! "Classic" is the Tauri command path: `profile_rename`,
//! `profile_duplicate`, `profile_delete` and `profile_save`, which call the
//! same `ProfileWriter` methods. The twin fixture runs them directly.

// Test driver: fixture files and waiting on the app runtime from test
// threads, never a UI thread.
#![allow(clippy::disallowed_methods)]

use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use crosshook_app::bootstrap::BootstrappedApp;
use crosshook_app::AppEvent;
use crosshook_ui::bridge::{
    AppProfileActions, AppProfileAutosave, AppProfileEditor, ProfileChanges, ProfileEditorEffects,
    ProfileEditorIntent as I, UnavailableChooser,
};
use crosshook_ui::screens::profiles::workspace::{Busy, ProfileWorkspaceView};
use crosshook_ui::testing::{fixture_app, open, FixtureApp, Simulator};
use crosshook_view_model::profile::autosave::AutosaveTone;
use crosshook_view_model::profile::editor::{LoadState, OpenTarget, ProfileField};
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::overlay::{Overlays, ToastSpec};
use gpui::{
    div, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, Styled as _,
    TestAppContext, Window,
};

const PROFILE: &str = "bench-game-0000";
#[path = "profile_workspace/library_actions.rs"]
mod library_actions;

/// The fixture profiles have no executable, which blocks every save;
/// tests set this one first.
const EXE: &str = "/games/bench/game.exe";

struct Harness {
    fixture: FixtureApp,
    sim: Simulator,
    view: Entity<ProfileWorkspaceView>,
}

fn harness(cx: &mut TestAppContext) -> Harness {
    workspace(cx, false)
}

struct WorkspaceHost {
    overlays: Overlays,
    focus: FocusLayer,
    workspace: Entity<ProfileWorkspaceView>,
}

impl Render for WorkspaceHost {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        let mut root = div().size_full().child(self.workspace.clone());
        if let Some(layers) = self.overlays.render(&mut self.focus, window, cx) {
            root = root.child(layers);
        }
        let root = self.focus.install(root, |host| &mut host.focus, cx);
        self.overlays.install(root, cx)
    }
}

fn workspace(cx: &mut TestAppContext, embedded: bool) -> Harness {
    cx.executor().allow_parking();
    let fixture = fixture_app().unwrap();
    let runner = ProfileEditorEffects::runner(
        AppProfileEditor::for_fixture(&fixture),
        Rc::new(UnavailableChooser),
    );
    let autosave = AppProfileAutosave::for_fixture(&fixture);
    let changes = ProfileChanges::for_fixture(&fixture);
    let actions = AppProfileActions::for_fixture(&fixture);
    let build = |overlays, window: &mut Window, cx: &mut Context<ProfileWorkspaceView>| {
        ProfileWorkspaceView::new(runner, autosave, changes, actions, overlays, window, cx)
    };
    let (sim, view) = if embedded {
        let (sim, host) = open(cx, |window, cx| {
            cx.new(|cx| {
                let overlays = Overlays::new(cx);
                overlays.attach(window, cx, |host: &mut WorkspaceHost| &mut host.focus);
                let workspace = cx.new(|cx| build(Some(overlays.clone()), window, cx));
                WorkspaceHost {
                    overlays,
                    focus: FocusLayer::new("workspace-host", cx),
                    workspace,
                }
            })
        })
        .unwrap();
        (sim, host.read_with(cx, |host, _| host.workspace.clone()))
    } else {
        open(cx, |window, cx| cx.new(|cx| build(None, window, cx))).unwrap()
    };
    Harness { fixture, sim, view }
}

/// The twin's equivalent of [`Harness::ready`]: Classic `profile_save`
/// with the executable set (the editor derives the working directory).
fn classic_ready(app: &BootstrappedApp, name: &str) {
    classic_save(app, name, |profile| {
        profile.game.executable_path = EXE.to_owned();
        profile.runtime.working_directory = "/games/bench".to_owned();
    });
}

/// Classic's editor save: `profile_load` (no collection layer, extras
/// cleared), `edit`, `profile_save`.
fn classic_save(
    app: &BootstrappedApp,
    name: &str,
    edit: impl FnOnce(&mut crosshook_core::profile::GameProfile) + Send + 'static,
) {
    let app2 = app.clone();
    let name = name.to_owned();
    block_on(app, async move {
        let services = app2.services();
        let profile = services.profiles.load(name.clone()).await?;
        let mut profile = services.collections.apply_defaults(profile, None).await?;
        profile.clear_extra();
        edit(&mut profile);
        services.profiles.save(name, profile).await
    })
    .unwrap();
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

fn profiles_dir(fixture: &FixtureApp) -> PathBuf {
    fixture.root().join("config/crosshook/profiles")
}

fn toml(dir: &Path, name: &str) -> String {
    fs::read_to_string(dir.join(format!("{name}.toml"))).unwrap()
}

fn listing(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

impl Harness {
    fn app(&self) -> &BootstrappedApp {
        self.fixture.app()
    }

    fn dir(&self) -> PathBuf {
        profiles_dir(&self.fixture)
    }

    /// Runs foreground and app-runtime work until `done` holds (10 s cap).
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
            // Timers (the debounce, retries, the saved chip) run on the
            // test clock.
            cx.executor().advance_clock(Duration::from_millis(50));
            cx.run_until_parked();
            if self.view.read_with(cx, |view, cx| done(view, cx)) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "workspace did not settle: {}",
                self.view.read_with(cx, |view, cx| {
                    let e = view.editor().read(cx);
                    format!(
                        "load={:?} name={:?} status={:?} unsaved={} depth={} busy={:?}",
                        e.editor().load_state(),
                        e.editor().saved_name(),
                        e.autosave_status(),
                        e.has_unsaved_changes(),
                        view.overlays().depth(cx),
                        view.busy()
                    )
                })
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn open(&self, cx: &mut TestAppContext, name: &str) {
        let target = OpenTarget::Existing(name.to_owned());
        self.view.update(cx, |view, cx| view.open(target, cx));
        let name = name.to_owned();
        self.settle(cx, move |view, cx| {
            let editor = view.editor().read(cx).editor();
            editor.load_state() == &LoadState::Ready && editor.saved_name() == Some(name.as_str())
        });
    }

    /// Opens `name` and autosaves the executable path, so later edits can
    /// save.
    fn ready(&self, cx: &mut TestAppContext, name: &str) {
        self.open(cx, name);
        self.edit(cx, ProfileField::ExecutablePath, EXE);
        self.wait_written(cx, name, EXE);
    }

    fn edit(&self, cx: &mut TestAppContext, field: ProfileField, value: &str) {
        let intent = I::SetText {
            field,
            value: value.to_owned(),
        };
        self.view.update(cx, |view, cx| {
            view.editor()
                .update(cx, |editor, cx| editor.send(intent, cx));
        });
    }

    /// Waits until nothing is pending and the file holds `needle`.
    fn wait_written(&self, cx: &mut TestAppContext, name: &str, needle: &str) {
        let path = self.dir().join(format!("{name}.toml"));
        let needle = needle.to_owned();
        self.settle(cx, move |view, cx| {
            !view.editor().read(cx).has_unsaved_changes()
                && fs::read_to_string(&path).is_ok_and(|text| text.contains(&needle))
        });
    }

    fn timer_armed(&self, cx: &mut TestAppContext) -> bool {
        self.view
            .read_with(cx, |view, cx| view.editor().read(cx).autosave_timer_armed())
    }
}

#[gpui::test]
fn edits_autosave_after_the_debounce_and_keep_saving_after_the_first_save(cx: &mut TestAppContext) {
    let h = harness(cx);
    h.open(cx, PROFILE);
    let started = cx.executor().now();
    h.edit(cx, ProfileField::ExecutablePath, EXE);

    h.edit(cx, ProfileField::GameName, "First Edit");
    assert!(h.timer_armed(cx), "a dirty editor arms one timer");
    h.wait_written(cx, PROFILE, "First Edit");
    assert!(
        cx.executor().now().saturating_duration_since(started) >= Duration::from_millis(350),
        "written only after the 350 ms debounce"
    );

    // YAN-1987: the second edit after a save is written too.
    h.edit(cx, ProfileField::GameName, "Second Edit");
    h.wait_written(cx, PROFILE, "Second Edit");
    let text = toml(&h.dir(), PROFILE);
    assert!(text.contains("name = \"Second Edit\""), "{text}");

    // Saved: the chip fades and no timer is left while idle.
    h.settle(cx, |view, cx| {
        view.editor().read(cx).autosave_status().tone == AutosaveTone::Idle
    });
    assert!(!h.timer_armed(cx));
}

#[gpui::test]
fn normalized_native_autosave_publishes_origin_without_a_false_conflict(cx: &mut TestAppContext) {
    let h = harness(cx);
    h.ready(cx, PROFILE);
    // Auto-import only copies sources under $HOME (YAN-1583), so the art
    // lives in a scratch dir there; the writer still imports it into the
    // managed media directory exactly as before.
    let home = crosshook_core::platform::base_dirs()
        .expect("home directory")
        .home_dir()
        .to_path_buf();
    let _art_home = tempfile::tempdir_in(&home).unwrap();
    let art = _art_home.path().join("outside-cover.png");
    fs::write(&art, include_bytes!("../../../src-tauri/icons/icon.png")).unwrap();
    let source = art.to_string_lossy().into_owned();
    let path = h.dir().join(format!("{PROFILE}.toml"));
    let mut events = h.app().subscribe();

    h.edit(cx, ProfileField::CoverArtPath, &source);
    h.settle(cx, |view, cx| {
        !view.editor().read(cx).has_unsaved_changes()
            && fs::read_to_string(&path).is_ok_and(|text| {
                !text.contains(&source)
                    && text.contains("custom_cover_art_path = \"")
                    && !text.contains("custom_cover_art_path = \"\"")
            })
    });

    let text = toml(&h.dir(), PROFILE);
    assert!(
        !text.contains(&source),
        "the writer imported the art: {text}"
    );
    assert!(text.contains("/media/covers/"), "managed art path: {text}");
    let event = block_on(h.app(), async move { events.recv().await });
    let Some(AppEvent::ProfilesChanged {
        reason: crosshook_app::ProfileChangeReason::Saved,
        names,
        origin: Some(_),
    }) = event
    else {
        panic!("expected the autosave's origin-tagged Saved event, got {event:?}");
    };
    assert_eq!(names, [PROFILE]);
    h.view.read_with(cx, |view, cx| {
        assert_eq!(view.overlays().depth(cx), 0);
        assert!(!view.editor().read(cx).has_unsaved_changes());
    });
}

#[gpui::test]
fn an_autosaved_edit_writes_the_same_toml_as_classic(cx: &mut TestAppContext) {
    let h = harness(cx);
    let twin = fixture_app().unwrap();
    classic_save(twin.app(), PROFILE, |profile| {
        profile.game.executable_path = EXE.to_owned();
        profile.runtime.working_directory = "/games/bench".to_owned();
        profile.runtime.prefix_path = "/prefixes/edited".to_owned();
    });

    h.open(cx, PROFILE);
    h.edit(cx, ProfileField::ExecutablePath, EXE);
    h.edit(cx, ProfileField::RuntimePrefixPath, "/prefixes/edited");
    h.wait_written(cx, PROFILE, "/prefixes/edited");

    let ours = toml(&h.dir(), PROFILE);
    let classic = toml(&profiles_dir(&twin), PROFILE);
    let root = |text: &str, root: &Path| text.replace(root.to_str().unwrap(), "<root>");
    assert_eq!(root(&ours, h.fixture.root()), root(&classic, twin.root()));
}

#[gpui::test]
fn a_failed_write_keeps_the_edit_and_retry_writes_it(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt as _;
    let h = harness(cx);
    h.ready(cx, PROFILE);
    let dir = h.dir();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o555)).unwrap();

    h.edit(cx, ProfileField::GameName, "Kept Edit");
    h.settle(cx, |view, cx| {
        let editor = view.editor().read(cx);
        editor.autosave_status().tone == AutosaveTone::Error && !editor.autosave_timer_armed()
    });
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
    h.view.read_with(cx, |view, cx| {
        let editor = view.editor().read(cx);
        assert!(editor.has_unsaved_changes());
        assert_eq!(editor.editor().draft().identity.game_name, "Kept Edit");
    });

    h.view.update(cx, |view, cx| {
        view.editor().update(
            cx,
            crosshook_ui::screens::profiles::editor::ProfileEditorView::retry_autosave,
        );
    });
    h.wait_written(cx, PROFILE, "Kept Edit");
}

/// Saves `edit` over `name` the way another window would.
fn outside_save(
    app: &BootstrappedApp,
    name: &str,
    edit: impl FnOnce(&mut crosshook_core::profile::GameProfile) + Send + 'static,
) {
    let app2 = app.clone();
    let name = name.to_owned();
    block_on(app, async move {
        let services = app2.services();
        let mut profile = services.profiles.load(name.clone()).await?;
        profile.clear_extra();
        edit(&mut profile);
        services.profiles.save(name, profile).await
    })
    .unwrap();
}

#[gpui::test]
fn an_outside_write_while_dirty_asks_and_keep_mine_merges_my_fields(cx: &mut TestAppContext) {
    let h = harness(cx);
    h.ready(cx, PROFILE);
    h.edit(cx, ProfileField::GameName, "Mine");
    outside_save(h.app(), PROFILE, |p| {
        p.runtime.working_directory = "/theirs/workdir".to_owned();
    });
    h.settle(cx, |view, cx| {
        view.overlays().depth(cx) == 1
            && view.editor().read(cx).autosave_status().tone == AutosaveTone::Warning
    });
    let text = toml(&h.dir(), PROFILE);
    assert!(
        !text.contains("\"Mine\""),
        "nothing written before the user chose"
    );

    h.view.update(cx, |view, cx| {
        view.editor().update(cx, |editor, cx| {
            editor.resolve_conflict(
                crosshook_view_model::profile::autosave::ConflictResolution::KeepMine,
                cx,
            );
        });
    });
    h.wait_written(cx, PROFILE, "Mine");
    let text = toml(&h.dir(), PROFILE);
    assert!(
        text.contains("/theirs/workdir"),
        "their other field survives:\n{text}"
    );
}

#[gpui::test]
fn an_outside_write_while_dirty_can_be_reloaded(cx: &mut TestAppContext) {
    let h = harness(cx);
    h.ready(cx, PROFILE);
    h.edit(cx, ProfileField::GameName, "Mine");
    outside_save(h.app(), PROFILE, |p| p.game.name = "Theirs".to_owned());
    h.settle(cx, |view, cx| view.overlays().depth(cx) == 1);

    h.view.update(cx, |view, cx| {
        view.editor().update(cx, |editor, cx| {
            editor.resolve_conflict(
                crosshook_view_model::profile::autosave::ConflictResolution::ReloadTheirs,
                cx,
            );
        });
    });
    h.settle(cx, |view, cx| {
        let editor = view.editor().read(cx);
        editor.editor().draft().identity.game_name == "Theirs" && !editor.has_unsaved_changes()
    });
    assert!(toml(&h.dir(), PROFILE).contains("Theirs"));
}

#[gpui::test]
fn a_file_edited_outside_crosshook_is_not_overwritten(cx: &mut TestAppContext) {
    let h = harness(cx);
    h.ready(cx, PROFILE);
    let path = h.dir().join(format!("{PROFILE}.toml"));
    // A text editor changes the file: no profiles-changed event.
    let edited = fs::read_to_string(&path)
        .unwrap()
        .replace("name = \"Bench Game 0000\"", "name = \"Hand Edited\"");
    assert!(edited.contains("Hand Edited"));
    fs::write(&path, &edited).unwrap();

    h.edit(cx, ProfileField::RuntimePrefixPath, "/prefixes/mine");
    h.settle(cx, |view, cx| view.overlays().depth(cx) == 1);
    assert_eq!(fs::read_to_string(&path).unwrap(), edited);
}

/// Puts `name` among the favorites (metadata) through `profile_set_favorite`.
fn favorite(app: &BootstrappedApp, name: &str) {
    let app2 = app.clone();
    let name = name.to_owned();
    block_on(app, async move {
        app2.services().profiles.set_favorite(name, true).await
    })
    .unwrap();
}

fn favorites(app: &BootstrappedApp) -> Vec<String> {
    let app2 = app.clone();
    block_on(app, async move {
        app2.services().profiles.list_favorites().await
    })
    .unwrap()
}

#[gpui::test]
fn embedded_rename_matches_classic_and_undo_restores_the_original(cx: &mut TestAppContext) {
    let h = workspace(cx, true);
    let twin = fixture_app().unwrap();
    classic_ready(twin.app(), PROFILE);
    favorite(h.app(), PROFILE);
    favorite(twin.app(), PROFILE);
    let app = twin.app().clone();
    block_on(twin.app(), async move {
        app.services()
            .profiles
            .rename(PROFILE.to_owned(), "Renamed Game".to_owned())
            .await
    })
    .unwrap();

    h.ready(cx, PROFILE);
    h.sim.click(cx, "profile-editor.section.0");
    h.sim.tap_key(cx, "f2");
    h.settle(cx, |view, cx| view.overlays().depth(cx) == 1);
    h.sim.tap_key(cx, "secondary-a");
    h.sim.tap_key(cx, "backspace");
    h.sim.type_text(cx, "Renamed Game");
    h.sim.tap_key(cx, "enter");
    h.settle(cx, |view, cx| {
        view.busy().is_none()
            && view.overlays().depth(cx) == 0
            && view.editor().read(cx).editor().saved_name() == Some("Renamed Game")
    });

    assert_eq!(listing(&h.dir()), listing(&profiles_dir(&twin)));
    let root = |text: String, root: &Path| text.replace(root.to_str().unwrap(), "<root>");
    assert_eq!(
        root(toml(&h.dir(), "Renamed Game"), h.fixture.root()),
        root(toml(&profiles_dir(&twin), "Renamed Game"), twin.root())
    );
    assert_eq!(favorites(h.app()), favorites(twin.app()));
    assert_eq!(favorites(h.app()), vec!["Renamed Game".to_owned()]);
    // Focus comes back to the bar once the renamed profile is loaded.
    h.settle(cx, |view, cx| {
        view.focused(cx).map(|id| id.as_str().to_owned()).as_deref()
            == Some("profile-workspace.rename")
    });
    // The explicit open is the only load of the new name: the workspace's
    // own bus echo has been consumed without a second reload.
    h.settle(cx, |view, _| !view.rename_echo_pending_for_test());
    h.view.read_with(cx, |view, cx| {
        let loads = view
            .editor()
            .read(cx)
            .opened_profiles_for_test()
            .iter()
            .filter(|name| name.as_str() == "Renamed Game")
            .count();
        assert_eq!(loads, 1, "the rename echo must not reload the profile");
    });

    let other_ran = Rc::new(std::cell::Cell::new(false));
    let recorded = other_ran.clone();
    let other = h.view.update(cx, |view, cx| {
        view.overlays().toast_with_action(
            ToastSpec::info("Another page"),
            "profile-rename-undo",
            "Undo other action",
            move |_, _, _, _| recorded.set(true),
            cx,
        )
    });
    h.sim.render(cx);
    h.sim.click(cx, format!("toast.{}.action", other.0));
    assert!(other_ran.get());
    assert!(h.dir().join("Renamed Game.toml").exists());

    let [window] = cx
        .windows()
        .try_into()
        .expect("the workspace test has one window");
    let undo = cx
        .update_window(window, |_, window, _| {
            gpui_base::test_support::snapshots(window)
                .into_iter()
                .find(|widget| widget.label() == Some("Undo"))
                .and_then(|widget| widget.path().last().cloned())
                .expect("the rename toast has an Undo button")
        })
        .unwrap();
    h.sim.click(cx, undo);
    h.settle(cx, |view, cx| {
        view.busy().is_none() && view.editor().read(cx).editor().saved_name() == Some(PROFILE)
    });
    assert!(h.dir().join(format!("{PROFILE}.toml")).exists());
    assert!(!h.dir().join("Renamed Game.toml").exists());
    assert_eq!(favorites(h.app()), vec![PROFILE.to_owned()]);
}

#[gpui::test]
fn an_outside_rename_still_reloads_the_open_profile(cx: &mut TestAppContext) {
    let h = harness(cx);
    h.ready(cx, PROFILE);

    // A direct ProfileWriter rename is another client's command path: the
    // workspace did not arm an own-rename note and must hear this event.
    let app = h.app().clone();
    block_on(h.app(), async move {
        app.services()
            .profiles
            .rename(PROFILE.to_owned(), "Outside Renamed".to_owned())
            .await
    })
    .unwrap();

    h.settle(cx, |view, cx| {
        let editor = view.editor().read(cx);
        editor.editor().load_state() == &LoadState::Ready
            && editor.editor().saved_name() == Some("Outside Renamed")
    });
    h.view.read_with(cx, |view, cx| {
        assert!(!view.rename_echo_pending_for_test());
        let loads = view
            .editor()
            .read(cx)
            .opened_profiles_for_test()
            .iter()
            .filter(|name| name.as_str() == "Outside Renamed")
            .count();
        assert_eq!(loads, 1, "the outside rename must reach autosave");
    });
    assert!(!h.dir().join(format!("{PROFILE}.toml")).exists());
    assert!(h.dir().join("Outside Renamed.toml").exists());
}

#[gpui::test]
fn rename_refuses_a_taken_name_inline(cx: &mut TestAppContext) {
    let h = harness(cx);
    h.ready(cx, PROFILE);
    // Keyboard: Tab to Rename, then activate it.
    for _ in 0..4 {
        h.sim.tap_key(cx, "tab");
        let focused = h.view.read_with(cx, |view, cx| {
            view.focused(cx).map(|id| id.as_str().to_owned())
        });
        if focused.as_deref() == Some("profile-workspace.rename") {
            break;
        }
    }
    h.sim.tap_key(cx, "enter");
    h.settle(cx, |view, cx| view.overlays().depth(cx) == 1);
    h.sim.tap_key(cx, "secondary-a");
    h.sim.tap_key(cx, "backspace");
    h.sim.type_text(cx, "BENCH-GAME-0001");
    h.sim.tap_key(cx, "enter");
    cx.run_until_parked();
    h.view.read_with(cx, |view, cx| {
        assert_eq!(view.overlays().depth(cx), 1, "the dialog stays open");
        assert_eq!(view.busy(), None);
    });
    assert!(h.dir().join(format!("{PROFILE}.toml")).exists());
    // Escape closes it without renaming; focus returns to its opener.
    h.sim.tap_key(cx, "escape");
    h.settle(cx, |view, cx| view.overlays().depth(cx) == 0);
    h.view.read_with(cx, |view, cx| {
        assert_eq!(
            view.focused(cx).map(|id| id.as_str().to_owned()).as_deref(),
            Some("profile-workspace.rename")
        );
    });
}

#[gpui::test]
fn duplicate_matches_classic_and_opens_the_copy(cx: &mut TestAppContext) {
    let h = harness(cx);
    let twin = fixture_app().unwrap();
    classic_ready(twin.app(), PROFILE);
    let app = twin.app().clone();
    let copy = block_on(twin.app(), async move {
        app.services().profiles.duplicate(PROFILE.to_owned()).await
    })
    .unwrap()
    .into_output()
    .name;
    assert_eq!(copy, format!("{PROFILE} (Copy)"));

    h.ready(cx, PROFILE);
    h.sim.click(cx, "profile-workspace.duplicate");
    let expected = copy.clone();
    h.settle(cx, move |view, cx| {
        view.busy().is_none()
            && view.editor().read(cx).editor().saved_name() == Some(expected.as_str())
    });
    assert_eq!(listing(&h.dir()), listing(&profiles_dir(&twin)));
    let root = |text: String, root: &Path| text.replace(root.to_str().unwrap(), "<root>");
    assert_eq!(
        root(toml(&h.dir(), &copy), h.fixture.root()),
        root(toml(&profiles_dir(&twin), &copy), twin.root())
    );
}

#[gpui::test]
fn delete_asks_first_then_matches_classic_and_opens_the_next_profile(cx: &mut TestAppContext) {
    let h = harness(cx);
    let twin = fixture_app().unwrap();
    let app = twin.app().clone();
    block_on(twin.app(), async move {
        app.services().profiles.delete(PROFILE.to_owned()).await
    })
    .unwrap();

    h.ready(cx, PROFILE);
    // A pending edit is dropped, never written behind the delete.
    h.edit(cx, ProfileField::GameName, "Doomed Edit");
    h.view.update(
        cx,
        crosshook_ui::screens::profiles::workspace::ProfileWorkspaceView::request_delete,
    );
    h.settle(cx, |view, cx| view.overlays().depth(cx) == 1);
    assert_eq!(
        h.view.read_with(cx, |view, _| view.busy()),
        Some(Busy::Deleting)
    );
    // The confirm arms after a short delay; then Delete.
    cx.executor().advance_clock(Duration::from_secs(1));
    h.sim.tap_key(cx, "tab");
    h.sim.tap_key(cx, "enter");
    h.settle(cx, |view, cx| {
        view.busy().is_none()
            && view.editor().read(cx).editor().saved_name() == Some("bench-game-0001")
    });
    cx.executor().advance_clock(Duration::from_secs(5));
    cx.run_until_parked();

    assert_eq!(listing(&h.dir()), listing(&profiles_dir(&twin)));
    assert!(!h.dir().join(format!("{PROFILE}.toml")).exists());
}

#[gpui::test]
fn cancelling_delete_restores_focus_to_the_delete_button(cx: &mut TestAppContext) {
    let h = harness(cx);
    h.ready(cx, PROFILE);
    h.sim.click(cx, "profile-workspace.delete");
    h.settle(cx, |view, cx| view.overlays().depth(cx) == 1);
    h.sim.tap_key(cx, "escape");
    h.settle(cx, |view, cx| {
        view.busy().is_none() && view.overlays().depth(cx) == 0
    });
    h.view.read_with(cx, |view, cx| {
        assert_eq!(
            view.focused(cx).map(|id| id.as_str().to_owned()).as_deref(),
            Some("profile-workspace.delete")
        );
    });

    // Cancel starts focused in the confirmation, so Enter exercises the button path too.
    h.sim.click(cx, "profile-workspace.delete");
    h.settle(cx, |view, cx| view.overlays().depth(cx) == 1);
    h.sim.tap_key(cx, "enter");
    h.settle(cx, |view, cx| {
        view.busy().is_none() && view.overlays().depth(cx) == 0
    });
    h.view.read_with(cx, |view, cx| {
        assert_eq!(
            view.focused(cx).map(|id| id.as_str().to_owned()).as_deref(),
            Some("profile-workspace.delete")
        );
    });
}

#[gpui::test]
fn keep_my_changes_after_an_outside_delete_saves_the_profile_again(cx: &mut TestAppContext) {
    let h = harness(cx);
    h.ready(cx, PROFILE);
    h.edit(cx, ProfileField::GameName, "Survivor");
    let app = h.app().clone();
    block_on(h.app(), async move {
        app.services().profiles.delete(PROFILE.to_owned()).await
    })
    .unwrap();
    h.settle(cx, |view, cx| view.overlays().depth(cx) == 1);
    assert!(!h.dir().join(format!("{PROFILE}.toml")).exists());

    h.view.update(cx, |view, cx| {
        view.editor().update(cx, |editor, cx| {
            editor.resolve_conflict(
                crosshook_view_model::profile::autosave::ConflictResolution::KeepMine,
                cx,
            );
        });
    });
    h.wait_written(cx, PROFILE, "Survivor");
}

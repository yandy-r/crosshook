//! Profile editor (M2-04) against the real application services on fixture
//! stores: byte-identical saves with Classic, validation focus and
//! announcements, and no service call per keystroke.
//!
//! The port's context and Proton discovery are fixed, so no test reads the
//! developer's real Steam install.
//!
//! "Classic" below is the Classic editor's save path as the Tauri commands
//! run it: `profile_load` (load, no collection layer, `clear_extra`), the
//! user's edits on the profile, then `profile_save` (`ProfileWriter::save`).

// Test driver: fixture files and waiting on the app runtime from test
// threads, never a UI thread.
#![allow(clippy::disallowed_methods)]

use std::cell::{Cell, RefCell};
use std::fs;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use crosshook_app::bootstrap::BootstrappedApp;
use crosshook_core::profile::GameProfile;
use crosshook_ui::bridge::{
    AppProfileEditor, LocalFuture, ProfileEditorEffects, ProfileEditorIntent as I,
    ProfileEditorPort, UnavailableChooser,
};
use crosshook_ui::screens::profiles::editor::ProfileEditorView;
use crosshook_ui::testing::{fixture_app, open, FixtureApp, Simulator};
use crosshook_view_model::launch::preview::CsvCoverage;
use crosshook_view_model::launch::LaunchMethod;
use crosshook_view_model::profile::editor::{
    ArtKind, AutoPopulateResult, EditorContext, LoadState, OpenTarget, ProfileField,
    ProtonInstallOption, ProtonMatchStatus, ProtonSuggestion, SteamMetadataLookupResult,
    SteamMetadataLookupState, TrainerLoadingMode, UmuPreference,
};
use crosshook_view_model::ServiceError;
use gpui::{px, size, AppContext as _, Entity, TestAppContext};

const SEED: &[u8] = include_bytes!("../../crosshook-app/tests/fixtures/profile_writer/seed.toml");
const SAVE: &[u8] = include_bytes!("../../crosshook-app/tests/fixtures/profile_writer/save.toml");

/// Counts every port call so tests can prove typing calls nothing. The
/// advisory lookups (YAN-2690) are answered here without a service, so no
/// test reads the developer's Steam install or reaches the network.
#[derive(Clone)]
struct Counting {
    inner: AppProfileEditor,
    calls: Rc<Cell<usize>>,
    hints: Rc<RefCell<Vec<&'static str>>>,
}

impl Counting {
    fn tick(&self, hint: Option<&'static str>) {
        self.calls.set(self.calls.get() + 1);
        if let Some(hint) = hint {
            self.hints.borrow_mut().push(hint);
        }
    }
}

impl ProfileEditorPort for Counting {
    /// Fixed, so no test reads the developer's `$HOME` Steam install or
    /// profiles.
    fn load_context(&self) -> LocalFuture<Result<EditorContext, ServiceError>> {
        self.tick(None);
        Box::pin(std::future::ready(Ok(EditorContext {
            configured_steam_client_install_path: String::new(),
            discovered_steam_client_path: String::new(),
            has_writable_proton_install_root: false,
            trainer_types: Vec::new(),
            trainer_types_error: None,
            global_umu_preference: UmuPreference::Auto,
            offline_mode: true,
            has_steamgriddb_api_key: false,
            profile_names: Vec::new(),
        })))
    }
    fn load_profile(&self, name: String) -> LocalFuture<Result<GameProfile, ServiceError>> {
        self.tick(None);
        self.inner.load_profile(name)
    }
    fn list_proton_installs(
        &self,
        root: crosshook_view_model::profile::editor::SteamClientPathInput,
    ) -> LocalFuture<Result<Vec<ProtonInstallOption>, ServiceError>> {
        self.tick(None);
        let _ = root;
        Box::pin(std::future::ready(Ok(Vec::new())))
    }
    fn auto_populate(
        &self,
        game_path: String,
        root: crosshook_view_model::profile::editor::SteamClientPathInput,
    ) -> LocalFuture<Result<AutoPopulateResult, ServiceError>> {
        self.tick(None);
        self.inner.auto_populate(game_path, root)
    }
    fn import_art(&self, path: String, kind: ArtKind) -> LocalFuture<Result<String, ServiceError>> {
        self.tick(None);
        self.inner.import_art(path, kind)
    }
    fn fetch_art(
        &self,
        app_id: String,
        kind: ArtKind,
    ) -> LocalFuture<Result<Option<String>, ServiceError>> {
        self.tick(None);
        self.inner.fetch_art(app_id, kind)
    }
    fn save(&self, name: String, profile: GameProfile) -> LocalFuture<Result<(), ServiceError>> {
        self.tick(None);
        self.inner.save(name, profile)
    }
    fn check_umu_coverage(&self, _: String) -> LocalFuture<Result<CsvCoverage, ServiceError>> {
        self.tick(Some("coverage"));
        Box::pin(std::future::ready(Ok(CsvCoverage::Found)))
    }
    fn fetch_game_metadata(
        &self,
        _: String,
    ) -> LocalFuture<Result<SteamMetadataLookupResult, ServiceError>> {
        self.tick(Some("metadata"));
        // No details, as an unreachable store: the bar hides.
        Box::pin(std::future::ready(Ok(SteamMetadataLookupResult {
            state: SteamMetadataLookupState::Unavailable,
            ..SteamMetadataLookupResult::default()
        })))
    }
    fn proton_suggestion(
        &self,
        _: String,
        _: crosshook_view_model::profile::editor::SteamClientPathInput,
    ) -> LocalFuture<Result<ProtonSuggestion, ServiceError>> {
        self.tick(Some("suggestion"));
        Box::pin(std::future::ready(Ok(ProtonSuggestion {
            status: ProtonMatchStatus::Unknown,
            ..ProtonSuggestion::default()
        })))
    }
    fn install_proton_version(&self, _: String) -> LocalFuture<Result<(), ServiceError>> {
        self.tick(Some("install"));
        Box::pin(std::future::ready(Err(ServiceError::new(
            crosshook_view_model::ServiceErrorKind::Unavailable,
            "unused",
        ))))
    }
}

struct Harness {
    fixture: FixtureApp,
    sim: Simulator,
    view: Entity<ProfileEditorView>,
    calls: Rc<Cell<usize>>,
    hints: Rc<RefCell<Vec<&'static str>>>,
}

fn harness(cx: &mut TestAppContext) -> Harness {
    cx.executor().allow_parking();
    let fixture = fixture_app().unwrap();
    let calls = Rc::new(Cell::new(0));
    let hints = Rc::new(RefCell::new(Vec::new()));
    let port = Counting {
        inner: AppProfileEditor::for_fixture(&fixture),
        calls: calls.clone(),
        hints: hints.clone(),
    };
    let runner = ProfileEditorEffects::runner(port, Rc::new(UnavailableChooser));
    let (sim, view) = open(cx, move |window, cx| {
        cx.new(|cx| ProfileEditorView::new(runner, window, cx))
    })
    .unwrap();
    Harness {
        fixture,
        sim,
        view,
        calls,
        hints,
    }
}

/// Nothing pending: the profile is ready, Proton discovery answered and no
/// hint request is in flight.
fn settled(view: &ProfileEditorView) -> bool {
    let editor = view.editor();
    editor.load_state() == &LoadState::Ready
        && matches!(
            editor.proton_installs(),
            crosshook_view_model::profile::editor::ProtonInstalls::Loaded(..)
        )
        && !editor.hints_in_flight()
}

impl Harness {
    fn profiles_dir(&self) -> PathBuf {
        self.fixture.root().join("config/crosshook/profiles")
    }

    fn app(&self) -> &BootstrappedApp {
        self.fixture.app()
    }

    fn send(&self, cx: &mut TestAppContext, intent: I) {
        self.view.update(cx, |view, cx| view.send(intent, cx));
        self.sim.render(cx);
    }

    /// Runs foreground and app-runtime work until `done` holds (10 s cap).
    fn settle(&self, cx: &mut TestAppContext, done: impl Fn(&ProfileEditorView) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            cx.run_until_parked();
            self.sim.render(cx);
            if self.view.read_with(cx, |view, _| done(view)) {
                return;
            }
            assert!(Instant::now() < deadline, "editor did not settle");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn open(&self, cx: &mut TestAppContext, target: OpenTarget) {
        self.view.update(cx, |view, cx| view.open(target, cx));
        self.settle(cx, settled);
    }

    /// Bounds of a debug-selector element in the last frame; `None` when it
    /// was not painted.
    fn drawn(
        &self,
        cx: &mut TestAppContext,
        selector: &'static str,
    ) -> Option<gpui::Bounds<gpui::Pixels>> {
        self.sim.drawn(cx, selector)
    }

    fn save(&self, cx: &mut TestAppContext) {
        self.sim.click(cx, "profile-editor.save");
        self.settle(cx, |view| {
            let editor = view.editor();
            !editor.is_saving() && editor.load_state() == &LoadState::Ready
        });
        self.view.read_with(cx, |view, _| {
            assert!(
                view.editor().form_error().is_none(),
                "{:?}",
                view.editor().form_error()
            );
        });
    }

    /// Classic's save path: `profile_load`, `edit`, `profile_save`.
    fn classic_save(&self, name: &str, edit: impl FnOnce(&mut GameProfile)) {
        let app = self.app().clone();
        let load_name = name.to_owned();
        let mut profile = self
            .block_on(async move {
                let services = app.services();
                let profile = services.profiles.load(load_name).await?;
                let mut profile = services.collections.apply_defaults(profile, None).await?;
                profile.clear_extra();
                Ok::<_, crosshook_app::AppError>(profile)
            })
            .unwrap();
        edit(&mut profile);
        let app = self.app().clone();
        let name = name.to_owned();
        self.block_on(async move { app.services().profiles.save(name, profile).await })
            .unwrap();
    }

    fn block_on<T: Send + 'static>(
        &self,
        work: impl std::future::Future<Output = T> + Send + 'static,
    ) -> T {
        let (tx, rx) = std::sync::mpsc::channel();
        drop(self.app().spawn(async move {
            let _ = tx.send(work.await);
        }));
        rx.recv_timeout(Duration::from_secs(10))
            .expect("app work finished")
    }
}

fn text_id(field: ProfileField) -> String {
    format!("profile-editor.{}", field.id())
}

/// Drives the UI's non-Send local future on the test thread while the fixture
/// app does its work. The noop waker is sufficient because this test polls on
/// a short deadline; no UI thread or runtime block_on is involved.
fn block_on_local<T>(future: LocalFuture<T>) -> T {
    let mut future = future;
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let std::task::Poll::Ready(value) = std::future::Future::poll(future.as_mut(), &mut cx) {
            return value;
        }
        assert!(Instant::now() < deadline, "local future did not finish");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn replace_text(h: &Harness, cx: &mut TestAppContext, field: ProfileField, text: &str) {
    let id = text_id(field);
    h.sim.click(cx, id);
    h.sim.tap_key(cx, "secondary-a");
    h.sim.tap_key(cx, "backspace");
    h.sim.type_text(cx, text);
}

#[gpui::test]
fn the_profile_sections_tab_list_has_an_accessible_name(cx: &mut TestAppContext) {
    cx.update(|cx| {
        cx.set_global(crosshook_widgets::a11y::snapshot::Recorder::default());
    });
    let h = harness(cx);
    h.open(cx, OpenTarget::Existing("bench-game-0000".to_owned()));
    let (update, _) = cx.update(|cx| crosshook_widgets::a11y::snapshot::tree(cx));
    let tree = accesskit_consumer::Tree::new(update, true);
    let state = tree.state();
    fn find(node: gpui_test_node::Node<'_>) -> Option<gpui_test_node::Node<'_>> {
        if node.role() == gpui::accesskit::Role::TabList {
            return Some(node);
        }
        for child in node.children() {
            if let Some(found) = find(child) {
                return Some(found);
            }
        }
        None
    }
    let tabs = find(state.root()).expect("the profile section tab list");
    assert_eq!(tabs.label().as_deref(), Some("Profile sections"));
}

#[gpui::test]
fn saving_the_golden_seed_matches_the_m1_38_fixture(cx: &mut TestAppContext) {
    let h = harness(cx);
    fs::write(h.profiles_dir().join("Alpha.toml"), SEED).unwrap();
    h.open(cx, OpenTarget::Existing("Alpha".to_owned()));
    replace_text(&h, cx, ProfileField::GameName, "Alpha Updated");
    h.save(cx);
    assert_eq!(
        String::from_utf8(fs::read(h.profiles_dir().join("Alpha.toml")).unwrap()).unwrap(),
        String::from_utf8(SAVE.to_vec()).unwrap()
    );
}

#[gpui::test]
fn every_section_saves_byte_identical_to_classic(cx: &mut TestAppContext) {
    let h = harness(cx);
    let path = h.profiles_dir().join("bench-game-0000.toml");
    let original = fs::read(&path).unwrap();

    h.classic_save("bench-game-0000", |p| {
        p.game.name = "Edited Game".to_owned();
        p.game.executable_path = "/games/edited/game.exe".to_owned();
        // GameSection derives the working directory with the executable.
        p.runtime.working_directory = "/games/edited".to_owned();
        p.runtime.prefix_path = "/prefixes/edited".to_owned();
        p.runtime.steam_app_id = "1245620".to_owned();
        p.runtime.umu_store = "gog".to_owned();
        p.runtime.umu_codename = "edited_game".to_owned();
        p.runtime.umu_preference = Some(crosshook_core::settings::UmuPreference::Proton);
        p.runtime.proton_path = "/proton/edited/proton".to_owned();
        p.steam.launcher.display_name = "Edited Launcher".to_owned();
        p.trainer.path = "/trainers/edited.exe".to_owned();
        p.trainer.loading_mode = crosshook_core::profile::TrainerLoadingMode::CopyToPrefix;
        p.trainer.required_protontricks = vec!["dxvk".to_owned()];
        p.launch.network_isolation = false;
        p.game.custom_cover_art_path = "/art/cover.png".to_owned();
        p.game.custom_portrait_art_path = "/art/portrait.png".to_owned();
        p.game.custom_background_art_path = "/art/background.png".to_owned();
        p.steam.launcher.icon_path = "/art/icon.png".to_owned();
    });
    let classic = fs::read(&path).unwrap();
    fs::write(&path, &original).unwrap();

    h.open(cx, OpenTarget::Existing("bench-game-0000".to_owned()));
    replace_text(&h, cx, ProfileField::GameName, "Edited Game");
    for (field, value) in [
        (ProfileField::ExecutablePath, "/games/edited/game.exe"),
        (ProfileField::RuntimePrefixPath, "/prefixes/edited"),
        (ProfileField::RuntimeSteamAppId, "1245620"),
        (ProfileField::UmuStore, "gog"),
        (ProfileField::UmuCodename, "edited_game"),
        (ProfileField::RuntimeProtonPath, "/proton/edited/proton"),
        (ProfileField::LauncherDisplayName, "Edited Launcher"),
        (ProfileField::TrainerPath, "/trainers/edited.exe"),
        (ProfileField::CoverArtPath, "/art/cover.png"),
        (ProfileField::PortraitArtPath, "/art/portrait.png"),
        (ProfileField::BackgroundArtPath, "/art/background.png"),
        (ProfileField::LauncherIconPath, "/art/icon.png"),
    ] {
        h.send(
            cx,
            I::SetText {
                field,
                value: value.to_owned(),
            },
        );
    }
    h.send(cx, I::SetUmuPreference(Some(UmuPreference::Proton)));
    h.send(cx, I::SetLoadingMode(TrainerLoadingMode::CopyToPrefix));
    h.send(cx, I::DependencyInput("dxvk".to_owned()));
    h.send(cx, I::AddDependency);
    h.send(cx, I::SetNetworkIsolation(false));
    h.save(cx);
    assert_eq!(
        String::from_utf8(fs::read(&path).unwrap()).unwrap(),
        String::from_utf8(classic).unwrap()
    );
}

#[gpui::test]
fn a_new_profile_saves_like_classic_create_empty_profile(cx: &mut TestAppContext) {
    let h = harness(cx);
    h.classic_save_new("Classic New");
    h.open(cx, OpenTarget::New);
    replace_text(&h, cx, ProfileField::ProfileName, "Native New");
    h.send(
        cx,
        I::SetText {
            field: ProfileField::ExecutablePath,
            value: "/games/new/new.exe".to_owned(),
        },
    );
    h.save(cx);
    let read =
        |name: &str| fs::read_to_string(h.profiles_dir().join(format!("{name}.toml"))).unwrap();
    assert_eq!(read("Native New"), read("Classic New"));
    h.view.read_with(cx, |view, _| {
        assert_eq!(view.editor().saved_name(), Some("Native New"));
        assert!(!view.editor().is_editable(ProfileField::ProfileName));
    });
}

impl Harness {
    /// Classic's new-profile save: `createEmptyProfile()` plus the typed
    /// executable, through `profile_save`.
    fn classic_save_new(&self, name: &str) {
        let mut profile = crosshook_view_model::profile::editor::empty_profile();
        profile.game.executable_path = "/games/new/new.exe".to_owned();
        profile.runtime.working_directory = "/games/new".to_owned();
        let app = self.app().clone();
        let name = name.to_owned();
        self.block_on(async move { app.services().profiles.save(name, profile).await })
            .unwrap();
    }
}

#[gpui::test]
fn invalid_save_shows_errors_by_the_fields_and_focuses_the_first(cx: &mut TestAppContext) {
    let h = harness(cx);
    h.open(cx, OpenTarget::New);
    h.sim.click(cx, "profile-editor.save");
    cx.run_until_parked();
    h.sim.render(cx);
    h.sim.render(cx);
    let name_error = h.sim.find(cx, "field-error:profile-editor.profile");
    assert_eq!(name_error.role(), Some(gpui::Role::Alert));
    let exe_error = h
        .sim
        .find(cx, "field-error:profile-editor.game.executable_path");
    assert_eq!(exe_error.role(), Some(gpui::Role::Alert));
    let spoken = h.view.read_with(cx, |view, cx| {
        view.announcer()
            .current(crosshook_widgets::overlay::Politeness::Assertive, cx)
            .map(|message| message.text)
    });
    assert_eq!(
        spoken.as_deref(),
        Some("Profile Name: Profile name is required.")
    );
    let focused = h.view.read_with(cx, |view, _| view.focused().cloned());
    assert_eq!(
        focused.as_ref().map(|id| id.as_str().to_owned()),
        Some(text_id(ProfileField::ProfileName))
    );
}

#[gpui::test]
fn typing_calls_no_service_and_method_switches_sections(cx: &mut TestAppContext) {
    let h = harness(cx);
    h.open(cx, OpenTarget::Existing("bench-game-0001".to_owned()));
    // Context, Proton discovery and every hint have both answered: nothing is pending.
    h.settle(cx, settled);
    let before = h.calls.get();
    let hints_before = h.hints.borrow().len();
    h.sim.click(cx, text_id(ProfileField::GameName));
    h.sim.tap_key(cx, "end");
    h.sim.type_text(cx, " typed");
    cx.run_until_parked();
    assert_eq!(h.calls.get(), before, "typing must not call a service");
    h.view.read_with(cx, |view, _| {
        assert!(view.editor().draft().identity.game_name.ends_with(" typed"));
        assert!(view.editor().is_dirty());
    });
    // Blur commits the game name: exactly one runtime suggestion lookup for
    // the new name, and a second blur of the same name asks nothing more.
    h.send(cx, I::Blur(ProfileField::GameName));
    h.settle(cx, |view| !view.editor().hints_in_flight());
    assert_eq!(h.calls.get(), before + 1, "blur asks once");
    assert_eq!(h.hints.borrow()[hints_before..], ["suggestion"]);
    h.send(cx, I::Blur(ProfileField::GameName));
    cx.run_until_parked();
    assert_eq!(h.calls.get(), before + 1, "the same query is memoized");

    // The Steam App ID (steam): typing calls nothing, blur asks the game
    // metadata once for the new app id, and again nothing more.
    h.send(
        cx,
        I::SelectSection(crosshook_view_model::profile::editor::EditorSection::Runtime),
    );
    let before = h.calls.get();
    let hints_before = h.hints.borrow().len();
    replace_text(&h, cx, ProfileField::SteamAppId, "1245620");
    assert_eq!(
        h.calls.get(),
        before,
        "typing an app id must not call a service"
    );
    h.send(cx, I::Blur(ProfileField::SteamAppId));
    h.settle(cx, |view| !view.editor().hints_in_flight());
    assert_eq!(h.calls.get(), before + 1, "blur asks once");
    assert_eq!(h.hints.borrow()[hints_before..], ["metadata"]);
    h.send(cx, I::Blur(ProfileField::SteamAppId));
    cx.run_until_parked();
    assert_eq!(h.calls.get(), before + 1, "the same app id is memoized");
    // The bar hides: the store was unreachable for this app id.
    assert!(h.drawn(cx, "profile-editor.game-metadata").is_none());

    // The prefix dependency input: typing calls nothing either. (The Trainer
    // section is taller than the window, so make room first.)
    cx.simulate_window_resize(h.sim.window(), size(px(960.), px(1600.)));
    h.sim.render(cx);
    h.send(
        cx,
        I::SelectSection(crosshook_view_model::profile::editor::EditorSection::Trainer),
    );
    let before = h.calls.get();
    replace_text(&h, cx, ProfileField::PrefixDependencies, "dotnet");
    assert_eq!(
        h.calls.get(),
        before,
        "typing a dependency must not call a service"
    );
    h.view.read_with(cx, |view, _| {
        assert_eq!(view.editor().dependency_input(), "dotnet");
        assert!(view
            .editor()
            .draft()
            .trainer
            .required_protontricks
            .is_empty());
    });

    h.send(cx, I::SetLaunchMethod(LaunchMethod::Native));
    assert!(h
        .sim
        .try_find(cx, "profile-editor.section.trainer")
        .is_none());
    h.send(
        cx,
        I::SelectSection(crosshook_view_model::profile::editor::EditorSection::Runtime),
    );
    assert!(h
        .sim
        .try_find(cx, text_id(ProfileField::WorkingDirectory))
        .is_some());
    assert!(h
        .sim
        .try_find(cx, text_id(ProfileField::RuntimePrefixPath))
        .is_none());
}

#[gpui::test]
fn typing_a_new_profile_name_calls_no_service(cx: &mut TestAppContext) {
    let h = harness(cx);
    h.open(cx, OpenTarget::New);
    h.settle(cx, settled);
    let before = h.calls.get();
    // The Profile Name input is editable until the first save; its rows come
    // from the context, never a service.
    replace_text(&h, cx, ProfileField::ProfileName, "Native New");
    cx.run_until_parked();
    assert_eq!(
        h.calls.get(),
        before,
        "typing a name must not call a service"
    );
    h.send(cx, I::Blur(ProfileField::ProfileName));
    cx.run_until_parked();
    assert_eq!(h.calls.get(), before, "blurring a name asks nothing");
    h.view.read_with(cx, |view, _| {
        assert_eq!(view.editor().draft().identity.name, "Native New");
        assert!(view.editor().is_editable(ProfileField::ProfileName));
    });
}

#[gpui::test]
fn tabbing_through_a_long_section_scrolls_each_control_into_view(cx: &mut TestAppContext) {
    let h = harness(cx);
    h.open(cx, OpenTarget::Existing("bench-game-0001".to_owned()));
    h.send(
        cx,
        I::SelectSection(crosshook_view_model::profile::editor::EditorSection::Runtime),
    );
    h.sim.click(cx, "profile-editor.steam.app_id");
    cx.update(|cx| cx.set_reduce_motion(true));
    // The test window is 600 px tall; the Runtime section is taller.
    let mut lowest = 0.0_f32;
    for _ in 0..40 {
        h.sim.tap_key(cx, "tab");
        cx.run_until_parked();
        h.sim.render(cx);
        let (id, rect) = h
            .view
            .read_with(cx, |view, _| (view.focused().cloned(), view.focused_rect()));
        let (Some(id), Some(rect)) = (id, rect) else {
            continue;
        };
        lowest = lowest.max(rect.y + rect.height);
        assert!(
            rect.y >= 0.0 && rect.y + rect.height <= 600.0,
            "{id} not revealed: {rect:?}"
        );
    }
    assert!(lowest > 300.0, "tabbing never left the top of the section");
}

#[gpui::test]
fn an_offline_fetch_miss_is_an_empty_result_not_an_error(cx: &mut TestAppContext) {
    let h = harness(cx);
    let port = AppProfileEditor::for_fixture(&h.fixture);
    let result = block_on_local(port.fetch_art("220".into(), ArtKind::Cover));
    assert_eq!(result, Ok(None));
}

#[gpui::test]
fn browse_without_a_file_chooser_falls_back_to_typing(cx: &mut TestAppContext) {
    let h = harness(cx);
    h.open(cx, OpenTarget::Existing("bench-game-0000".to_owned()));
    h.sim.click(
        cx,
        format!("{}.browse", text_id(ProfileField::ExecutablePath)),
    );
    h.settle(cx, |view| {
        view.editor()
            .field_error(ProfileField::ExecutablePath)
            .is_some()
    });
    let error = h
        .sim
        .find(cx, "field-error:profile-editor.game.executable_path");
    assert_eq!(error.role(), Some(gpui::Role::Alert));
    replace_text(&h, cx, ProfileField::ExecutablePath, "/typed/game.exe");
    h.view.read_with(cx, |view, _| {
        assert_eq!(
            view.editor().draft().identity.executable_path,
            "/typed/game.exe"
        );
        assert_eq!(
            view.editor().field_error(ProfileField::ExecutablePath),
            None
        );
    });
}

#[gpui::test]
fn creating_refuses_a_saved_name_and_never_replaces_it(cx: &mut TestAppContext) {
    let h = harness(cx);
    let port = AppProfileEditor::for_fixture(&h.fixture);
    let before = fs::read(h.profiles_dir().join("bench-game-0000.toml")).unwrap();

    let refused = block_on_local(port.create("bench-game-0000".to_owned(), GameProfile::default()));
    let error = refused.expect_err("a saved name is refused");
    assert_eq!(
        error.kind,
        crosshook_view_model::ServiceErrorKind::Validation { field: "profile" }
    );
    assert_eq!(
        error.message,
        crosshook_view_model::onboarding::duplicate_name_message("bench-game-0000")
    );
    assert_eq!(
        fs::read(h.profiles_dir().join("bench-game-0000.toml")).unwrap(),
        before,
        "the saved profile is untouched"
    );

    block_on_local(port.create("brand-new".to_owned(), GameProfile::default()))
        .expect("a new name is saved");
    assert!(h.profiles_dir().join("brand-new.toml").is_file());
    let again = block_on_local(port.create("brand-new".to_owned(), GameProfile::default()));
    assert!(again.is_err(), "the new profile is protected too");
}

#[path = "../../../gpui-test-node.rs"]
mod gpui_test_node;

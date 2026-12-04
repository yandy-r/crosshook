//! The core-loop harness (M2-09): the production [`Shell`] over a fixture app
//! (tempdir TOML and SQLite stores seeded from M0-01), with the real Library
//! and Hero Detail hosts and a fake launch runner ([`FakeLaunch`]).
//!
//! "Classic" is the Tauri command path: the same `ProfileWriter` and service
//! methods the React UI's `invoke()` calls reach (`profile_save`,
//! `profile_rename`, `profile_duplicate`, `profile_delete`,
//! `profile_set_favorite`, `profile_mark_known_good`, `profile_export_toml`).
//! A twin fixture runs them directly, and each flow that saves compares the
//! files and metadata byte for byte.
//!
//! Test driver: fixture files and waiting on the app runtime from test
//! threads, never a UI thread.
#![allow(clippy::disallowed_methods)]

#[path = "../../support/fake_launch.rs"]
mod fake_launch;
pub mod window;

use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use crosshook_app::bootstrap::BootstrappedApp;
use crosshook_ui::bridge::Session;
use crosshook_ui::platform::clipboard::MemoryClipboard;
use crosshook_ui::screens::install::InstallHost;
use crosshook_ui::shell::{Shell, ShellHost};
use crosshook_ui::testing::{fixture_app, fixture_session, open_at, FixtureApp, Simulator};
use crosshook_view_model::hero::HeroTab;
use crosshook_view_model::launch::LaunchStatus;
use crosshook_view_model::library::{LibraryIntent, LibraryViewModel, LoadState, SessionId};
pub use fake_launch::{diagnostic, exited, injection, line, FakeLaunch, PREFIX};
use gpui::{App, AppContext, ElementId, Entity, TestAppContext};

/// A fixture profile; its game has no executable, which blocks every save
/// (Classic `validateProfileForSave`) until a test sets one.
pub const PROFILE: &str = "bench-game-0000";
/// The other fixture profile, a different game.
pub const OTHER: &str = "bench-game-0001";
/// The desktop viewport the shell opens at (the Steam Deck's, 1280x800).
pub const VIEWPORT: (f32, f32) = (1280., 800.);

pub struct Harness {
    fixture: FixtureApp,
    pub sim: Simulator,
    pub shell: Entity<Shell>,
    /// The fake launch runner's state and session streams.
    pub fake: FakeLaunch,
    pub clipboard: Rc<MemoryClipboard>,
}

/// Opens the shell on the Library, waits for the cards, and keeps everything
/// alive for the test.
pub fn open(cx: &mut TestAppContext) -> Harness {
    open_at_viewport(cx, VIEWPORT)
}

/// [`open`] at a `(width, height)` logical viewport, for flows whose layout depends on the
/// breakpoint (the console is a drawer on a wide window, a status bar on the deck).
pub fn open_at_viewport(cx: &mut TestAppContext, viewport: (f32, f32)) -> Harness {
    cx.executor().allow_parking();
    let fixture = fixture_app().unwrap();
    let session: Session = fixture_session(&fixture);
    let fake = FakeLaunch::default();
    let clipboard = Rc::new(MemoryClipboard::default());
    let mut host: ShellHost = crosshook_ui::testing::fixture_shell_host(
        &session,
        Some(fake_launch::launch_host(&fake, clipboard.clone())),
    );
    // The Trainer tab's copies go to memory, never the system clipboard.
    if let Some(hero) = host.hero.as_mut() {
        hero.trainer_clipboard = Some(clipboard.clone());
    }
    let (sim, shell) = open_at(cx, viewport, |window, cx| {
        cx.new(|cx| Shell::new(host, window, cx))
    })
    .unwrap();
    let harness = Harness {
        fixture,
        sim,
        shell,
        fake,
        clipboard,
    };
    harness.settle(cx, |shell, cx| {
        library(shell, cx).load_state() == LoadState::Loaded
    });
    harness
}

pub fn library<'a>(shell: &'a Shell, cx: &'a App) -> &'a LibraryViewModel {
    shell
        .library()
        .expect("the fixture shell has a Library")
        .read(cx)
        .view_model()
}

/// Opens the same fixture shell with a custom Install & Run host (real
/// services where the test supplies them, fakes everywhere else).
pub fn open_with_install(
    cx: &mut TestAppContext,
    install: InstallHost,
    fixture: FixtureApp,
) -> Harness {
    cx.executor().allow_parking();
    let session: Session = fixture_session(&fixture);
    let fake = FakeLaunch::default();
    let clipboard = Rc::new(MemoryClipboard::default());
    let mut host: ShellHost = crosshook_ui::testing::fixture_shell_host(
        &session,
        Some(fake_launch::launch_host(&fake, clipboard.clone())),
    );
    if let Some(hero) = host.hero.as_mut() {
        hero.trainer_clipboard = Some(clipboard.clone());
    }
    host.install = Some(install);
    let (sim, shell) = open_at(cx, VIEWPORT, |window, cx| {
        cx.new(|cx| Shell::new(host, window, cx))
    })
    .unwrap();
    let harness = Harness {
        fixture,
        sim,
        shell,
        fake,
        clipboard,
    };
    harness.settle(cx, |shell, cx| {
        library(shell, cx).load_state() == LoadState::Loaded
    });
    harness
}

/// The names of the cards the grid shows, in order.
pub fn visible_names(shell: &Shell, cx: &App) -> Vec<String> {
    library(shell, cx)
        .visible_names()
        .map(str::to_owned)
        .collect()
}

/// Runs app work on the fixture runtime and waits for it (10 s cap).
pub fn block_on<T: Send + 'static>(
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

/// Classic's editor save: `profile_load` (no collection layer, extras
/// cleared), the user's edit, then `profile_save`.
pub fn classic_save(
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

/// The favorite profile names (metadata), as Classic's star leaves them.
pub fn favorites(app: &BootstrappedApp) -> Vec<String> {
    let app2 = app.clone();
    block_on(app, async move {
        app2.services().profiles.list_favorites().await
    })
    .unwrap()
}

/// Sets one favorite flag the way Classic's star does (`profile_set_favorite`).
pub fn set_favorite(app: &BootstrappedApp, name: &str, favorite: bool) {
    let app2 = app.clone();
    let name = name.to_owned();
    block_on(app, async move {
        app2.services().profiles.set_favorite(name, favorite).await
    })
    .unwrap();
}

/// A profile's config history, newest first (Classic `list_config_history`).
pub fn config_history(
    app: &BootstrappedApp,
    name: &str,
) -> Vec<crosshook_app::services::profiles::ConfigRevisionSummary> {
    let app2 = app.clone();
    let name = name.to_owned();
    block_on(app, async move {
        app2.services().profiles.config_history(name, None).await
    })
    .unwrap()
}

/// Classic's `profile_rename` / `profile_duplicate` / `profile_delete`: the
/// same `ProfileWriter` methods the Tauri commands call.
pub fn classic_rename(app: &BootstrappedApp, from: &str, to: &str) {
    let app2 = app.clone();
    let (from, to) = (from.to_owned(), to.to_owned());
    block_on(app, async move {
        app2.services().profiles.rename(from, to).await
    })
    .unwrap();
}

pub fn classic_duplicate(app: &BootstrappedApp, name: &str) -> String {
    let app2 = app.clone();
    let name = name.to_owned();
    block_on(app, async move {
        app2.services().profiles.duplicate(name).await
    })
    .unwrap()
    .into_output()
    .name
}

pub fn classic_delete(app: &BootstrappedApp, name: &str) {
    let app2 = app.clone();
    let name = name.to_owned();
    block_on(
        app,
        async move { app2.services().profiles.delete(name).await },
    )
    .unwrap();
}

/// Classic's trainer save (`useHeroTrainerAutosave` → `profile_save`):
/// `profile_load` (no collection layer, `clear_extra`,
/// `normalizeProfileForEdit`), the user's trainer edit, `ProfileWriter::save`.
pub fn classic_trainer_save(
    app: &BootstrappedApp,
    name: &str,
    edit: impl FnOnce(&mut crosshook_core::profile::GameProfile) + Send + 'static,
) {
    let app2 = app.clone();
    let load_name = name.to_owned();
    let mut profile = block_on(app, async move {
        let services = app2.services();
        let profile = services.profiles.load(load_name).await?;
        let mut profile = services.collections.apply_defaults(profile, None).await?;
        profile.clear_extra();
        Ok::<_, crosshook_app::AppError>(crosshook_core::profile::normalize_profile_for_edit(
            profile,
        ))
    })
    .unwrap();
    edit(&mut profile);
    let app3 = app.clone();
    let name = name.to_owned();
    block_on(app, async move {
        app3.services().profiles.save(name, profile).await
    })
    .unwrap();
}

pub fn profiles_dir(fixture: &FixtureApp) -> PathBuf {
    fixture.root().join("config/crosshook/profiles")
}

pub fn toml(dir: &Path, name: &str) -> String {
    fs::read_to_string(dir.join(format!("{name}.toml"))).unwrap()
}

pub fn listing(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// Whether any logged service call starts with `prefix`.
pub fn starts_with(calls: &[String], prefix: &str) -> bool {
    calls.iter().any(|call| call.starts_with(prefix))
}

/// Whether Hero Detail's profile and health loads have both answered. A
/// `Load` is already `Some` while still `Loading`, so `profile().is_some()`
/// would pass before the app runtime had replied.
pub fn hero_loaded(shell: &Shell, cx: &App) -> bool {
    shell.hero().is_some_and(|hero| {
        let vm = hero.read(cx).view_model();
        let profile_answered = vm.profile().is_some_and(|load| !load.is_loading());
        let health_answered = vm.health().is_some_and(|load| !load.is_loading());
        profile_answered && health_answered
    })
}

/// Two fixture roots differ; the profile TOML embeds its own, so compare with
/// the root replaced by a marker.
pub fn uproot(text: &str, root: &Path) -> String {
    text.replace(root.to_str().unwrap(), "<root>")
}

impl Harness {
    pub fn app(&self) -> &BootstrappedApp {
        self.fixture.app()
    }

    pub fn dir(&self) -> PathBuf {
        profiles_dir(&self.fixture)
    }

    pub fn root(&self) -> &Path {
        self.fixture.root()
    }

    /// A second fixture for the Classic twin of this harness's fixture.
    pub fn twin(&self) -> FixtureApp {
        fixture_app().unwrap()
    }

    /// Runs foreground and app-runtime work until `done` holds (10 s cap).
    /// Timers (the autosave debounce, retries, toasts) run on the test clock.
    pub fn settle(&self, cx: &mut TestAppContext, done: impl Fn(&Shell, &App) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            cx.run_until_parked();
            self.sim.render(cx);
            if self.shell.read_with(cx, |shell, cx| done(shell, cx)) {
                return;
            }
            cx.executor().advance_clock(Duration::from_millis(50));
            cx.run_until_parked();
            if self.shell.read_with(cx, |shell, cx| done(shell, cx)) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "the shell did not settle: {}",
                self.state(cx)
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// A one-line picture of the shell, for settle failures.
    fn state(&self, cx: &mut TestAppContext) -> String {
        self.shell.read_with(cx, |shell, cx| {
            let vm = library(shell, cx);
            let install = shell.install().map(|screen| {
                let model = screen.read(cx).install_model();
                (
                    model.stage(),
                    model.error().map(str::to_owned),
                    model.general_error().map(str::to_owned),
                    model.field_error(crosshook_view_model::install::InstallField::PrefixPath),
                    model.field_error(crosshook_view_model::install::InstallField::InstallerPath),
                    model.field_error(crosshook_view_model::install::InstallField::ProtonPath),
                    model.field_error(crosshook_view_model::install::InstallField::ProfileName),
                    model.default_prefix_error().map(str::to_owned),
                    model.required_fields().first_missing_id(),
                )
            });
            format!(
                "load={:?} visible={:?} selected={:?} overlays={} hero={:?} install={:?}",
                vm.load_state(),
                visible_names(shell, cx),
                vm.selected_name(),
                shell.overlays().depth(cx),
                shell
                    .hero()
                    .map(|hero| hero.read(cx).view_model().game().map(str::to_owned)),
                install,
            )
        })
    }

    /// The names of the cards the grid shows, in order.
    pub fn names(&self, cx: &mut TestAppContext) -> Vec<String> {
        self.shell.read_with(cx, visible_names)
    }

    /// How many modals, menus and popovers are open.
    pub fn depth(&self, cx: &mut TestAppContext) -> usize {
        self.shell
            .read_with(cx, |shell, cx| shell.overlays().depth(cx))
    }

    /// Whether a widget whose accessible name contains `text` is drawn.
    pub fn labelled(&self, cx: &mut TestAppContext, text: &str) -> bool {
        !self.widgets(cx, |label| label.contains(text)).is_empty()
    }

    /// The observed widgets inside the open overlays whose accessible name is
    /// exactly `label` (menu items, dialog buttons and fields). Empty when
    /// none is drawn.
    pub fn overlay_widgets(&self, cx: &mut TestAppContext, label: &str) -> Vec<ElementId> {
        self.widgets(cx, |shown| shown == label)
            .into_iter()
            .filter(|(path, _)| path.iter().any(|id| format!("{id:?}").contains("overlay")))
            .map(|(_, id)| id)
            .collect()
    }

    /// Clicks the observed widget named exactly `label` (a menu item, a dialog
    /// button, a toast's action).
    pub fn click_widget(&self, cx: &mut TestAppContext, label: &str) {
        let id = self
            .widgets(cx, |shown| shown == label)
            .pop()
            .map(|(_, id)| id)
            .unwrap_or_else(|| panic!("no widget named {label:?}: {}", self.state(cx)));
        self.sim.click(cx, id);
    }

    /// The drawn dialog or form field named `label` (its accessible name),
    /// with its value.
    pub fn field(&self, cx: &mut TestAppContext, label: &str) -> gpui_kit::test::ElementSnapshot {
        window::field(cx, label).unwrap_or_else(|| panic!("no field named {label:?}"))
    }

    /// Runs frames until `done` holds on the drawn window (focus, observed
    /// widgets); 10 s cap. Timers do not advance here.
    pub fn settle_window(
        &self,
        cx: &mut TestAppContext,
        done: impl Fn(&Self, &mut TestAppContext) -> bool,
    ) {
        window::render_until(
            cx,
            &self.sim,
            |cx| done(self, cx),
            |cx| format!("the window did not settle: focus {:?}", self.focused_id(cx)),
        );
    }

    /// `(path, id)` of every observed widget whose label satisfies `match_label`.
    fn widgets(
        &self,
        cx: &mut TestAppContext,
        match_label: impl Fn(&str) -> bool,
    ) -> Vec<(Vec<ElementId>, ElementId)> {
        window::widgets(cx, match_label)
    }

    /// Whether a toast is on screen (its Dismiss control is an observed
    /// widget; the toast card itself is not).
    pub fn toast_shown(&self, cx: &mut TestAppContext) -> bool {
        window::toast_shown(cx)
    }

    /// The text last written to the shell's clipboard.
    pub fn clipboard_text(&self, cx: &mut TestAppContext) -> Option<String> {
        use crosshook_ui::platform::clipboard::Clipboard as _;
        cx.update(|cx| self.clipboard.read_text(cx))
    }

    /// The lines the console shows for session `id`.
    pub fn console_lines<C: AppContext>(&self, cx: &C, id: &str) -> Vec<String> {
        self.shell
            .read_with(cx, |shell, cx| {
                shell.console().read_with(cx, |console, _| {
                    let ring = console.log(&SessionId::new(id)).cloned();
                    ring.map(|ring| {
                        ring.flush();
                        ring.read(|r| {
                            (0..r.shown_len())
                                .filter_map(|i| r.shown(i))
                                .map(|line| line.text.to_string())
                                .collect::<Vec<_>>()
                        })
                    })
                })
            })
            .unwrap_or_default()
    }

    /// Whether the console drawer is collapsed (the status bar).
    pub fn console_collapsed<C: AppContext>(&self, cx: &C) -> bool {
        self.shell.read_with(cx, |shell, cx| {
            shell
                .console()
                .read_with(cx, |console, _| console.model().is_collapsed())
        })
    }

    /// The shown Hero Detail tab.
    pub fn tab<C: AppContext>(&self, cx: &C) -> Option<HeroTab> {
        self.shell.read_with(cx, |shell, cx| {
            shell
                .hero()
                .unwrap()
                .read_with(cx, |hero, _| hero.view_model().tab())
        })
    }

    /// Whether Hero Detail has a game open.
    pub fn hero_open<C: AppContext>(&self, cx: &C) -> bool {
        self.shell.read_with(cx, |shell, cx| {
            shell
                .hero()
                .is_some_and(|hero| hero.read_with(cx, |hero, _| hero.view_model().is_open()))
        })
    }

    /// The control the focus layer records as focused (the layer drives gpui's
    /// focus; the virtual grid's observed snapshot does not report it).
    pub fn layer_focus<C: AppContext>(&self, cx: &C) -> Option<String> {
        self.shell.read_with(cx, |shell, _| {
            shell
                .focus()
                .zones()
                .focused()
                .map(|id| id.as_str().to_owned())
        })
    }

    /// The observed widget with GPUI focus, as `(path, label)`.
    pub fn focused(&self, cx: &mut TestAppContext) -> Option<(Vec<ElementId>, Option<String>)> {
        let [window] = cx.windows().try_into().expect("one test window");
        cx.update_window(window, |_, window, _| {
            gpui_base::test_support::snapshots(window)
                .into_iter()
                .filter(|widget| widget.focused() == Some(true))
                .max_by_key(|widget| widget.path().len())
                .map(|widget| (widget.path().to_vec(), widget.label().map(str::to_owned)))
        })
        .unwrap()
    }

    /// The last id in the focused widget's path.
    pub fn focused_id(&self, cx: &mut TestAppContext) -> Option<String> {
        self.focused(cx)
            .and_then(|(path, _)| path.last().map(|id| format!("{id:?}")))
    }

    /// The launch panel's status.
    pub fn status<C: AppContext>(&self, cx: &C) -> LaunchStatus {
        self.shell.read_with(cx, |shell, cx| {
            shell.launch_flow().unwrap().read_with(cx, |flow, cx| {
                flow.panel()
                    .read_with(cx, |panel, _| panel.state().status().clone())
            })
        })
    }

    /// Waits for the Trainer tab's pending edit to be written: nothing unsaved
    /// and the profile TOML holding `needle`.
    pub fn trainer_written(&self, cx: &mut TestAppContext, name: &str, needle: &str) {
        let path = self.dir().join(format!("{name}.toml"));
        self.settle(cx, |shell, cx| {
            let trainer = shell.hero().unwrap().read(cx);
            let clean = trainer.trainer().read(cx).draft().is_some()
                && !trainer.trainer().read(cx).has_unsaved();
            clean && fs::read_to_string(&path).is_ok_and(|text| text.contains(needle))
        });
    }

    /// Replaces the text of the focused text input: select all, delete, type.
    pub fn replace_focused_text(&self, cx: &mut TestAppContext, text: &str) {
        self.sim.tap_key(cx, "secondary-a");
        self.sim.tap_key(cx, "backspace");
        self.sim.type_text(cx, text);
    }

    /// Types `text` into the editor field `id`, replacing its value.
    pub fn replace_field(&self, cx: &mut TestAppContext, id: &str, text: &str) {
        self.sim.click(cx, id.to_owned());
        self.replace_focused_text(cx, text);
    }

    /// Scrolls Hero Detail's page down, as a wheel event over its tab strip
    /// does: the page is one scroll container, and at the deck viewport the
    /// editor's Identity section sits below the fold.
    pub fn scroll_hero_page(&self, cx: &mut TestAppContext) {
        let [window] = cx.windows().try_into().expect("one test window");
        cx.update_window(window, |_, window, cx| {
            use gpui_kit::test::TestWindowExt as _;
            window.scroll(
                "hero.tab.1",
                gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.), gpui::px(-300.))),
                cx,
            );
        })
        .unwrap();
        self.sim.render(cx);
    }

    /// Waits until profile `name`'s TOML on disk holds `needle`.
    pub fn profile_written(&self, cx: &mut TestAppContext, name: &str, needle: &str) {
        let path = self.dir().join(format!("{name}.toml"));
        self.settle(cx, move |_, _| {
            fs::read_to_string(&path).is_ok_and(|text| text.contains(needle))
        });
    }

    /// Opens the card context menu (Shift+F10 on the focused grid, whose
    /// cursor is on `name`) and activates the item labelled `item`.
    pub fn context_menu(&self, cx: &mut TestAppContext, name: &str, item: &str) {
        self.focus_grid(cx);
        self.select(cx, name);
        self.sim.tap_key(cx, "shift-f10");
        assert_eq!(self.depth(cx), 1, "the context menu is open");
        self.click_widget(cx, item);
    }

    /// The grid's cursor and the Library selection on `name`, through the
    /// Library's own intent (what a card click does).
    pub fn select(&self, cx: &mut TestAppContext, name: &str) {
        let library = self
            .shell
            .read_with(cx, |shell, _| shell.library().unwrap().clone());
        library.update(cx, |screen, cx| {
            screen.send(LibraryIntent::Select(Some(name.to_owned())), cx);
        });
        self.sim.render(cx);
    }

    /// Presses Enter on the focused grid: the selected card's details open
    /// (Classic: double click, Enter or the details button).
    pub fn open_hero(&self, cx: &mut TestAppContext, name: &str) {
        self.focus_grid(cx);
        self.select(cx, name);
        self.sim.tap_key(cx, "enter");
        self.settle(cx, |shell, cx| {
            shell
                .hero()
                .is_some_and(|hero| hero.read(cx).view_model().game() == Some(name))
        });
        // The profile and health loads answer through the app runtime.
        self.settle(cx, hero_loaded);
    }

    /// Focuses the grid or list (one focus stop) with a click, as a card
    /// click does. Call before [`Harness::select`]: the click may select the
    /// card under the pointer.
    pub fn focus_grid(&self, cx: &mut TestAppContext) {
        let id = self.shell.read_with(cx, |shell, cx| {
            shell.library().unwrap().read(cx).items_focus_id()
        });
        let focused = self
            .sim
            .try_find(cx, id.as_str().to_owned())
            .is_some_and(|widget| widget.focused() == Some(true));
        if !focused {
            self.sim.click(cx, id.as_str().to_owned());
        }
    }
}

//! Support for the editor simulator tests: scripted fakes for the port and
//! the art chooser, and the harness that drives the real editor on a headless
//! window (the cover source fake lives in [`super::covers`]).

use std::cell::RefCell;
use std::future::ready;
use std::rc::Rc;
use std::time::{Duration, Instant};

use crosshook_view_model::launch::options::CapabilityStatus;
use crosshook_view_model::launch::preview::CsvCoverage;
use crosshook_view_model::profile::editor::{
    ArtKind, AutoPopulateResult, EditorContext, EditorSection, LoadState, LoadedProfile,
    OpenTarget, PickerSpec, ProfileField, ProtonInstallOption, ProtonInstalls, ProtonSuggestion,
    SteamMetadataLookupResult, UmuPreference,
};
use crosshook_view_model::{ServiceError, ServiceErrorKind};
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::overlay::{Overlays, Politeness};
use gpui::{
    div, px, size, AnyWindowHandle, App, AppContext as _, Bounds, Context, Entity, IntoElement,
    ParentElement as _, Pixels, Render, Styled as _, TestAppContext, VisualTestContext, Window,
};
use tokio::sync::oneshot;

use crate::bridge::{
    FileChooser, LocalFuture, ProfileBase, ProfileEditorArtHost, ProfileEditorEffects,
    ProfileEditorIntent, ProfileEditorPort, ProfileEditorRuntime,
};
use crate::media::{CoverState, Rgb};

use crate::screens::profiles::editor::{field_focus_id, ProfileEditorView};
use crate::testing::{initialize, open_root, Simulator};
use crate::theme::backdrop::BackdropCache;

use super::covers::ScriptedCovers;

// The fake below implements the bridge's port, whose signature names the
// profile type; nothing here calls the core crate.
use crate::bridge::ProfileEditorTestProfile;

pub(super) const COVER: ProfileField = ProfileField::CoverArtPath;
pub(super) const APP_ID: &str = "1245620";
/// Dominant colour of automatic (app-id) art.
pub(super) const AUTO: Rgb = Rgb {
    r: 36,
    g: 96,
    b: 188,
};
/// Dominant colour of a custom file: light, so the scrim has to adapt.
pub(super) const CUSTOM: Rgb = Rgb {
    r: 236,
    g: 196,
    b: 86,
};

/// Every service call the editor made.
#[derive(Default)]
pub(super) struct Log {
    pub(super) imports: Vec<(String, ArtKind)>,
    pub(super) fetches: Vec<(String, ArtKind)>,
    pub(super) saves: usize,
    /// The last profile a save wrote.
    pub(super) saved: Option<ProfileEditorTestProfile>,
    /// Capability snapshot reads (the Trainer gamescope gate).
    pub(super) capability_reads: usize,
    /// Capability snapshot reads fail while set.
    pub(super) capabilities_fail: bool,
    /// umu coverage checks: the app ids asked.
    pub(super) coverage: Vec<String>,
    /// metadata lookups: the app ids asked.
    pub(super) metadata: Vec<String>,
    /// suggestion lookups: `(game name, Steam root given)`.
    pub(super) suggestions: Vec<(String, Option<String>)>,
    /// Proton versions an install was asked for.
    pub(super) installs: Vec<String>,
    /// Proton install listings, in order.
    pub(super) proton_lists: usize,
}

/// The scripted answers to the YAN-2690 hint lookups. Defaults hide every
/// extra: coverage `Found` (no note), no metadata (the bar), no suggestion
/// (the banner) and a successful install.
#[derive(Clone)]
pub(super) struct Hints {
    coverage: Result<CsvCoverage, ServiceError>,
    metadata: Option<SteamMetadataLookupResult>,
    suggestion: Option<ProtonSuggestion>,
    install: Result<(), ServiceError>,
    /// Detected Proton installs every listing answers.
    installs: Vec<ProtonInstallOption>,
}

impl Default for Hints {
    fn default() -> Self {
        Self {
            coverage: Ok(CsvCoverage::Found),
            metadata: None,
            suggestion: None,
            install: Ok(()),
            installs: Vec::new(),
        }
    }
}

/// How the harness hosts the editor's overlays.
#[derive(Clone, Copy, Default)]
pub(super) enum OverlaysHost {
    /// No handle passed (the bare editor).
    #[default]
    None,
    /// The editor owns and draws its overlays (a standalone workspace).
    Standalone,
    /// The editor gets the root view's handle (the embedded route).
    Embedded,
    /// The host embeds a group of section bodies, like Community adjustment.
    SectionGroup,
}

/// What one test scripts: the loaded context and profile, the cached
/// art per kind (`ArtKind::ALL` order), which is what `fetch_art` answers,
/// and the hint answers.
pub(super) struct Script {
    context: EditorContext,
    profile: ProfileEditorTestProfile,
    cached: [Option<String>; 3],
    hints: Hints,
    overlays: OverlaysHost,
}

impl Script {
    pub(super) fn new(profile: ProfileEditorTestProfile) -> Self {
        Self {
            context: EditorContext {
                configured_steam_client_install_path: "/steam".to_owned(),
                discovered_steam_client_path: "/steam-default".to_owned(),
                trainer_types: Vec::new(),
                trainer_types_error: None,
                global_umu_preference: UmuPreference::Auto,
                offline_mode: false,
                has_steamgriddb_api_key: true,
                profile_names: Vec::new(),
            },
            profile,
            cached: [Some("/cache/cover.png".to_owned()), None, None],
            hints: Hints::default(),
            overlays: OverlaysHost::None,
        }
    }

    /// Offline mode and SteamGridDB key presence of the loaded context.
    pub(super) fn context(mut self, offline: bool, key: bool) -> Self {
        self.context.offline_mode = offline;
        self.context.has_steamgriddb_api_key = key;
        self
    }

    /// Nothing is cached for any kind, so every fetch misses.
    pub(super) fn fetch_miss(mut self) -> Self {
        self.cached = [None, None, None];
        self
    }

    /// The global runner of the loaded context (per-profile overrides win).
    pub(super) fn global_runner(mut self, runner: UmuPreference) -> Self {
        self.context.global_umu_preference = runner;
        self
    }

    /// The existing profile names the context lists.
    pub(super) fn names(mut self, names: &[&str]) -> Self {
        self.context.profile_names = names.iter().map(|name| (*name).to_owned()).collect();
        self
    }

    /// The umu coverage answer for every app id asked.
    pub(super) fn coverage(mut self, coverage: CsvCoverage) -> Self {
        self.hints.coverage = Ok(coverage);
        self
    }

    /// The metadata lookup answer for every app id asked.
    pub(super) fn metadata(mut self, lookup: SteamMetadataLookupResult) -> Self {
        self.hints.metadata = Some(lookup);
        self
    }

    /// The runtime suggestion answer for every game asked.
    pub(super) fn suggestion(mut self, suggestion: ProtonSuggestion) -> Self {
        self.hints.suggestion = Some(suggestion);
        self
    }

    /// The install outcome.
    pub(super) fn install(mut self, outcome: Result<(), ServiceError>) -> Self {
        self.hints.install = outcome;
        self
    }

    /// Detected Proton installs every listing answers.
    pub(super) fn installs(mut self, installs: Vec<ProtonInstallOption>) -> Self {
        self.hints.installs = installs;
        self
    }

    /// No default Steam root in the context (none derived either, since the
    /// profile has no Steam prefix path).
    pub(super) fn no_steam_root(mut self) -> Self {
        self.context.configured_steam_client_install_path.clear();
        self.context.discovered_steam_client_path.clear();
        self
    }

    /// How the editor gets an overlay host.
    pub(super) fn overlays(mut self, host: OverlaysHost) -> Self {
        self.overlays = host;
        self
    }
}

/// A saved `proton_run` profile; `app_id` feeds automatic art, `cover` a custom file.
pub(super) fn profile(app_id: &str, cover: &str) -> ProfileEditorTestProfile {
    let mut profile = crosshook_view_model::profile::editor::empty_profile();
    profile.game.name = "Alpha Quest".to_owned();
    profile.game.executable_path = "/games/alpha/alpha.exe".to_owned();
    profile.runtime.working_directory = "/games/alpha".to_owned();
    profile.runtime.steam_app_id = app_id.to_owned();
    profile.game.custom_cover_art_path = cover.to_owned();
    profile
}

fn cancelled() -> ServiceError {
    ServiceError::new(ServiceErrorKind::Cancelled, "dropped")
}

/// Answers every effect at once from the script and logs the service calls.
struct FakePort {
    script: Script,
    log: Rc<RefCell<Log>>,
    art: ProfileEditorArtHost,
    /// Installs waiting for the test's release while held.
    install_gate: Rc<InstallGate>,
}

/// Holds installs so a test can observe the banner's installing state.
#[derive(Default)]
pub(super) struct InstallGate {
    hold: std::cell::Cell<bool>,
    pending: RefCell<Vec<oneshot::Sender<()>>>,
}

impl InstallGate {
    /// Holds every later install until released.
    pub(super) fn hold(&self, hold: bool) {
        self.hold.set(hold);
    }

    /// Installs waiting for a release.
    pub(super) fn pending(&self) -> usize {
        self.pending.borrow().len()
    }

    /// Lets every held install finish with the scripted outcome.
    pub(super) fn release(&self) {
        for reply in self.pending.borrow_mut().drain(..) {
            let _ = reply.send(());
        }
    }
}

impl ProfileEditorPort for FakePort {
    fn load_context(&self) -> LocalFuture<Result<EditorContext, ServiceError>> {
        Box::pin(ready(Ok(self.script.context.clone())))
    }

    fn load_profile(
        &self,
        _: String,
    ) -> LocalFuture<Result<ProfileEditorTestProfile, ServiceError>> {
        Box::pin(ready(Ok(self.script.profile.clone())))
    }

    fn list_proton_installs(
        &self,
        _: crosshook_view_model::profile::editor::SteamClientPathInput,
    ) -> LocalFuture<Result<Vec<ProtonInstallOption>, ServiceError>> {
        self.log.borrow_mut().proton_lists += 1;
        Box::pin(ready(Ok(self.script.hints.installs.clone())))
    }

    fn auto_populate(
        &self,
        _: String,
        _: crosshook_view_model::profile::editor::SteamClientPathInput,
    ) -> LocalFuture<Result<AutoPopulateResult, ServiceError>> {
        Box::pin(ready(Err(ServiceError::new(
            ServiceErrorKind::Internal,
            "unused",
        ))))
    }

    fn import_art(&self, path: String, kind: ArtKind) -> LocalFuture<Result<String, ServiceError>> {
        self.log.borrow_mut().imports.push((path, kind));
        Box::pin(ready(Ok(format!("/managed/media/{}.png", kind.as_str()))))
    }

    fn fetch_art(
        &self,
        app_id: String,
        kind: ArtKind,
    ) -> LocalFuture<Result<Option<String>, ServiceError>> {
        self.log.borrow_mut().fetches.push((app_id, kind));
        Box::pin(ready(Ok(self.script.cached[kind as usize].clone())))
    }

    fn save(
        &self,
        _: String,
        profile: ProfileEditorTestProfile,
    ) -> LocalFuture<Result<(), ServiceError>> {
        let mut log = self.log.borrow_mut();
        log.saves += 1;
        log.saved = Some(profile);
        Box::pin(ready(Ok(())))
    }

    fn check_umu_coverage(&self, app_id: String) -> LocalFuture<Result<CsvCoverage, ServiceError>> {
        self.log.borrow_mut().coverage.push(app_id);
        Box::pin(ready(self.script.hints.coverage.clone()))
    }

    fn fetch_game_metadata(
        &self,
        app_id: String,
    ) -> LocalFuture<Result<SteamMetadataLookupResult, ServiceError>> {
        self.log.borrow_mut().metadata.push(app_id);
        Box::pin(ready(self.script.hints.metadata.clone().ok_or_else(|| {
            ServiceError::new(ServiceErrorKind::Unavailable, "no metadata scripted")
        })))
    }

    fn proton_suggestion(
        &self,
        game_name: String,
        steam_client_path: crosshook_view_model::profile::editor::SteamClientPathInput,
    ) -> LocalFuture<Result<ProtonSuggestion, ServiceError>> {
        self.log.borrow_mut().suggestions.push((
            game_name,
            (!steam_client_path.configured_default.is_empty())
                .then_some(steam_client_path.configured_default),
        ));
        Box::pin(ready(self.script.hints.suggestion.clone().ok_or_else(
            || ServiceError::new(ServiceErrorKind::Unavailable, "no suggestion scripted"),
        )))
    }

    fn install_proton_version(&self, version: String) -> LocalFuture<Result<(), ServiceError>> {
        self.log.borrow_mut().installs.push(version);
        let outcome = self.script.hints.install.clone();
        if !self.install_gate.hold.get() {
            return Box::pin(ready(outcome));
        }
        let (reply, answer) = oneshot::channel();
        self.install_gate.pending.borrow_mut().push(reply);
        Box::pin(async move {
            answer.await.map_err(|_| cancelled())?;
            outcome
        })
    }

    fn art_host(&self) -> Option<ProfileEditorArtHost> {
        Some(self.art.clone())
    }

    /// Gamescope is available (no banner).
    fn capabilities(&self) -> LocalFuture<Result<Vec<CapabilityStatus>, ServiceError>> {
        let mut log = self.log.borrow_mut();
        log.capability_reads += 1;
        if log.capabilities_fail {
            return Box::pin(ready(Err(ServiceError::new(
                ServiceErrorKind::Internal,
                "readiness unavailable",
            ))));
        }
        Box::pin(ready(Ok(vec![CapabilityStatus {
            id: "gamescope".to_owned(),
            ..CapabilityStatus::default()
        }])))
    }
}

/// The art chooser: every request waits for the test's pick.
#[derive(Default)]
pub(super) struct ScriptedChooser(
    RefCell<
        Vec<(
            PickerSpec,
            oneshot::Sender<Result<Option<String>, ServiceError>>,
        )>,
    >,
);

impl FileChooser for ScriptedChooser {
    fn choose(&self, spec: PickerSpec) -> LocalFuture<Result<Option<String>, ServiceError>> {
        let (reply, answer) = oneshot::channel();
        self.0.borrow_mut().push((spec, reply));
        Box::pin(async move { answer.await.unwrap_or(Err(cancelled())) })
    }
}

impl ScriptedChooser {
    /// Every chooser request so far.
    pub(super) fn specs(&self) -> Vec<PickerSpec> {
        self.0.borrow().iter().map(|(spec, _)| *spec).collect()
    }

    /// Answers the oldest request with a picked host path.
    pub(super) fn pick(&self, path: &str) {
        let (_, reply) = self.0.borrow_mut().remove(0);
        let _ = reply.send(Ok(Some(path.to_owned())));
    }
}

/// One blocking pool for every pre-blur in the process; never shut down.
fn blocking_runtime() -> &'static tokio::runtime::Runtime {
    static RUNTIME: std::sync::OnceLock<tokio::runtime::Runtime> = std::sync::OnceLock::new();
    RUNTIME.get_or_init(|| tokio::runtime::Runtime::new().expect("blocking runtime"))
}

pub(super) struct Harness {
    pub(super) sim: Simulator,
    pub(super) window: AnyWindowHandle,
    pub(super) view: Entity<ProfileEditorView>,
    pub(super) log: Rc<RefCell<Log>>,
    pub(super) covers: Rc<ScriptedCovers>,
    pub(super) chooser: Rc<ScriptedChooser>,
    pub(super) install_gate: Rc<InstallGate>,
}

/// Opens the real editor over the scripted port on a Kit Root window.
pub(super) fn harness(cx: &mut TestAppContext, script: Script) -> Harness {
    // The pre-blur worker (tokio's blocking pool) wakes the foreground task
    // from its own thread, exactly as in production; the deterministic test
    // scheduler cannot model that, as in `tests/profile_editor.rs`.
    cx.executor().allow_parking();
    let log = Rc::new(RefCell::new(Log::default()));
    let covers = Rc::new(ScriptedCovers::default());
    let chooser = Rc::new(ScriptedChooser::default());
    let backdrop = BackdropCache::new(blocking_runtime().handle().clone());
    let art = ProfileEditorArtHost::new(covers.clone(), backdrop);
    let install_gate = Rc::new(InstallGate::default());
    let overlays = script.overlays;
    let port = FakePort {
        script,
        log: log.clone(),
        art,
        install_gate: install_gate.clone(),
    };
    let runner = ProfileEditorEffects::runner(port, chooser.clone());
    let (window, view) = cx.update(|cx| {
        initialize(cx);
        mount(runner, overlays, cx)
    });
    cx.update(|cx| cx.set_reduce_motion(true));
    // Tall enough for the whole Media section, whatever the text metrics.
    cx.simulate_window_resize(window, size(px(960.0), px(900.0)));
    let sim = Simulator::new(window);
    sim.render(cx);
    Harness {
        sim,
        window,
        view,
        log,
        covers,
        chooser,
        install_gate,
    }
}

/// The focus id of `field`'s main control.
pub(super) fn id(field: ProfileField) -> String {
    field_focus_id(field).as_str().to_owned()
}

/// A built selector as the `'static str` `debug_bounds` keys on (test
/// strings only; they leak for the length of the test process).
pub(super) fn leak(selector: String) -> &'static str {
    Box::leak(selector.into_boxed_str())
}

/// The focus id of `field`'s `action` button (`import`, `fetch`, `clear`).
pub(super) fn action_id(field: ProfileField, action: &str) -> String {
    format!("{}.{action}", field_focus_id(field).as_str())
}

/// Reports that `field` lost focus. A gpui test window is never active, so
/// Kit `on_blur` listeners cannot fire headlessly; this sends the intent the
/// editor's `on_blur` callback sends (`controls.rs`), which the typing
/// boundary is about. The callback wiring itself stays a manual check.
pub(super) fn blur(h: &Harness, cx: &mut TestAppContext, field: ProfileField) {
    h.view.update(cx, |view, cx| {
        view.send(ProfileEditorIntent::Blur(field), cx);
    });
    h.sim.render(cx);
}

/// Sends an ordinary autosave acknowledgement with the current draft. No
/// media value changed, so this must not refresh art while the user types.
pub(super) fn persist_current(h: &Harness, cx: &mut TestAppContext) {
    let (name, draft) = h.read(cx, |view| {
        (
            view.editor().saved_name().unwrap_or("Alpha").to_owned(),
            view.editor().draft().clone(),
        )
    });
    h.view.update(cx, |view, cx| {
        view.send(
            ProfileEditorIntent::Persisted {
                name: name.clone(),
                renamed_from: None,
                saved: Box::new(draft.clone()),
                loaded: Box::new(LoadedProfile {
                    name: Some(name),
                    base: ProfileBase::new_for_test(
                        crosshook_view_model::profile::editor::empty_profile(),
                    ),
                    draft,
                }),
            },
            cx,
        );
    });
    h.sim.render(cx);
}

/// Replaces `field`'s text by real keystrokes, leaving the input focused.
pub(super) fn replace_text(h: &Harness, cx: &mut TestAppContext, field: ProfileField, text: &str) {
    h.sim.click(cx, id(field));
    h.sim.tap_key(cx, "secondary-a");
    h.sim.tap_key(cx, "backspace");
    h.sim.type_text(cx, text);
}

impl Harness {
    pub(super) fn read<R>(
        &self,
        cx: &mut TestAppContext,
        f: impl FnOnce(&ProfileEditorView) -> R,
    ) -> R {
        self.view.read_with(cx, |view, _| f(view))
    }

    /// Runs queued work and redraws until `done` holds (10 s cap), waiting in
    /// real time between attempts for the blocking pre-blur worker.
    #[allow(clippy::disallowed_methods)] // test driver waits for a worker thread, never a UI thread
    pub(super) fn settle(
        &self,
        cx: &mut TestAppContext,
        mut done: impl FnMut(&mut TestAppContext) -> bool,
    ) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            cx.run_until_parked();
            self.sim.render(cx);
            if done(cx) {
                return;
            }
            assert!(Instant::now() < deadline, "editor did not settle");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Opens the scripted profile and waits for it to be ready and every
    /// hint answer to have landed.
    pub(super) fn open(&self, cx: &mut TestAppContext) {
        self.view.update(cx, |view, cx| {
            view.open(OpenTarget::Existing("Alpha".to_owned()), cx);
        });
        self.settle(cx, |cx| {
            self.read(cx, |view| {
                view.editor().load_state() == &LoadState::Ready
                    && matches!(view.editor().proton_installs(), ProtonInstalls::Loaded(..))
                    && !view.editor().hints_in_flight()
            })
        });
    }

    /// Selects `section` by clicking its tab.
    pub(super) fn select(&self, cx: &mut TestAppContext, section: EditorSection) {
        let index = EditorSection::ALL
            .iter()
            .position(|&s| s == section)
            .expect("section");
        self.sim
            .click(cx, format!("profile-editor.section.{index}"));
        self.read(cx, |view| assert_eq!(view.editor().section(), section));
    }

    /// Opens the profile on the Media tab with the backdrop and every preview decoded.
    pub(super) fn open_media(&self, cx: &mut TestAppContext) {
        self.open(cx);
        self.select(cx, EditorSection::Media);
        self.settle(cx, |cx| self.backdrop(cx) && self.previews(cx));
    }

    /// The window's device pixel scale.
    pub(super) fn scale(&self, cx: &mut TestAppContext) -> f32 {
        cx.update_window(self.window, |_, window, _| window.scale_factor())
            .expect("window")
    }

    /// What the preview of `field`'s slot shows.
    pub(super) fn preview(
        &self,
        cx: &mut TestAppContext,
        field: ProfileField,
        kind: ArtKind,
    ) -> Option<CoverState> {
        let scale = self.scale(cx);
        self.view
            .update(cx, |view, cx| view.preview_state(field, kind, scale, cx))
    }

    /// Every Media preview shows decoded art.
    pub(super) fn previews(&self, cx: &mut TestAppContext) -> bool {
        ArtKind::ALL.iter().all(|&kind| {
            matches!(
                self.preview(cx, kind.field(), kind),
                Some(CoverState::Ready(_))
            )
        })
    }

    /// The pre-blurred backdrop texture has arrived.
    pub(super) fn backdrop(&self, cx: &mut TestAppContext) -> bool {
        self.read(cx, |view| view.backdrop_image().is_some())
    }

    /// The dominant colour behind the tabs.
    pub(super) fn colour(&self, cx: &mut TestAppContext) -> Option<Rgb> {
        self.read(cx, ProfileEditorView::backdrop_colour)
    }

    /// The art slot `field` finished its operation and shows the outcome.
    pub(super) fn settled(&self, cx: &mut TestAppContext, field: ProfileField) -> bool {
        self.read(cx, |view| {
            view.editor().art_action(field).is_none() && view.editor().art_notice(field).is_some()
        })
    }

    /// Bounds of a debug-selector element in the last frame; `None` when it
    /// was not painted.
    pub(super) fn drawn(
        &self,
        cx: &mut TestAppContext,
        selector: &'static str,
    ) -> Option<Bounds<Pixels>> {
        self.sim.drawn(cx, selector)
    }

    /// The text the live region of `politeness` shows now.
    pub(super) fn announce(
        &self,
        cx: &mut TestAppContext,
        politeness: Politeness,
    ) -> Option<String> {
        self.view.read_with(cx, |view, cx| {
            view.announcer()
                .current(politeness, cx)
                .map(|message| message.text)
        })
    }

    /// Moves the pointer onto the centre of the observed control `id`
    /// (an ElementId the test-support layer sees).
    pub(super) fn hover(&self, cx: &mut TestAppContext, id: &'static str) {
        let center = self.sim.find(cx, id).bounds().center();
        VisualTestContext::from_window(self.window, cx).simulate_mouse_move(
            center,
            None,
            gpui::Modifiers::none(),
        );
        cx.run_until_parked();
    }

    /// Moves the fake executor clock by `by` and draws a frame, so a
    /// delayed overlay (the tooltip) can show.
    pub(super) fn advance(&self, cx: &mut TestAppContext, by: Duration) {
        cx.executor().advance_clock(by);
        cx.run_until_parked();
        self.sim.render(cx);
    }

    /// Makes the window active, as gpui requires before it reports focus
    /// (the Kit suggestion popup follows the input's focus).
    pub(super) fn activate(&self, cx: &mut TestAppContext) {
        cx.update_window(self.window, |_, window, _| window.activate_window())
            .expect("window");
        cx.run_until_parked();
    }
}

/// The root view an embedded editor sits in: it owns and draws the window's
/// overlays (the shell's wiring) and passes the handle down, the way
/// `ProfileWorkspaceView::new(.., Some(overlays))` does.
struct EmbeddedRoot {
    focus: FocusLayer,
    overlays: Overlays,
    editor: Entity<ProfileEditorView>,
    section_group: bool,
}

impl Render for EmbeddedRoot {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        let mut root = div().size_full();
        if self.section_group {
            let body = self.editor.update(cx, |editor, cx| {
                editor.build_sections(
                    &[
                        EditorSection::Identity,
                        EditorSection::Runtime,
                        EditorSection::Trainer,
                    ],
                    &[],
                    &mut self.focus,
                    window,
                    cx,
                )
            });
            root = root.child(body);
        } else {
            root = root.child(self.editor.clone());
        }
        if let Some(layer) = self.overlays.render(&mut self.focus, window, cx) {
            root = root.child(layer);
        }
        self.focus.install(
            self.overlays.install(root, cx),
            |root: &mut Self| &mut root.focus,
            cx,
        )
    }
}

/// Mounts the editor the way `host` says and returns the window and the
/// editor entity.
fn mount(
    runner: Rc<dyn ProfileEditorRuntime>,
    host: OverlaysHost,
    cx: &mut App,
) -> (AnyWindowHandle, Entity<ProfileEditorView>) {
    let editor = |window: &mut Window, cx: &mut App| {
        cx.new(|cx| {
            let mut view = ProfileEditorView::new(runner.clone(), window, cx);
            // The two ways a real host passes its overlay handle.
            match host {
                OverlaysHost::None => {}
                OverlaysHost::Standalone => view.host_overlays(Overlays::new(cx), window, cx),
                OverlaysHost::Embedded | OverlaysHost::SectionGroup => {
                    view.set_overlays(Overlays::new(cx));
                }
            }
            view
        })
    };
    match host {
        OverlaysHost::None | OverlaysHost::Standalone => {
            open_root(cx, editor).expect("test window")
        }
        OverlaysHost::Embedded | OverlaysHost::SectionGroup => {
            let slot = RefCell::new(None);
            let (window, _) = open_root(cx, |window, cx| {
                let editor = editor(window, cx);
                *slot.borrow_mut() = Some(editor.clone());
                let overlays = Overlays::new(cx);
                cx.new(|cx| {
                    overlays.attach(window, cx, |root: &mut EmbeddedRoot| &mut root.focus);
                    EmbeddedRoot {
                        focus: FocusLayer::new("root", cx),
                        overlays,
                        editor,
                        section_group: matches!(host, OverlaysHost::SectionGroup),
                    }
                })
            })
            .expect("test window");
            (window, slot.into_inner().expect("the editor entity"))
        }
    }
}

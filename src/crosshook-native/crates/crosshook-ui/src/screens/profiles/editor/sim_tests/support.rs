//! Support for the editor simulator tests: scripted fakes for the port, the
//! art chooser and the cover source, and the harness that drives the real
//! editor on a headless window.

use std::cell::RefCell;
use std::future::ready;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crosshook_view_model::profile::editor::{
    ArtKind, AutoPopulateResult, EditorContext, EditorSection, LoadState, LoadedProfile,
    OpenTarget, PickerSpec, ProfileField, ProtonInstallOption, ProtonInstalls, UmuPreference,
};
use crosshook_view_model::{ServiceError, ServiceErrorKind};
use crosshook_widgets::overlay::Politeness;
use gpui::{
    AnyWindowHandle, AppContext as _, Bounds, Entity, Pixels, RenderImage, TestAppContext,
    VisualTestContext,
};
use image::{Frame, Rgba, RgbaImage};
use tokio::sync::oneshot;

use crate::bridge::{
    FileChooser, LocalFuture, ProfileBase, ProfileEditorArtHost, ProfileEditorEffects,
    ProfileEditorIntent, ProfileEditorPort,
};
use crate::media::{ContentHash, Cover, CoverFailure, CoverKey, CoverSource, CoverState, Rgb};
use crate::screens::profiles::editor::{field_focus_id, ProfileEditorView};
use crate::testing::{initialize, open_root, Simulator};
use crate::theme::backdrop::BackdropCache;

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
}

/// What one test scripts: the loaded context and profile, and the cached
/// art per kind (`ArtKind::ALL` order), which is what `fetch_art` answers.
pub(super) struct Script {
    context: EditorContext,
    profile: ProfileEditorTestProfile,
    cached: [Option<String>; 3],
}

impl Script {
    pub(super) fn new(profile: ProfileEditorTestProfile) -> Self {
        Self {
            context: EditorContext {
                default_steam_client_install_path: "/steam".to_owned(),
                trainer_types: Vec::new(),
                trainer_types_error: None,
                global_umu_preference: UmuPreference::Auto,
                offline_mode: false,
                has_steamgriddb_api_key: true,
            },
            profile,
            cached: [Some("/cache/cover.png".to_owned()), None, None],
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
        _: Option<String>,
    ) -> LocalFuture<Result<Vec<ProtonInstallOption>, ServiceError>> {
        Box::pin(ready(Ok(Vec::new())))
    }

    fn auto_populate(
        &self,
        _: String,
        _: String,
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
        _: ProfileEditorTestProfile,
    ) -> LocalFuture<Result<(), ServiceError>> {
        self.log.borrow_mut().saves += 1;
        Box::pin(ready(Ok(())))
    }

    fn art_host(&self) -> Option<ProfileEditorArtHost> {
        Some(self.art.clone())
    }
}

/// Every load answers at once with a solid cover whose dominant colour and
/// content hash derive from the request, so a rebuilt backdrop is observable.
#[derive(Default)]
pub(super) struct ScriptedCovers(RefCell<Vec<CoverKey>>);

impl CoverSource for ScriptedCovers {
    fn load(&self, key: CoverKey) -> LocalFuture<Result<Cover, CoverFailure>> {
        self.0.borrow_mut().push(key.clone());
        let c = if key.custom_path.is_some() {
            CUSTOM
        } else {
            AUTO
        };
        let (w, h) = (key.size.width(), key.size.height());
        // gpui textures are BGRA, as the decoder writes them.
        let image = RenderImage::new([Frame::new(RgbaImage::from_pixel(
            w,
            h,
            Rgba([c.b, c.g, c.r, 255]),
        ))]);
        let cover = Cover {
            image: Arc::new(image),
            colour: Some(c),
            hash: ContentHash::of(format!("{key:?}").as_bytes()),
            bytes: key.size.bytes(),
        };
        Box::pin(ready(Ok(cover)))
    }
}

impl ScriptedCovers {
    /// Every load requested so far, in order.
    pub(super) fn loads(&self) -> Vec<CoverKey> {
        self.0.borrow().clone()
    }

    /// Forgets the log, so a phase counts only its own loads.
    pub(super) fn reset(&self) {
        self.0.borrow_mut().clear();
    }
}

/// Sorted identities of `keys`, for multiset comparisons.
pub(super) fn keyed(keys: &[CoverKey]) -> Vec<String> {
    let mut keys: Vec<_> = keys.iter().map(|key| format!("{key:?}")).collect();
    keys.sort();
    keys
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
    let port = FakePort {
        script,
        log: log.clone(),
        art,
    };
    let runner = ProfileEditorEffects::runner(port, chooser.clone());
    let (window, view) = cx
        .update(|cx| {
            initialize(cx);
            open_root(cx, |window, cx| {
                cx.new(|cx| ProfileEditorView::new(runner, window, cx))
            })
        })
        .expect("test window");
    cx.update(|cx| cx.set_reduce_motion(true));
    let sim = Simulator::new(window);
    sim.render(cx);
    Harness {
        sim,
        window,
        view,
        log,
        covers,
        chooser,
    }
}

/// The focus id of `field`'s main control.
pub(super) fn id(field: ProfileField) -> String {
    field_focus_id(field).as_str().to_owned()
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

    /// Opens the scripted profile and waits for it to be ready.
    pub(super) fn open(&self, cx: &mut TestAppContext) {
        self.view.update(cx, |view, cx| {
            view.open(OpenTarget::Existing("Alpha".to_owned()), cx);
        });
        self.settle(cx, |cx| {
            self.read(cx, |view| {
                view.editor().load_state() == &LoadState::Ready
                    && matches!(view.editor().proton_installs(), ProtonInstalls::Loaded(..))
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
        VisualTestContext::from_window(self.window, cx).debug_bounds(selector)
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
}

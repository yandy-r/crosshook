//! Fakes and the harness for the wizard's screen tests: the real wizard and the real editor on
//! a headless window, over a scripted onboarding port, a scripted editor port, a memory
//! clipboard and a recording link opener and announcer.

use std::cell::{Cell, RefCell};
use std::future::ready;
use std::rc::Rc;

use crosshook_view_model::launch::options::BundledPreset;
use crosshook_view_model::launch::{preview::CsvCoverage, LaunchMethod};
use crosshook_view_model::onboarding::OnboardingStage;
use crosshook_view_model::onboarding::{
    duplicate_name_message, DeckCaveats, HostToolRow, ProfileCreateSeed, ReadinessCheck,
    ReadinessSnapshot, UmuGuidance,
};
use crosshook_view_model::profile::editor::{
    empty_profile, ArtKind, AutoPopulateResult, EditorContext, EditorEffect, ProfileField,
    ProtonInstallOption, ProtonMatchStatus, ProtonSuggestion, SteamMetadataLookupResult,
    SteamMetadataLookupState, UmuPreference,
};
use crosshook_view_model::{ServiceError, ServiceErrorKind};
use crosshook_widgets::focus::{FocusId, FocusLayer};
use crosshook_widgets::overlay::{Announcer, Overlays, Politeness};
use gpui::{
    div, App, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render,
    Styled as _, TestAppContext, VisualTestContext, Window,
};
use tokio::sync::oneshot;

use super::super::{OnboardingHost, OnboardingWizardView};
use crate::bridge::{
    EffectRunner, LocalFuture, OnboardingEffects, OnboardingPort, ProfileEditorEffects,
    ProfileEditorIntent, ProfileEditorModel, ProfileEditorPort, ProfileEditorRuntime,
    UnavailableChooser,
};
use crate::platform::clipboard::MemoryClipboard;
use crate::platform::links::{ExternalLinks, LinkOpenError};
use crate::testing::{open_at, Simulator};
use crosshook_view_model::onboarding::OnboardingWizard;

/// The viewport: tall enough for the Review stage's rows.
const VIEWPORT: (f32, f32) = (960.0, 900.0);

type Probe = Result<ReadinessSnapshot, ServiceError>;

/// The onboarding port: the cached snapshot, a probe the test answers (or one answered at
/// once), and `dismiss_onboarding` counted.
#[derive(Default)]
pub(super) struct PortFake {
    pub cached: RefCell<Option<ReadinessSnapshot>>,
    /// Answers the next probe at once; otherwise it is held until [`Self::answer`].
    pub immediate: RefCell<Option<Probe>>,
    held: RefCell<Vec<oneshot::Sender<Probe>>>,
    pub probes: Cell<usize>,
    pub dismisses: Cell<usize>,
    /// Holds the next `dismiss_onboarding` until [`Self::release_dismiss`].
    pub hold_dismiss: Cell<bool>,
    held_dismiss: RefCell<Vec<oneshot::Sender<()>>>,
    /// The bundled catalog the Review stage's picker lists.
    pub bundled: RefCell<Vec<BundledPreset>>,
}

impl PortFake {
    /// Answers the oldest held probe.
    pub(super) fn answer(&self, result: Probe) {
        let sender = self.held.borrow_mut().remove(0);
        sender.send(result).expect("the probe is still awaited");
    }

    pub(super) fn held(&self) -> usize {
        self.held.borrow().len()
    }

    /// Lets the held dismissal finish.
    pub(super) fn release_dismiss(&self) {
        let sender = self.held_dismiss.borrow_mut().remove(0);
        sender.send(()).expect("the dismissal is still awaited");
    }
}

pub(super) struct Port(pub Rc<PortFake>);

impl OnboardingPort for Port {
    fn cached_snapshot(&self) -> LocalFuture<Result<Option<ReadinessSnapshot>, ServiceError>> {
        let cached = self.0.cached.borrow().clone();
        Box::pin(ready(Ok(cached)))
    }

    fn check_readiness(&self) -> LocalFuture<Result<ReadinessSnapshot, ServiceError>> {
        self.0.probes.set(self.0.probes.get() + 1);
        if let Some(result) = self.0.immediate.borrow_mut().take() {
            return Box::pin(ready(result));
        }
        let (sender, receiver) = oneshot::channel();
        self.0.held.borrow_mut().push(sender);
        Box::pin(async move {
            receiver
                .await
                .unwrap_or_else(|_| Err(ServiceError::new(ServiceErrorKind::Cancelled, "dropped")))
        })
    }

    fn dismiss_onboarding(&self) -> LocalFuture<Result<(), ServiceError>> {
        self.0.dismisses.set(self.0.dismisses.get() + 1);
        if !self.0.hold_dismiss.replace(false) {
            return Box::pin(ready(Ok(())));
        }
        let (sender, receiver) = oneshot::channel();
        self.0.held_dismiss.borrow_mut().push(sender);
        Box::pin(async move {
            receiver.await.ok();
            Ok(())
        })
    }

    fn bundled_presets(&self) -> LocalFuture<Result<Vec<BundledPreset>, ServiceError>> {
        Box::pin(ready(Ok(self.0.bundled.borrow().clone())))
    }
}

/// The editor's port: a blank new profile, the saves it was asked for, and a scripted save
/// failure and new-profile failure. Like the store, a successful save adds the name to `names`
/// (what the next context load lists).
#[derive(Default)]
pub(super) struct EditorFake {
    pub names: RefCell<Vec<String>>,
    pub saves: RefCell<Vec<String>>,
    pub fail_save: RefCell<Option<ServiceError>>,
    /// Holds the next save until [`Self::release_save`].
    pub hold_save: Cell<bool>,
    held_saves: RefCell<Vec<oneshot::Sender<()>>>,
    /// How many times the editor loaded its context.
    pub context_loads: Cell<usize>,
    /// Fails the editor's open of the new profile (the production runner builds it in memory
    /// and cannot fail, so the test runner injects the failure).
    pub fail_create: RefCell<Option<ServiceError>>,
    /// Every profile a save was asked to write, in order (failed ones included).
    pub saved_profiles: RefCell<Vec<crate::bridge::ProfileEditorTestProfile>>,
}

/// The editor's runner, failing the new-profile load while [`EditorFake::fail_create`] is set.
struct CreateGate {
    inner: Rc<dyn ProfileEditorRuntime>,
    fake: Rc<EditorFake>,
}

impl EffectRunner<ProfileEditorModel> for CreateGate {
    fn run(
        &self,
        effect: <ProfileEditorModel as crosshook_view_model::ViewModel>::Effect,
    ) -> LocalFuture<Option<ProfileEditorIntent>> {
        if let EditorEffect::CreateProfile { request } = &effect {
            if let Some(error) = self.fake.fail_create.borrow().clone() {
                let answer = ProfileEditorIntent::Loaded {
                    request: *request,
                    result: Err(error),
                };
                return Box::pin(ready(Some(answer)));
            }
        }
        self.inner.run(effect)
    }
}

impl ProfileEditorRuntime for CreateGate {
    fn art_host(&self) -> Option<crate::bridge::ProfileEditorArtHost> {
        self.inner.art_host()
    }
}

impl EditorFake {
    /// Lets the held save finish.
    pub(super) fn release_save(&self) {
        let sender = self.held_saves.borrow_mut().remove(0);
        sender.send(()).expect("the save is still awaited");
    }
}

pub(super) struct EditorPort(pub Rc<EditorFake>);

fn unused() -> ServiceError {
    ServiceError::new(ServiceErrorKind::Internal, "not used by the wizard tests")
}

impl ProfileEditorPort for EditorPort {
    fn load_context(&self) -> LocalFuture<Result<EditorContext, ServiceError>> {
        self.0.context_loads.set(self.0.context_loads.get() + 1);
        let names = self.0.names.borrow().clone();
        Box::pin(ready(Ok(EditorContext {
            configured_steam_client_install_path: String::new(),
            discovered_steam_client_path: String::new(),
            has_writable_proton_install_root: false,
            trainer_types: Vec::new(),
            trainer_types_error: None,
            global_umu_preference: UmuPreference::Auto,
            offline_mode: false,
            has_steamgriddb_api_key: true,
            profile_names: names,
        })))
    }

    fn load_profile(
        &self,
        _: String,
    ) -> LocalFuture<Result<crate::bridge::ProfileEditorTestProfile, ServiceError>> {
        Box::pin(ready(Ok(empty_profile())))
    }

    fn list_proton_installs(
        &self,
        _: crosshook_view_model::profile::editor::SteamClientPathInput,
    ) -> LocalFuture<Result<Vec<ProtonInstallOption>, ServiceError>> {
        Box::pin(ready(Ok(Vec::new())))
    }

    fn auto_populate(
        &self,
        _: String,
        _: crosshook_view_model::profile::editor::SteamClientPathInput,
    ) -> LocalFuture<Result<AutoPopulateResult, ServiceError>> {
        Box::pin(ready(Err(unused())))
    }

    fn import_art(&self, _: String, _: ArtKind) -> LocalFuture<Result<String, ServiceError>> {
        Box::pin(ready(Err(unused())))
    }

    fn fetch_art(
        &self,
        _: String,
        _: ArtKind,
    ) -> LocalFuture<Result<Option<String>, ServiceError>> {
        Box::pin(ready(Ok(None)))
    }

    fn save(
        &self,
        name: String,
        profile: crate::bridge::ProfileEditorTestProfile,
    ) -> LocalFuture<Result<(), ServiceError>> {
        self.0.saved_profiles.borrow_mut().push(profile);
        let failure = self.0.fail_save.borrow().clone();
        if failure.is_none() {
            self.0.saves.borrow_mut().push(name.clone());
            self.0.names.borrow_mut().push(name);
        }
        if failure.is_some() || !self.0.hold_save.replace(false) {
            return Box::pin(ready(failure.map_or(Ok(()), Err)));
        }
        let (sender, receiver) = oneshot::channel();
        self.0.held_saves.borrow_mut().push(sender);
        Box::pin(async move {
            receiver.await.ok();
            Ok(())
        })
    }

    /// Refuses a name the store already has, as the production port does.
    fn create(
        &self,
        name: String,
        profile: crate::bridge::ProfileEditorTestProfile,
    ) -> LocalFuture<Result<(), ServiceError>> {
        if self.0.names.borrow().contains(&name) {
            return Box::pin(ready(Err(ServiceError::validation(
                "profile",
                duplicate_name_message(&name),
            ))));
        }
        self.save(name, profile)
    }

    fn check_umu_coverage(&self, _: String) -> LocalFuture<Result<CsvCoverage, ServiceError>> {
        Box::pin(ready(Ok(CsvCoverage::Found)))
    }

    fn fetch_game_metadata(
        &self,
        _: String,
    ) -> LocalFuture<Result<SteamMetadataLookupResult, ServiceError>> {
        Box::pin(ready(Ok(SteamMetadataLookupResult {
            state: SteamMetadataLookupState::Unavailable,
            ..Default::default()
        })))
    }

    fn proton_suggestion(
        &self,
        _: String,
        _: crosshook_view_model::profile::editor::SteamClientPathInput,
    ) -> LocalFuture<Result<ProtonSuggestion, ServiceError>> {
        Box::pin(ready(Ok(ProtonSuggestion {
            status: ProtonMatchStatus::Unknown,
            ..Default::default()
        })))
    }

    fn install_proton_version(&self, _: String) -> LocalFuture<Result<(), ServiceError>> {
        Box::pin(ready(Err(unused())))
    }
}

/// Records every link the wizard asks to open.
#[derive(Default)]
pub(super) struct LinksFake(pub RefCell<Vec<String>>);

impl ExternalLinks for LinksFake {
    fn open(&self, url: String, _: &mut App) -> LocalFuture<Result<(), LinkOpenError>> {
        self.0.borrow_mut().push(url);
        Box::pin(ready(Ok(())))
    }
}

/// Records toast announcements, which is how a test sees a toast.
struct Said(Rc<RefCell<Vec<String>>>);

impl Announcer for Said {
    fn announce(&self, message: &str, _: Politeness, _: &mut App) {
        self.0.borrow_mut().push(message.to_owned());
    }
}

/// The root view: the overlay host and focus layer the modal draws in.
pub(super) struct Harness {
    pub overlays: Overlays,
    pub focus: FocusLayer,
    pub wizard: Entity<OnboardingWizardView>,
}

impl Render for Harness {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        let layers = self.overlays.render(&mut self.focus, window, cx);
        let root = div().size_full().children(layers);
        let root = self.focus.install(root, |h: &mut Self| &mut h.focus, cx);
        self.overlays.install(root, cx)
    }
}

/// Everything a test drives and observes.
pub(super) struct Rig {
    pub sim: Simulator,
    pub host: Entity<Harness>,
    pub port: Rc<PortFake>,
    pub editor: Rc<EditorFake>,
    pub clipboard: Rc<MemoryClipboard>,
    pub links: Rc<LinksFake>,
    pub closed: Rc<RefCell<Vec<Option<String>>>>,
    pub said: Rc<RefCell<Vec<String>>>,
}

/// A rig on a window that has not opened the wizard yet. `scripted` runs before anything is
/// built, so a test sets the cache, the probe and the names first.
pub(super) fn rig(
    cx: &mut TestAppContext,
    steam_deck: bool,
    scripted: impl FnOnce(&PortFake, &EditorFake),
) -> Rig {
    rig_with(cx, steam_deck, None, scripted)
}

/// A rig whose wizard shares a nag board over the scripted nag port `nags` (YAN-2814).
pub(super) fn rig_with_nags(
    cx: &mut TestAppContext,
    nags: Rc<RefCell<crate::screens::nag_board::fake::Script>>,
    scripted: impl FnOnce(&PortFake, &EditorFake),
) -> Rig {
    rig_with(cx, false, Some(nags), scripted)
}

fn rig_with(
    cx: &mut TestAppContext,
    steam_deck: bool,
    nags: Option<Rc<RefCell<crate::screens::nag_board::fake::Script>>>,
    scripted: impl FnOnce(&PortFake, &EditorFake),
) -> Rig {
    let port = Rc::new(PortFake::default());
    let editor = Rc::new(EditorFake::default());
    scripted(&port, &editor);
    let clipboard = Rc::new(MemoryClipboard::default());
    let links = Rc::new(LinksFake::default());
    let said = Rc::new(RefCell::new(Vec::new()));
    let host = OnboardingHost {
        runner: Rc::new(OnboardingEffects::new(Port(port.clone()))),
        editor_runner: Rc::new(CreateGate {
            inner: ProfileEditorEffects::creating_runner(
                EditorPort(editor.clone()),
                Rc::new(UnavailableChooser),
            ),
            fake: editor.clone(),
        }),
        clipboard: clipboard.clone(),
        links: links.clone(),
        steam_deck,
        first_run: None,
    };
    let announcements = said.clone();
    // The editor's Selects take Up and Down from these bindings (the app binds them for its
    // own windows; each test app starts without them).
    cx.update(crosshook_widgets::form::bind_keys);
    let (sim, harness) = open_at(cx, VIEWPORT, move |window, cx| {
        cx.new(|cx| {
            let overlays = Overlays::new(cx).with_announcer(Said(announcements), cx);
            overlays.attach(window, cx, |h: &mut Harness| &mut h.focus);
            let board = nags.map(|script| {
                let host = crate::screens::nag_board::NagBoardHost {
                    port: Rc::new(crate::screens::nag_board::fake::FakePort(script)),
                    events: None,
                    links: None,
                };
                let overlays = overlays.clone();
                cx.new(|cx| crate::screens::nag_board::NagBoard::new(host, overlays, cx))
            });
            let wizard = cx.new(|cx| {
                let wizard = OnboardingWizardView::new(host, window, cx);
                match board {
                    Some(board) => wizard.with_nags(board, cx),
                    None => wizard,
                }
            });
            Harness {
                overlays,
                focus: FocusLayer::new("onboarding-test", cx),
                wizard,
            }
        })
    })
    .expect("the test window opens");
    Rig {
        sim,
        host: harness,
        port,
        editor,
        clipboard,
        links,
        closed: Rc::default(),
        said,
    }
}

impl Rig {
    /// Opens the wizard (seeded when `seed` is given) and settles.
    pub(super) fn open(&self, cx: &mut TestAppContext, seed: Option<ProfileCreateSeed>) {
        assert!(self.try_open(cx, seed), "the wizard opens");
    }

    /// Asks the wizard to open and settles; whether it did.
    pub(super) fn try_open(
        &self,
        cx: &mut TestAppContext,
        seed: Option<ProfileCreateSeed>,
    ) -> bool {
        let closed = self.closed.clone();
        let opened = self.window(cx, |h, window, cx| {
            let overlays = h.overlays.clone();
            h.wizard.update(cx, |wizard, wcx| {
                wizard.open(
                    &overlays,
                    seed,
                    move |created, _, _| closed.borrow_mut().push(created),
                    window,
                    wcx,
                )
            })
        });
        self.sim.render(cx);
        opened
    }

    /// Runs `f` on the harness with its window.
    pub(super) fn window<R>(
        &self,
        cx: &mut TestAppContext,
        f: impl FnOnce(&mut Harness, &mut Window, &mut Context<Harness>) -> R,
    ) -> R {
        let mut visual = VisualTestContext::from_window(self.sim.window(), cx);
        self.host.update_in(&mut visual, f)
    }

    pub(super) fn wizard(&self, cx: &TestAppContext) -> Entity<OnboardingWizardView> {
        self.host.read_with(cx, |h, _| h.wizard.clone())
    }

    /// Reads the wizard view.
    pub(super) fn read<R>(
        &self,
        cx: &TestAppContext,
        f: impl FnOnce(&OnboardingWizardView, &App) -> R,
    ) -> R {
        let wizard = self.wizard(cx);
        cx.read(|app| f(wizard.read(app), app))
    }

    pub(super) fn vm<R>(&self, cx: &TestAppContext, f: impl FnOnce(&OnboardingWizard) -> R) -> R {
        self.read(cx, |wizard, _| f(&wizard.vm))
    }

    /// The focus id of the modal's control `suffix`.
    pub(super) fn id(&self, cx: &TestAppContext, suffix: &str) -> FocusId {
        let modal = self
            .read(cx, |wizard, _| wizard.modal)
            .expect("the wizard is open");
        FocusId::new(format!("overlay.{}.{suffix}", modal.get()))
    }

    /// Whether `id` is drawn and can take focus now (this focuses it).
    pub(super) fn focus(&self, cx: &mut TestAppContext, id: &FocusId) -> bool {
        self.window(cx, |h, window, cx| h.focus.focus(id, window, cx))
    }

    pub(super) fn focused(&self, cx: &TestAppContext) -> Option<String> {
        self.host.read_with(cx, |h, _| {
            h.focus.zones().focused().map(|id| id.as_str().to_owned())
        })
    }

    /// Focuses the modal's control `suffix` and activates it with Enter.
    pub(super) fn press(&self, cx: &mut TestAppContext, suffix: &str) {
        let id = self.id(cx, suffix);
        assert!(self.focus(cx, &id), "{suffix} can take focus");
        self.sim.tap_key(cx, "enter");
    }

    /// Whether the debug selector was drawn in the last frame.
    pub(super) fn drawn(&self, cx: &mut TestAppContext, selector: &'static str) -> bool {
        self.sim.drawn(cx, selector).is_some()
    }

    /// Sends the editor `intent`, as a user's edit would.
    pub(super) fn edit(&self, cx: &mut TestAppContext, intent: ProfileEditorIntent) {
        let editor = self.read(cx, |wizard, _| wizard.editor.clone());
        editor.update(cx, |editor, cx| editor.send(intent, cx));
        self.sim.render(cx);
    }

    pub(super) fn fill(&self, cx: &mut TestAppContext, field: ProfileField, value: &str) {
        self.edit(
            cx,
            ProfileEditorIntent::SetText {
                field,
                value: value.to_owned(),
            },
        );
    }

    /// The editor's draft text of `field`.
    pub(super) fn text(&self, cx: &TestAppContext, field: ProfileField) -> String {
        self.read(cx, |wizard, app| {
            let draft = wizard.model(app).draft();
            draft.text(field).unwrap_or_default().to_owned()
        })
    }

    pub(super) fn depth(&self, cx: &TestAppContext) -> usize {
        self.host.read_with(cx, |h, app| h.overlays.depth(app))
    }

    /// Fills a native profile completely.
    pub(super) fn fill_native(&self, cx: &mut TestAppContext) {
        self.edit(
            cx,
            ProfileEditorIntent::SetLaunchMethod(
                crosshook_view_model::launch::LaunchMethod::Native,
            ),
        );
        self.fill(cx, ProfileField::ProfileName, "My Game");
        self.fill(cx, ProfileField::GameName, "My Game");
        self.fill(cx, ProfileField::ExecutablePath, "/games/my-game/game.sh");
    }

    /// Presses Next until the review stage shows.
    pub(super) fn to_review(&self, cx: &mut TestAppContext) {
        for _ in 0..4 {
            if !self.vm(cx, |vm| vm.stage().has_next()) {
                break;
            }
            self.press(cx, "next");
        }
    }
}

/// A snapshot with one failing check, for the review rows.
pub(super) fn snapshot(label: &str) -> ReadinessSnapshot {
    ReadinessSnapshot {
        checks: vec![ReadinessCheck {
            field: "umu".to_owned(),
            path: String::new(),
            message: "umu-launcher is not installed".to_owned(),
            severity: crosshook_view_model::onboarding::CheckSeverity::Warning,
            remediation: None,
        }],
        critical_failures: 0,
        warnings: 1,
        checked_at: Some(label.to_owned()),
        ..ReadinessSnapshot::default()
    }
}

/// A missing required tool with an install command and docs.
pub(super) fn tool(command: &str) -> HostToolRow {
    HostToolRow {
        tool_id: "gamescope".to_owned(),
        display_name: "Gamescope".to_owned(),
        category: "performance".to_owned(),
        is_available: false,
        is_required: true,
        install_distro_family: Some("Arch".to_owned()),
        install_command: Some(command.to_owned()),
        alternatives: None,
        docs_url: Some("https://github.com/ValveSoftware/gamescope".to_owned()),
    }
}

/// A snapshot with umu install guidance and Steam Deck caveats.
pub(super) fn snapshot_with_guidance(command: Option<&str>, items: usize) -> ReadinessSnapshot {
    ReadinessSnapshot {
        umu_guidance: Some(UmuGuidance {
            install_command: command.map(str::to_owned),
            docs_url: Some("https://github.com/Open-Wine-Components/umu-launcher".to_owned()),
            description: "Install umu-launcher for better Proton bootstrapping.".to_owned(),
        }),
        deck_caveats: Some(DeckCaveats {
            description: "Known gaming-mode issues:".to_owned(),
            items: (0..items).map(|n| format!("Caveat {n}")).collect(),
            docs_url: Some("https://github.com/ValveSoftware/gamescope/issues".to_owned()),
        }),
        checked_at: Some("10:00".to_owned()),
        ..ReadinessSnapshot::default()
    }
}

/// A snapshot with one tool.
pub(super) fn snapshot_with_tool(command: &str) -> ReadinessSnapshot {
    ReadinessSnapshot {
        tools: vec![tool(command)],
        detected_distro_family: "Arch".to_owned(),
        checked_at: Some("10:00".to_owned()),
        ..ReadinessSnapshot::default()
    }
}

/// Switches the draft to the native runner.
pub(super) fn native(rig: &Rig, cx: &mut TestAppContext) {
    rig.edit(
        cx,
        ProfileEditorIntent::SetLaunchMethod(LaunchMethod::Native),
    );
}

pub(super) fn stage(rig: &Rig, cx: &TestAppContext) -> OnboardingStage {
    rig.vm(cx, OnboardingWizard::stage)
}

pub(super) fn failure(message: &str) -> ServiceError {
    ServiceError::new(ServiceErrorKind::Io, message)
}

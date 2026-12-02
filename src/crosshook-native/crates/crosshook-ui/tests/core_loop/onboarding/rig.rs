//! The rig: the production shell over a fixture app, with the wizard's first-run read counted
//! and gateable, and helpers that walk the wizard like a user.

use std::cell::{Cell, RefCell};
use std::future::{poll_fn, ready};
use std::rc::Rc;
use std::task::{Poll, Waker};
use std::time::{Duration, Instant};

use crosshook_ui::bridge::{
    onboarding_host, AppOnboarding, EffectRunner, LocalFuture, OnboardingEffects,
};
use crosshook_ui::shell::{Route, Shell, StartupNotice};
use crosshook_ui::testing::{
    fixture_app, fixture_session, fixture_shell_host, isolated_editor_runner, open_at, FixtureApp,
    Simulator,
};
use crosshook_view_model::onboarding::{OnboardingEffect, OnboardingIntent, OnboardingWizard};
use crosshook_view_model::profile::editor::ProfileField;
use crosshook_widgets::focus::{A11y, Role};
use crosshook_widgets::overlay::{DialogRole, ModalSpec};
use gpui::{
    div, AppContext as _, ElementId, Entity, IntoElement as _, ParentElement as _, TestAppContext,
};

pub(super) const VIEWPORT: (f32, f32) = (1280., 800.);
pub(super) const PROFILES: [&str; 2] = ["bench-game-0000", "bench-game-0001"];

/// The wizard's service effects over the fixture app, except the readiness probe: it never
/// answers (the host's tools are not under test), and the cache is empty.
struct Quiet(OnboardingEffects<AppOnboarding>);

impl EffectRunner<OnboardingWizard> for Quiet {
    fn run(&self, effect: OnboardingEffect) -> LocalFuture<Option<OnboardingIntent>> {
        match effect {
            OnboardingEffect::LoadCachedSnapshot { request } => {
                Box::pin(ready(Some(OnboardingIntent::CachedLoaded {
                    request,
                    result: Ok(None),
                })))
            }
            OnboardingEffect::CheckReadiness { .. } => Box::pin(ready(None)),
            effect => self.0.run(effect),
        }
    }
}

/// Holds the first-run answer until the test releases it.
#[derive(Default)]
pub(super) struct Gate {
    open: Cell<bool>,
    waker: RefCell<Option<Waker>>,
}

impl Gate {
    pub(super) fn release(&self) {
        self.open.set(true);
        if let Some(waker) = self.waker.take() {
            waker.wake();
        }
    }
}

pub(super) struct Rig {
    pub(super) fixture: FixtureApp,
    pub(super) sim: Simulator,
    pub(super) shell: Entity<Shell>,
    /// How many times the shell asked whether setup is due.
    pub(super) reads: Rc<Cell<u32>>,
    /// How many of those answers arrived.
    pub(super) answered: Rc<Cell<u32>>,
}

pub(super) struct Options {
    /// Hold the first-run answer behind this gate.
    pub(super) gate: Option<Rc<Gate>>,
    /// Leave the first-run read out (Add game and Settings entries only).
    pub(super) no_first_run: bool,
    /// The window size, in logical pixels.
    pub(super) viewport: (f32, f32),
    /// Answer the read with this instead of the startup report (the host answers `false` when
    /// the report cannot be read).
    pub(super) answer: Option<bool>,
}

pub(super) const DEFAULT: Options = Options {
    gate: None,
    no_first_run: false,
    viewport: VIEWPORT,
    answer: None,
};

pub(super) fn open(
    cx: &mut TestAppContext,
    options: Options,
    prepare: impl FnOnce(&FixtureApp),
) -> Rig {
    cx.executor().allow_parking();
    let fixture = fixture_app().unwrap();
    prepare(&fixture);
    let session = fixture_session(&fixture);
    let mut host = fixture_shell_host(&session, None);
    let (reads, answered) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
    let (counted, done) = (reads.clone(), answered.clone());
    let (sim, shell) = open_at(cx, options.viewport, |window, cx| {
        let mut onboarding = onboarding_host(&session, cx);
        onboarding.runner = Rc::new(Quiet(OnboardingEffects::new(AppOnboarding::for_fixture(
            &fixture,
        ))));
        onboarding.editor_runner = isolated_editor_runner(&fixture);
        let real = onboarding
            .first_run
            .take()
            .expect("a production host reads");
        if !options.no_first_run {
            onboarding.first_run = Some(Rc::new(move || {
                counted.set(counted.get() + 1);
                let (answer, done, gate) = (real(), done.clone(), options.gate.clone());
                let forced = options.answer;
                Box::pin(async move {
                    if let Some(gate) = gate {
                        poll_fn(|task| {
                            if gate.open.get() {
                                return Poll::Ready(());
                            }
                            *gate.waker.borrow_mut() = Some(task.waker().clone());
                            Poll::Pending
                        })
                        .await;
                    }
                    let due = answer.await;
                    let due = forced.unwrap_or(due);
                    done.set(done.get() + 1);
                    due
                })
            }));
        }
        host.onboarding = Some(onboarding);
        cx.new(|cx| Shell::new(host, window, cx))
    })
    .unwrap();
    Rig {
        fixture,
        sim,
        shell,
        reads,
        answered,
    }
}

/// A fresh install: no profile written yet.
pub(super) fn no_profiles(fixture: &FixtureApp) {
    for name in PROFILES {
        fixture.app().stores().profiles.delete(name).unwrap();
    }
}

impl Rig {
    /// Runs foreground and app-runtime work until `done` holds (10 s cap).
    pub(super) fn settle(
        &self,
        cx: &mut TestAppContext,
        what: &str,
        done: impl Fn(&Self, &mut TestAppContext) -> bool,
    ) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            cx.run_until_parked();
            self.sim.render(cx);
            if done(self, cx) {
                return;
            }
            assert!(Instant::now() < deadline, "never settled: {what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Runs a few more frames, so anything that would still happen has.
    pub(super) fn idle(&self, cx: &mut TestAppContext) {
        for _ in 0..20 {
            cx.run_until_parked();
            self.sim.render(cx);
            cx.executor().advance_clock(Duration::from_millis(50));
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    pub(super) fn wizard_open(&self, cx: &mut TestAppContext) -> bool {
        self.shell.read_with(cx, |shell, cx| {
            shell
                .onboarding()
                .is_some_and(|wizard| wizard.read(cx).is_open())
        })
    }

    pub(super) fn route(&self, cx: &mut TestAppContext) -> Route {
        self.shell.read_with(cx, |shell, _| shell.route())
    }

    pub(super) fn depth(&self, cx: &mut TestAppContext) -> usize {
        self.shell
            .read_with(cx, |shell, cx| shell.overlays().depth(cx))
    }

    pub(super) fn completed(&self) -> bool {
        self.fixture
            .app()
            .stores()
            .settings
            .load()
            .unwrap()
            .onboarding_completed
    }

    pub(super) fn profiles(&self) -> Vec<String> {
        self.fixture.app().stores().profiles.list().unwrap()
    }

    pub(super) fn selected(&self, cx: &mut TestAppContext) -> Option<String> {
        self.shell.read_with(cx, |shell, cx| {
            shell.library().and_then(|library| {
                library
                    .read(cx)
                    .view_model()
                    .selected_name()
                    .map(str::to_owned)
            })
        })
    }

    pub(super) fn visible(&self, cx: &mut TestAppContext) -> Vec<String> {
        self.shell.read_with(cx, |shell, cx| {
            shell.library().map_or_else(Vec::new, |library| {
                library
                    .read(cx)
                    .view_model()
                    .visible_names()
                    .map(str::to_owned)
                    .collect()
            })
        })
    }

    /// The drawn widget with the accessible name `label`, if any.
    pub(super) fn widget(&self, cx: &mut TestAppContext, label: &str) -> Option<ElementId> {
        let [window] = cx.windows().try_into().expect("one test window");
        cx.update_window(window, |_, window, _| {
            gpui_base::test_support::snapshots(window)
                .into_iter()
                .filter(|widget| widget.label() == Some(label))
                .find_map(|widget| widget.path().last().cloned())
        })
        .unwrap()
    }

    pub(super) fn click_label(&self, cx: &mut TestAppContext, label: &str) {
        let id = self
            .widget(cx, label)
            .unwrap_or_else(|| panic!("no widget named {label:?}"));
        self.sim.click(cx, id);
    }

    /// The Library has loaded its cards (or its empty state).
    pub(super) fn library_loaded(&self, cx: &mut TestAppContext) -> bool {
        self.shell.read_with(cx, |shell, cx| {
            shell.library().is_some_and(|library| {
                library.read(cx).view_model().load_state()
                    == crosshook_view_model::library::LoadState::Loaded
            })
        })
    }

    /// Waits until the wizard's editor has drawn its form, so the draft counts as loaded and
    /// untouched (the modal lands on its first field).
    pub(super) fn form_drawn(&self, cx: &mut TestAppContext) {
        self.settle(cx, "the form is drawn", |rig, cx| {
            rig.sim.try_find(cx, "profile-editor.profile").is_some()
        });
        self.idle(cx);
    }

    /// Walks the open wizard through a Proton-run profile named `name` and saves it, waiting
    /// until the wizard has closed.
    pub(super) fn create_profile(&self, cx: &mut TestAppContext, name: &str) {
        self.form_drawn(cx);
        self.type_field(cx, ProfileField::ProfileName, name);
        self.type_field(cx, ProfileField::GameName, name);
        self.type_field(cx, ProfileField::ExecutablePath, "/games/added/game.exe");
        self.click_label(cx, "Next");
        self.settle(cx, "the runtime stage", |rig, cx| {
            rig.sim
                .try_find(cx, "profile-editor.runtime.prefix_path")
                .is_some()
        });
        self.type_field(cx, ProfileField::RuntimePrefixPath, "/prefix/added");
        self.type_field(cx, ProfileField::RuntimeProtonPath, "/proton/added");
        // Trainer and Media follow (the method is a Proton run), then Review.
        for _ in 0..4 {
            if self.widget(cx, "Save Profile").is_some() {
                break;
            }
            self.click_label(cx, "Next");
        }
        self.settle(cx, "the review stage", |rig, cx| {
            rig.widget(cx, "Save Profile").is_some()
        });
        self.click_label(cx, "Save Profile");
        self.settle(cx, "the wizard closes after the save", |rig, cx| {
            !rig.wizard_open(cx)
        });
    }

    /// Types `text` into the wizard's editor field.
    pub(super) fn type_field(&self, cx: &mut TestAppContext, field: ProfileField, text: &str) {
        self.sim.click(cx, format!("profile-editor.{}", field.id()));
        self.sim.type_text(cx, text);
    }
}

/// A startup notice: a real modal with one control, named after the notice.
pub(super) fn notice_label(name: &str) -> String {
    format!("{name} dismiss")
}

impl Rig {
    /// Opens a startup notice named `name` through the shell: a real alert modal with a Dismiss
    /// control. Returns how many times it closed.
    pub(super) fn show_notice(&self, cx: &mut TestAppContext, name: &'static str) -> Rc<Cell<u32>> {
        let closed = Rc::new(Cell::new(0));
        let counted = closed.clone();
        let notice: StartupNotice = Box::new(move |overlays, on_closed, cx| {
            let spec = ModalSpec::new(name)
                .role(DialogRole::AlertDialog)
                .initial_focus("dismiss")
                .on_dismiss(move |_, _, window, cx| {
                    counted.set(counted.get() + 1);
                    on_closed(window, cx);
                });
            overlays
                .open_modal(
                    spec,
                    move |mcx, focus, window, cx| {
                        mcx.focusable(
                            "dismiss",
                            A11y::new(Role::Button, notice_label(name)),
                            div().child(name),
                        )
                        .build(focus, window, cx)
                        .into_any_element()
                    },
                    cx,
                )
                .is_some()
        });
        self.shell
            .update(cx, |shell, cx| shell.show_startup_notice(notice, cx));
        closed
    }

    /// Whether the notice named `name` is drawn.
    pub(super) fn notice_drawn(&self, cx: &mut TestAppContext, name: &str) -> bool {
        self.widget(cx, &notice_label(name)).is_some()
    }

    /// Whether the wizard's modal (its Skip Setup control) is drawn.
    pub(super) fn wizard_drawn(&self, cx: &mut TestAppContext) -> bool {
        self.widget(cx, "Skip Setup").is_some()
    }

    /// Whether a toast is on screen (its Dismiss control is an observed widget; the toast card
    /// itself is not).
    pub(super) fn toast_shown(&self, cx: &mut TestAppContext) -> bool {
        let [window] = cx.windows().try_into().expect("one test window");
        cx.update_window(window, |_, window, _| {
            gpui_base::test_support::snapshots(window)
                .iter()
                .any(|widget| {
                    widget
                        .path()
                        .iter()
                        .any(|id| format!("{id:?}").starts_with("NamedInteger(\"toast\""))
                })
        })
        .unwrap()
    }

    /// Asks the shell to open the wizard the way Add game and Run setup wizard do. Those buttons
    /// are under the modal's backdrop while it is open, so a click cannot reach them.
    pub(super) fn request_wizard(&self, cx: &mut TestAppContext) {
        let shell = self.shell.clone();
        cx.update_window(self.sim.window(), |_, window, cx| {
            shell.update(cx, |shell, cx| shell.open_wizard(window, cx));
        })
        .unwrap();
    }

    /// The text of the drawn form field named `label`.
    pub(super) fn field_value(&self, cx: &mut TestAppContext, label: &str) -> Option<String> {
        let [window] = cx.windows().try_into().expect("one test window");
        cx.update_window(window, |_, window, _| {
            gpui_base::test_support::snapshots(window)
                .into_iter()
                .filter(|widget| widget.label() == Some(label))
                .find_map(|widget| widget.value().map(str::to_owned))
        })
        .unwrap()
    }

    /// Waits until the first-run read has answered and the frames after it have run.
    pub(super) fn answered_and_idle(&self, cx: &mut TestAppContext) {
        self.settle(cx, "the first-run answer arrives", |rig, _| {
            rig.answered.get() == 1
        });
        self.idle(cx);
    }
}

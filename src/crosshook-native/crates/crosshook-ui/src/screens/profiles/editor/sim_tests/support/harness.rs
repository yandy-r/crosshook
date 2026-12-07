//! Mounts the editor on a headless window and drives it through the simulator.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use crosshook_view_model::profile::editor::{
    ArtKind, EditorSection, LoadState, LoadedProfile, OpenTarget, ProfileField, ProtonInstalls,
};
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::overlay::{Overlays, Politeness};
use gpui::{
    div, px, size, AnyWindowHandle, App, AppContext as _, Bounds, Context, Entity, IntoElement,
    ParentElement as _, Pixels, Render, Styled as _, TestAppContext, VisualTestContext, Window,
};

use super::super::covers::ScriptedCovers;
use super::port::{FakePort, InstallGate, Log, OverlaysHost, Script, ScriptedChooser};
use crate::bridge::{
    ProfileBase, ProfileEditorArtHost, ProfileEditorEffects, ProfileEditorIntent,
    ProfileEditorRuntime,
};
use crate::media::{CoverState, Rgb};
use crate::screens::profiles::editor::{field_focus_id, ProfileEditorView};
use crate::testing::{initialize, open_root, Simulator};
use crate::theme::backdrop::BackdropCache;

pub(in super::super) struct Harness {
    pub(in super::super) sim: Simulator,
    pub(in super::super) window: AnyWindowHandle,
    pub(in super::super) view: Entity<ProfileEditorView>,
    pub(in super::super) log: Rc<RefCell<Log>>,
    pub(in super::super) covers: Rc<ScriptedCovers>,
    pub(in super::super) chooser: Rc<ScriptedChooser>,
    pub(in super::super) install_gate: Rc<InstallGate>,
}

/// Opens the real editor over the scripted port on a Kit Root window.
pub(in super::super) fn harness(cx: &mut TestAppContext, script: Script) -> Harness {
    let log = Rc::new(RefCell::new(Log::default()));
    let covers = Rc::new(ScriptedCovers::default());
    let chooser = Rc::new(ScriptedChooser::default());
    let backdrop = BackdropCache::for_simulator(cx.background_executor.clone());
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
pub(in super::super) fn id(field: ProfileField) -> String {
    field_focus_id(field).as_str().to_owned()
}

/// A built selector as the `'static str` `debug_bounds` keys on (test
/// strings only; they leak for the length of the test process).
pub(in super::super) fn leak(selector: String) -> &'static str {
    Box::leak(selector.into_boxed_str())
}

/// The focus id of `field`'s `action` button (`import`, `fetch`, `clear`).
pub(in super::super) fn action_id(field: ProfileField, action: &str) -> String {
    format!("{}.{action}", field_focus_id(field).as_str())
}

/// Reports that `field` lost focus. A gpui test window is never active, so
/// Kit `on_blur` listeners cannot fire headlessly; this sends the intent the
/// editor's `on_blur` callback sends (`controls.rs`), which the typing
/// boundary is about. The callback wiring itself stays a manual check.
pub(in super::super) fn blur(h: &Harness, cx: &mut TestAppContext, field: ProfileField) {
    h.view.update(cx, |view, cx| {
        view.send(ProfileEditorIntent::Blur(field), cx);
    });
    h.sim.render(cx);
}

/// Sends an ordinary autosave acknowledgement with the current draft. No
/// media value changed, so this must not refresh art while the user types.
pub(in super::super) fn persist_current(h: &Harness, cx: &mut TestAppContext) {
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
pub(in super::super) fn replace_text(
    h: &Harness,
    cx: &mut TestAppContext,
    field: ProfileField,
    text: &str,
) {
    h.sim.click(cx, id(field));
    h.sim.tap_key(cx, "secondary-a");
    h.sim.tap_key(cx, "backspace");
    h.sim.type_text(cx, text);
}

impl Harness {
    pub(in super::super) fn read<R>(
        &self,
        cx: &mut TestAppContext,
        f: impl FnOnce(&ProfileEditorView) -> R,
    ) -> R {
        self.view.read_with(cx, |view, _| f(view))
    }

    /// Draws to request covers, redraws to start pre-blur with the decoded
    /// cover, then draws the finished backdrop. Each render drains GPUI's
    /// scheduler, including the simulator's pre-blur worker.
    #[track_caller]
    pub(in super::super) fn settle(
        &self,
        cx: &mut TestAppContext,
        done: impl FnOnce(&mut TestAppContext) -> bool,
    ) {
        for _ in 0..3 {
            self.sim.render(cx);
        }
        assert!(done(cx), "editor did not settle");
    }

    /// Opens the scripted profile and waits for it to be ready and every
    /// hint answer to have landed.
    pub(in super::super) fn open(&self, cx: &mut TestAppContext) {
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
    pub(in super::super) fn select(&self, cx: &mut TestAppContext, section: EditorSection) {
        let index = EditorSection::ALL
            .iter()
            .position(|&s| s == section)
            .expect("section");
        self.sim
            .click(cx, format!("profile-editor.section.{index}"));
        self.read(cx, |view| assert_eq!(view.editor().section(), section));
    }

    /// Opens the profile on the Media tab with the backdrop and every preview decoded.
    pub(in super::super) fn open_media(&self, cx: &mut TestAppContext) {
        self.open(cx);
        self.select(cx, EditorSection::Media);
        self.settle(cx, |cx| self.backdrop(cx) && self.previews(cx));
    }

    /// The window's device pixel scale.
    pub(in super::super) fn scale(&self, cx: &mut TestAppContext) -> f32 {
        cx.update_window(self.window, |_, window, _| window.scale_factor())
            .expect("window")
    }

    /// What the preview of `field`'s slot shows.
    pub(in super::super) fn preview(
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
    pub(in super::super) fn previews(&self, cx: &mut TestAppContext) -> bool {
        ArtKind::ALL.iter().all(|&kind| {
            matches!(
                self.preview(cx, kind.field(), kind),
                Some(CoverState::Ready(_))
            )
        })
    }

    /// The pre-blurred backdrop texture has arrived.
    pub(in super::super) fn backdrop(&self, cx: &mut TestAppContext) -> bool {
        self.read(cx, |view| view.backdrop_image().is_some())
    }

    /// The dominant colour behind the tabs.
    pub(in super::super) fn colour(&self, cx: &mut TestAppContext) -> Option<Rgb> {
        self.read(cx, ProfileEditorView::backdrop_colour)
    }

    /// The art slot `field` finished its operation and shows the outcome.
    pub(in super::super) fn settled(&self, cx: &mut TestAppContext, field: ProfileField) -> bool {
        self.read(cx, |view| {
            view.editor().art_action(field).is_none() && view.editor().art_notice(field).is_some()
        })
    }

    /// Bounds of a debug-selector element in the last frame; `None` when it
    /// was not painted.
    pub(in super::super) fn drawn(
        &self,
        cx: &mut TestAppContext,
        selector: &'static str,
    ) -> Option<Bounds<Pixels>> {
        self.sim.drawn(cx, selector)
    }

    /// The text the live region of `politeness` shows now.
    pub(in super::super) fn announce(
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
    pub(in super::super) fn hover(&self, cx: &mut TestAppContext, id: &'static str) {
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
    pub(in super::super) fn advance(&self, cx: &mut TestAppContext, by: Duration) {
        cx.executor().advance_clock(by);
        cx.run_until_parked();
        self.sim.render(cx);
    }

    /// Makes the window active, as gpui requires before it reports focus
    /// (the Kit suggestion popup follows the input's focus).
    pub(in super::super) fn activate(&self, cx: &mut TestAppContext) {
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

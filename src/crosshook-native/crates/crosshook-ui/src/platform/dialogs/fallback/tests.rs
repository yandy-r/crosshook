//! The [`choose`] flow against a fake [`FileDialogs`]: a missing portal shows
//! the error toast and the typed-path dialog; the typed path is validated
//! before it is reported.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use crosshook_view_model::file_dialog::TypedPath;
use crosshook_widgets::focus::{bind_keys as bind_focus_keys, FocusLayer};
use crosshook_widgets::overlay::{bind_keys as bind_overlay_keys, Announcer, Overlays, Politeness};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, App, Context, Entity, IntoElement, ParentElement as _, Render, Styled as _,
    TestAppContext, VisualTestContext, Window,
};

use super::super::{
    check_typed_path, FileDialogRequest, FileDialogs, PickOutcome, PortalProblem, RecentList,
    TypedPathError,
};
use super::*;
use crate::bridge::LocalFuture;

const GAME: &str = "/games/game.exe";

/// Answers every pick with `outcome`; only [`GAME`] exists.
struct FakeDialogs {
    outcome: PickOutcome,
    typed: Rc<RefCell<Vec<String>>>,
    remembered: Remembered,
}

type Remembered = Rc<RefCell<Vec<(RecentList, Vec<PathBuf>)>>>;

impl FileDialogs for FakeDialogs {
    fn pick(&self, _: FileDialogRequest, _: &mut App) -> LocalFuture<PickOutcome> {
        let outcome = self.outcome.clone();
        Box::pin(async move { outcome })
    }

    fn resolve_typed(
        &self,
        request: FileDialogRequest,
        input: String,
    ) -> LocalFuture<Result<TypedPath, TypedPathError>> {
        self.typed.borrow_mut().push(input.clone());
        let result = check_typed_path(&request, &input).and_then(|path| {
            if path == GAME {
                Ok(TypedPath::Ready(PathBuf::from(path)))
            } else {
                Err(TypedPathError::NotFound)
            }
        });
        Box::pin(async move { result })
    }

    fn remember(&self, list: RecentList, paths: Vec<PathBuf>) {
        self.remembered.borrow_mut().push((list, paths));
    }
}

#[derive(Clone, Default)]
struct Recording(Rc<RefCell<Vec<String>>>);

impl Announcer for Recording {
    fn announce(&self, message: &str, _: Politeness, _: &mut gpui::App) {
        self.0.borrow_mut().push(message.to_owned());
    }
}

/// A root view wired as `crosshook_widgets::overlay` documents.
struct Root {
    focus: FocusLayer,
    overlays: Overlays,
}

impl Render for Root {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        let mut root = div().size_full().child("base");
        if let Some(layers) = self.overlays.render(&mut self.focus, window, cx) {
            root = root.child(layers);
        }
        let root = self
            .focus
            .install(root, |root: &mut Root| &mut root.focus, cx);
        self.overlays.install(root, cx)
    }
}

struct Harness<'a> {
    view: Entity<Root>,
    cx: &'a mut VisualTestContext,
    announced: Rc<RefCell<Vec<String>>>,
    typed: Rc<RefCell<Vec<String>>>,
    done: Rc<RefCell<Vec<Vec<PathBuf>>>>,
    remembered: Remembered,
    /// The task [`choose`] returned, as the starting view would keep it.
    task: Option<gpui::Task<()>>,
}

impl Harness<'_> {
    fn depth(&mut self) -> usize {
        self.view
            .read_with(self.cx, |root, cx| root.overlays.depth(cx))
    }

    fn focused(&mut self) -> Option<String> {
        self.view.read_with(self.cx, |root, _| {
            root.focus
                .zones()
                .focused()
                .map(|id| id.as_str().to_owned())
        })
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.cx.run_until_parked();
    }

    fn type_text(&mut self, text: &str) {
        self.cx.simulate_input(text);
        self.cx.run_until_parked();
    }
}

/// Runs [`choose`] with a fake answering `outcome`.
fn run(cx: &mut TestAppContext, outcome: PickOutcome) -> Harness<'_> {
    run_with(cx, outcome, false)
}

/// [`run`], optionally filling the overlay stack first.
fn run_with(cx: &mut TestAppContext, outcome: PickOutcome, fill_stack: bool) -> Harness<'_> {
    cx.update(|cx| {
        gpui_component::init(cx);
        Theme::set_global(Theme::default(), cx);
        bind_focus_keys(cx);
        bind_overlay_keys(cx);
    });
    let announced = Rc::new(RefCell::new(Vec::new()));
    let recording = Recording(announced.clone());
    let (view, cx) = cx.add_window_view(move |window, cx| {
        let overlays = Overlays::new(cx).with_announcer(recording, cx);
        overlays.attach(window, cx, |root: &mut Root| &mut root.focus);
        Root {
            focus: FocusLayer::new("test", cx),
            overlays,
        }
    });
    cx.run_until_parked();
    if fill_stack {
        view.update(cx, |root, cx| {
            let overlays = root.overlays.clone();
            for _ in 0..256 {
                let opened = overlays.open_modal(
                    crosshook_widgets::overlay::ModalSpec::new("filler"),
                    |_, _, _, _| div().into_any_element(),
                    cx,
                );
                if opened.is_none() {
                    break;
                }
            }
        });
        cx.run_until_parked();
    }

    let typed = Rc::new(RefCell::new(Vec::new()));
    let remembered = Remembered::default();
    let done = Rc::new(RefCell::new(Vec::new()));
    let dialogs: Rc<dyn FileDialogs> = Rc::new(FakeDialogs {
        outcome,
        typed: typed.clone(),
        remembered: remembered.clone(),
    });
    let log = done.clone();
    let request = FileDialogRequest::open_file("Choose the game executable")
        .filter(super::super::FileFilter::new(
            "Windows executables",
            &["exe"],
        ))
        .remember_in(RecentList::Game);
    let task = view.update(cx, |root, cx| {
        let overlays = root.overlays.clone();
        choose(
            dialogs,
            &overlays,
            request,
            move |paths, _, _| log.borrow_mut().push(paths),
            cx,
        )
    });
    cx.run_until_parked();
    Harness {
        view,
        cx,
        announced,
        typed,
        done,
        remembered,
        task: Some(task),
    }
}

#[gpui::test]
fn a_missing_portal_shows_the_toast_and_the_typed_path_dialog(cx: &mut TestAppContext) {
    let mut h = run(cx, PickOutcome::PortalUnavailable(PortalProblem::Missing));
    assert!(
        h.announced
            .borrow()
            .iter()
            .any(|m| m == PORTAL_MISSING_TITLE),
        "{:?}",
        h.announced.borrow()
    );
    assert_eq!(h.depth(), 1);
    assert!(
        h.focused().is_some_and(|id| id.ends_with(PATH)),
        "{:?}",
        h.focused()
    );

    h.type_text(GAME);
    h.keys("enter");
    assert_eq!(*h.typed.borrow(), [GAME]);
    assert_eq!(*h.done.borrow(), [vec![PathBuf::from(GAME)]]);
    assert_eq!(
        *h.remembered.borrow(),
        [(RecentList::Game, vec![PathBuf::from(GAME)])]
    );
    assert_eq!(h.depth(), 0);
}

#[gpui::test]
fn a_failed_portal_also_offers_the_fallback(cx: &mut TestAppContext) {
    let mut h = run(cx, PickOutcome::PortalUnavailable(PortalProblem::Failed));
    assert!(h
        .announced
        .borrow()
        .iter()
        .any(|m| m == PORTAL_FAILED_TITLE));
    assert_eq!(h.depth(), 1);
}

#[gpui::test]
fn an_invalid_typed_path_keeps_the_dialog_open_with_an_error(cx: &mut TestAppContext) {
    let mut h = run(cx, PickOutcome::PortalUnavailable(PortalProblem::Missing));
    h.type_text("relative/game.exe");
    h.keys("enter");
    assert_eq!(h.depth(), 1);
    assert!(h.done.borrow().is_empty());
    assert!(h.cx.debug_bounds(ERROR_SELECTOR).is_some());
    // Editing clears the stale error line.
    h.type_text("x");
    assert!(h.cx.debug_bounds(ERROR_SELECTOR).is_none());

    // Cancel closes without reporting anything.
    h.keys("escape");
    assert_eq!(h.depth(), 0);
    assert!(h.done.borrow().is_empty());
    assert!(h.remembered.borrow().is_empty());
    assert_eq!(*h.typed.borrow(), ["relative/game.exe"]);
}

#[gpui::test]
fn a_full_overlay_stack_says_so_instead_of_offering_the_fallback(cx: &mut TestAppContext) {
    let h = run_with(
        cx,
        PickOutcome::PortalUnavailable(PortalProblem::Missing),
        true,
    );
    let announced = h.announced.borrow().clone();
    assert!(
        announced.iter().any(|m| m == FALLBACK_BLOCKED_TITLE),
        "{announced:?}"
    );
    assert!(
        !announced.iter().any(|m| m == PORTAL_MISSING_TITLE),
        "{announced:?}"
    );
    assert!(h.done.borrow().is_empty());
}

#[gpui::test]
fn a_pick_is_reported_without_any_dialog(cx: &mut TestAppContext) {
    let mut h = run(
        cx,
        PickOutcome::Picked(vec![PickedFile::simulated_grant(
            GAME.into(),
            "/run/user/1000/doc/abc/game.exe".into(),
        )]),
    );
    assert_eq!(*h.done.borrow(), [vec![PathBuf::from(GAME)]]);
    assert_eq!(
        *h.remembered.borrow(),
        [(RecentList::Game, vec![PathBuf::from(GAME)])]
    );
    assert_eq!(h.depth(), 0);
    assert!(h.announced.borrow().is_empty());
}

#[gpui::test]
fn a_cancelled_pick_reports_nothing(cx: &mut TestAppContext) {
    let mut h = run(cx, PickOutcome::Cancelled);
    assert!(h.done.borrow().is_empty());
    assert!(h.remembered.borrow().is_empty());
    assert_eq!(h.depth(), 0);
    assert!(h.announced.borrow().is_empty());
}

#[gpui::test]
fn an_unresolved_pick_shows_an_error_toast_only(cx: &mut TestAppContext) {
    let mut h = run(cx, PickOutcome::Unresolved);
    assert!(h.done.borrow().is_empty());
    assert_eq!(h.depth(), 0);
    assert!(h.announced.borrow().iter().any(|m| m == UNRESOLVED_TITLE));
}

#[gpui::test]
fn the_flow_stays_pending_while_the_fallback_is_open(cx: &mut TestAppContext) {
    let mut h = run(cx, PickOutcome::PortalUnavailable(PortalProblem::Missing));
    assert_eq!(h.depth(), 1);
    assert!(!h.task.as_ref().unwrap().is_ready());
    h.keys("escape");
    assert_eq!(h.depth(), 0);
    assert!(h.task.as_ref().unwrap().is_ready());
}

#[gpui::test]
fn dropping_the_task_abandons_the_fallback(cx: &mut TestAppContext) {
    let mut h = run(cx, PickOutcome::PortalUnavailable(PortalProblem::Missing));
    assert_eq!(h.depth(), 1);
    h.type_text(GAME);
    // The view that started the flow goes away.
    drop(h.task.take());
    h.cx.run_until_parked();
    assert_eq!(h.depth(), 0);
    assert!(h.done.borrow().is_empty());
    assert!(h.remembered.borrow().is_empty());
}

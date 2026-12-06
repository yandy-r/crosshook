//! [`choose`]: shows the portal dialog and, when the portal is missing or
//! fails, an error toast plus a typed-path dialog whose input is validated and
//! resolved to a host path the same way a pick is.
//!
//! Toast and dialog text is fixed and path-free (the overlay layer's rule).
//! The typed path's error line shows [`TypedPathError::message`], never the
//! path.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

use crosshook_view_model::file_dialog::{
    SaveMode, TypedPathDialog, TypedPathEffect, TypedPathIntent,
};
use crosshook_view_model::ViewModel as _;
use crosshook_widgets::focus::{A11y, Role};
use crosshook_widgets::ime::guard_composition;
use crosshook_widgets::overlay::{
    ConfirmSpec, ModalId, ModalSpec, Overlays, ToastSpec, WeakOverlays,
};
use crosshook_widgets::parts::button_face;
use crosshook_widgets::theme::styles::{
    input as input_style, text, ButtonSize, ButtonVariant, TextRole,
};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    div, App, AppContext as _, AsyncApp, Context, Entity, Focusable as _, InteractiveElement as _,
    IntoElement as _, ParentElement as _, Styled as _, Subscription, Task,
};
use gpui_component::input::{Input, InputEvent, InputState};
use tokio::sync::oneshot;

use super::{
    DialogKind, FileDialogRequest, FileDialogs, PickOutcome, PickedFile, PortalProblem,
    TypedPathError,
};

/// Focus suffixes of the fallback dialog's controls.
pub const PATH: &str = "path";
pub const CANCEL: &str = "cancel";
pub const USE: &str = "use";
/// Debug selector of the typed path's error line.
pub const ERROR_SELECTOR: &str = "dialogs.fallback.error";
/// Toast titles (fixed wording).
pub const PORTAL_MISSING_TITLE: &str = "File picker unavailable";
pub const PORTAL_FAILED_TITLE: &str = "File picker failed";
pub const UNRESOLVED_TITLE: &str = "Could not use that file";
const PORTAL_MISSING_BODY: &str =
    "The system file picker (xdg-desktop-portal) is not available. Type the path instead.";
const PORTAL_FAILED_BODY: &str = "The system file picker reported an error. Type the path instead.";
const UNRESOLVED_BODY: &str =
    "CrossHook could not find where the picked file lives on the system. Try picking it again.";
/// Shown when the typed-path dialog cannot open (the overlay stack is full).
pub const FALLBACK_BLOCKED_TITLE: &str = "Could not open the path dialog";
const FALLBACK_BLOCKED_BODY: &str = "Close the open dialogs and try again.";
const DIALOG_BODY: &str = "Type the full path, starting with /.";
/// Dialog width, in logical pixels.
const WIDTH: f32 = 560.0;

type DoneFn = Box<dyn FnOnce(Vec<PickedFile>, SaveMode, &mut App)>;

/// Shows the dialog for `request` and calls `on_done` with the host paths
/// picked or typed, with the chooser's permission to replace an existing file.
/// `on_done` is not called when the user cancels or a pick
/// cannot be resolved (an error toast says so).
///
/// The returned task lives as long as the flow, the typed-path dialog
/// included. Keep it in the view that started the flow: dropping it abandons
/// the flow, closes the typed-path dialog and never calls `on_done` or
/// updates recent files. Or detach it.
pub fn choose(
    dialogs: Rc<dyn FileDialogs>,
    overlays: &Overlays,
    request: FileDialogRequest,
    on_done: impl FnOnce(Vec<PathBuf>, SaveMode, &mut App) + 'static,
    cx: &mut App,
) -> Task<()> {
    choose_with_access(
        dialogs,
        overlays,
        request,
        move |paths, mode, cx| {
            on_done(
                paths.into_iter().map(PickedFile::into_host_path).collect(),
                mode,
                cx,
            );
        },
        cx,
    )
}

/// Like [`choose`], with the document grant available for in-process I/O.
pub fn choose_with_access(
    dialogs: Rc<dyn FileDialogs>,
    overlays: &Overlays,
    request: FileDialogRequest,
    on_done: impl FnOnce(Vec<PickedFile>, SaveMode, &mut App) + 'static,
    cx: &mut App,
) -> Task<()> {
    let pick = dialogs.pick(request.clone(), cx);
    let overlays = overlays.downgrade();
    cx.spawn(async move |cx| {
        let outcome = pick.await;
        let mut guard = AbandonOnDrop::new(cx.clone(), overlays.clone());
        let alive = cx.update(|cx| {
            let overlays = overlays.upgrade()?;
            match outcome {
                PickOutcome::Picked(paths) if !paths.is_empty() => {
                    let mode = if matches!(request.kind, DialogKind::SaveFile { .. }) {
                        // The portal owns overwrite confirmation for its SaveFile dialog.
                        SaveMode::Replace
                    } else {
                        SaveMode::CreateNew
                    };
                    accept(&*dialogs, &request, paths, mode, Box::new(on_done), cx);
                    None
                }
                PickOutcome::Picked(_) | PickOutcome::Cancelled => None,
                PickOutcome::Unresolved => {
                    overlays.toast(ToastSpec::error(UNRESOLVED_TITLE).body(UNRESOLVED_BODY), cx);
                    None
                }
                PickOutcome::PortalUnavailable(problem) => {
                    let (alive_tx, alive_rx) = oneshot::channel::<()>();
                    let flow = FallbackFlow {
                        dialogs,
                        request,
                        on_done: Box::new(on_done),
                        abandoned: guard.abandoned.clone(),
                        alive: alive_tx,
                    };
                    match open_fallback(&overlays, flow, problem, cx) {
                        Some(id) => Some((id, alive_rx)),
                        None => {
                            overlays.toast(
                                ToastSpec::error(FALLBACK_BLOCKED_TITLE)
                                    .body(FALLBACK_BLOCKED_BODY),
                                cx,
                            );
                            None
                        }
                    }
                }
            }
        });
        if let Some((id, alive)) = alive {
            guard.modal = Some(id);
            // Resolves (with an error) once the dialog's state is dropped,
            // that is when the dialog closes for any reason.
            let _ = alive.await;
        }
        guard.disarm();
    })
}

/// Marks the flow abandoned and closes its typed-path dialog when the task
/// returned by [`choose`] is dropped before the flow ends. `Drop` has no
/// `App`, so the close is spawned on the foreground executor; the dialog's
/// state also checks the flag before reporting anything.
struct AbandonOnDrop {
    cx: AsyncApp,
    overlays: WeakOverlays,
    modal: Option<ModalId>,
    abandoned: Rc<Cell<bool>>,
    armed: bool,
}

impl AbandonOnDrop {
    fn new(cx: AsyncApp, overlays: WeakOverlays) -> Self {
        Self {
            cx,
            overlays,
            modal: None,
            abandoned: Rc::new(Cell::new(false)),
            armed: true,
        }
    }

    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for AbandonOnDrop {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        self.abandoned.set(true);
        let (Some(id), overlays, cx) = (self.modal, self.overlays.clone(), self.cx.clone()) else {
            return;
        };
        self.cx
            .foreground_executor()
            .spawn(async move {
                cx.update(|cx| {
                    if let Some(overlays) = overlays.upgrade() {
                        overlays.close(id, cx);
                    }
                });
            })
            .detach();
    }
}

/// What the typed-path dialog needs from [`choose`].
struct FallbackFlow {
    dialogs: Rc<dyn FileDialogs>,
    request: FileDialogRequest,
    on_done: DoneFn,
    /// Set when the [`choose`] task was dropped.
    abandoned: Rc<Cell<bool>>,
    /// Dropped with the dialog's state, which ends the [`choose`] task.
    alive: oneshot::Sender<()>,
}

/// Opens the typed-path dialog and shows the error toast for `problem`.
/// Returns the dialog's id, or `None` (no toast, the flow dropped) when the
/// overlay stack is full.
fn open_fallback(
    overlays: &Overlays,
    flow: FallbackFlow,
    problem: PortalProblem,
    cx: &mut App,
) -> Option<ModalId> {
    let (title, body) = match problem {
        PortalProblem::Missing => (PORTAL_MISSING_TITLE, PORTAL_MISSING_BODY),
        PortalProblem::Failed => (PORTAL_FAILED_TITLE, PORTAL_FAILED_BODY),
    };

    let heading = flow.request.title.clone();
    let state = cx.new(|_| Fallback {
        dialogs: flow.dialogs,
        request: flow.request,
        overlays: overlays.downgrade(),
        modal: None,
        on_done: Rc::new(RefCell::new(Some(flow.on_done))),
        abandoned: flow.abandoned,
        _alive: flow.alive,
        input: None,
        error: None,
        pending: None,
        decision: TypedPathDialog::default(),
        _enter: None,
    });
    let content_state = state.clone();
    let spec = ModalSpec::new(heading.clone())
        .width(WIDTH)
        .initial_focus(PATH)
        .description(DIALOG_BODY);
    let id = overlays.open_modal(
        spec,
        move |mcx, focus, window, cx| {
            let theme = Theme::global(cx).clone();
            let input = content_state.update(cx, |state, cx| state.input(window, cx));
            let handle = input.read(cx).focus_handle(cx);
            let error = content_state.read(cx).error;
            let style = input_style(&theme);
            let border = if error.is_some() {
                style.border_invalid
            } else if handle.is_focused(window) {
                style.border_focused
            } else {
                style.border
            };
            let field = mcx
                .focusable(
                    PATH,
                    A11y::new(Role::TextInput, "Path"),
                    guard_composition(
                        style
                            .apply(div())
                            .border_color(border)
                            .flex()
                            .items_center()
                            .child(Input::new(&input).appearance(false).aria_label("Path")),
                        &input,
                    ),
                )
                .handle(handle)
                .build(focus, window, cx);

            let (cancel_id, weak) = (mcx.id, content_state.downgrade());
            let cancel = mcx
                .focusable(
                    CANCEL,
                    A11y::new(Role::Button, "Cancel"),
                    face(&theme, ButtonVariant::Secondary, "Cancel"),
                )
                .on_activate(move |_, cx| {
                    if let Some(state) = weak.upgrade() {
                        let overlays = state.read(cx).overlays.upgrade();
                        if let Some(overlays) = overlays {
                            overlays.close(cancel_id, cx);
                        }
                    }
                })
                .build(focus, window, cx);
            let weak = content_state.downgrade();
            let use_path = mcx
                .focusable(
                    USE,
                    A11y::new(Role::Button, "Use path"),
                    face(&theme, ButtonVariant::Primary, "Use path"),
                )
                .on_activate(move |_, cx| {
                    if let Some(state) = weak.upgrade() {
                        state.update(cx, Fallback::submit);
                    }
                })
                .build(focus, window, cx);

            div()
                .flex()
                .flex_col()
                .gap(theme.spacing(12.0))
                .child(
                    text(&theme, TextRole::Heading)
                        .apply(div())
                        .child(heading.clone()),
                )
                .child(
                    text(&theme, TextRole::Muted)
                        .apply(div())
                        .child(DIALOG_BODY),
                )
                .child(field)
                .children(error.map(|message| {
                    text(&theme, TextRole::Caption)
                        .apply(div())
                        .debug_selector(|| ERROR_SELECTOR.to_owned())
                        .text_color(theme.color(ColorToken::Danger))
                        .child(message)
                }))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .justify_end()
                        .gap(theme.spacing(8.0))
                        .child(cancel)
                        .child(use_path),
                )
                .into_any_element()
        },
        cx,
    );
    state.update(cx, |state, _| state.modal = id);
    if id.is_some() {
        overlays.toast(ToastSpec::error(title).body(body), cx);
    }
    id
}

/// The typed-path dialog's state. Owned by the dialog's content closure, so
/// closing the dialog drops it and any resolution still in flight.
struct Fallback {
    dialogs: Rc<dyn FileDialogs>,
    request: FileDialogRequest,
    overlays: WeakOverlays,
    modal: Option<ModalId>,
    on_done: Rc<RefCell<Option<DoneFn>>>,
    /// Set when the [`choose`] task was dropped: report nothing.
    abandoned: Rc<Cell<bool>>,
    /// Ends the [`choose`] task when this state is dropped.
    _alive: oneshot::Sender<()>,
    input: Option<Entity<InputState>>,
    error: Option<&'static str>,
    pending: Option<Task<()>>,
    decision: TypedPathDialog,
    _enter: Option<Subscription>,
}

impl Fallback {
    /// The path input, created on the dialog's first frame (it needs the
    /// window). Return submits.
    fn input(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) -> Entity<InputState> {
        if let Some(input) = &self.input {
            return input.clone();
        }
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("/path/to/file"));
        self._enter = Some(cx.subscribe(&input, |state, _, event: &InputEvent, cx| {
            match event {
                InputEvent::PressEnter { .. } => state.submit(cx),
                // A stale error line would describe text that is gone.
                InputEvent::Change if state.error.is_some() => {
                    state.error = None;
                    cx.refresh_windows();
                }
                _ => {}
            }
        }));
        self.input = Some(input.clone());
        input
    }

    /// Resolves the typed path and, for an occupied save path, waits for
    /// confirmation. A second submit while either is pending is ignored.
    fn submit(&mut self, cx: &mut Context<Self>) {
        if self.abandoned.get() {
            self.close(cx);
            return;
        }
        if self.pending.is_some() {
            return;
        }
        let Some(input) = &self.input else {
            return;
        };
        let typed = input.read(cx).value().to_string();
        let resolve = self
            .dialogs
            .resolve_typed(self.request.clone(), typed.clone());
        self.pending = Some(cx.spawn(async move |state, cx| {
            let result = resolve.await;
            let confirmation = state
                .update(cx, |state, cx| {
                    if state.abandoned.get()
                        || state
                            .input
                            .as_ref()
                            .is_none_or(|input| input.read(cx).value().as_ref() != typed)
                    {
                        return None;
                    }
                    match result {
                        Ok(path) => state.apply(TypedPathIntent::Resolved(path), cx),
                        Err(error) => {
                            state.show_error(error, cx);
                            None
                        }
                    }
                })
                .ok()
                .flatten();
            if let Some(confirmation) = confirmation {
                let answer = confirmation.await;
                let _ = state.update(cx, |state, cx| {
                    let _ = state.apply(TypedPathIntent::Confirmed(answer), cx);
                    state.pending = None;
                });
            } else {
                let _ = state.update(cx, |state, _| state.pending = None);
            }
        }));
    }

    fn apply(
        &mut self,
        intent: TypedPathIntent,
        cx: &mut Context<Self>,
    ) -> Option<crosshook_widgets::overlay::Confirmation> {
        match self.decision.reduce(intent).pop()? {
            TypedPathEffect::Accept(path, mode) => {
                self.finish(path, mode, cx);
                None
            }
            TypedPathEffect::ConfirmOverwrite => {
                let overlays = self.overlays.upgrade()?;
                Some(overlays.confirm(
                    ConfirmSpec::destructive(
                        "Replace existing file?",
                        "A file already exists at the entered path. Replacing it will discard its contents.",
                        "Replace",
                    ),
                    cx,
                ))
            }
        }
    }

    fn close(&self, cx: &mut App) {
        if let (Some(overlays), Some(id)) = (self.overlays.upgrade(), self.modal) {
            overlays.close(id, cx);
        }
    }

    fn finish(&mut self, path: PathBuf, mode: SaveMode, cx: &mut Context<Self>) {
        self.error = None;
        let on_done = self.on_done.borrow_mut().take();
        self.close(cx);
        if self.abandoned.get() {
            return;
        }
        if let Some(on_done) = on_done {
            accept(
                &*self.dialogs,
                &self.request,
                vec![path.into()],
                mode,
                on_done,
                cx,
            );
        }
    }

    fn show_error(&mut self, error: TypedPathError, cx: &mut Context<Self>) {
        self.error = Some(error.message());
        cx.refresh_windows();
    }
}

/// Hands accepted `paths` to the caller and only then remembers them, so a
/// cancelled or abandoned flow never updates the recent-files list.
fn accept(
    dialogs: &dyn FileDialogs,
    request: &FileDialogRequest,
    paths: Vec<PickedFile>,
    mode: SaveMode,
    on_done: DoneFn,
    cx: &mut App,
) {
    if let Some(list) = request.recent {
        dialogs.remember(
            list,
            paths
                .iter()
                .map(|path| path.host_path().to_path_buf())
                .collect(),
        );
    }
    on_done(paths, mode, cx);
}

fn face(theme: &Theme, variant: ButtonVariant, label: &'static str) -> gpui::Stateful<gpui::Div> {
    button_face(theme, variant, ButtonSize::Regular, true, label)
}

#[cfg(test)]
mod tests;

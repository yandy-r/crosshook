//! Closing the window over unsaved Hero edits (YAN-3234).
//!
//! The close waits for pending writes of the Hero's launch options and of
//! its mounted profile editor, then closes. When a write cannot land (a
//! conflict with the file on disk, or a failed write), the close never drops
//! the edits silently and never hangs: it asks.
//!
//! - **Conflict.** Keep my changes (writes them over the newer file),
//!   Reload from disk (drops them for the file) or Discard and close.
//! - **Failed write.** Retry or Discard and close.
//! - **Stay open** (the first focus, and Escape) keeps the window and the
//!   edits; the chip still offers Resolve or Retry, and the next close asks
//!   again.
//!
//! After Keep my changes, Reload or Retry the close runs again, so it
//! finishes once the choice lands, or asks again if it cannot. gpui keeps one
//! close handler per window, so this one covers both editors.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use crosshook_view_model::profile::autosave::{AutosaveTone, ConflictResolution};
use crosshook_widgets::overlay::{DialogRole, DismissPolicy, ModalId, ModalSpec, Overlays};
use crosshook_widgets::text::one_line;
use crosshook_widgets::theme::styles::ButtonVariant;
use crosshook_widgets::theme::Theme;
use gpui::{AnyWindowHandle, App, Context, Entity, Window};

use super::Shell;
use crate::screens::hero::HeroScreen;
use crate::screens::launch::subtabs::LaunchSubTabs;
use crate::screens::profiles::dialogs;
use crate::screens::profiles::editor::ProfileEditorView;

/// The prompt's title for a conflict.
const CONFLICT_TITLE: &str = "Profile changed on disk";
/// The prompt's title for a failed write.
const FAILED_TITLE: &str = "Changes not saved";

/// Where the window's close stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// No close is under way.
    Idle,
    /// Waiting for writes; a close request meanwhile is ignored.
    Settling,
    /// The prompt is open.
    Asking(ModalId),
}

/// The editors whose writes the close waits for.
struct Targets {
    options: Option<Entity<LaunchSubTabs>>,
    editor: Option<Entity<ProfileEditorView>>,
}

impl Targets {
    fn of(hero: &Entity<HeroScreen>, cx: &App) -> Self {
        let hero = hero.read(cx);
        Self {
            options: hero.launch_options().cloned(),
            editor: hero
                .profile_workspace()
                .map(|workspace| workspace.read(cx).editor().clone()),
        }
    }

    /// Whether the close must wait: mounted launch options always settle
    /// (a row typed without a blur is reported only by the settle), the
    /// profile editor when it holds edits.
    fn must_wait(&self, cx: &App) -> bool {
        self.options.is_some()
            || self
                .editor
                .as_ref()
                .is_some_and(|editor| editor.read(cx).has_unsaved_changes())
    }

    /// Whether a conflict with the file on disk waits for the user.
    fn conflict(&self, cx: &App) -> bool {
        self.options
            .as_ref()
            .is_some_and(|options| options.read(cx).has_conflict(cx))
            || self
                .editor
                .as_ref()
                .is_some_and(|editor| editor.read(cx).has_conflict())
    }

    /// The profile the edits belong to, for the prompt's text.
    fn profile_name(&self, cx: &App) -> Option<String> {
        self.options
            .as_ref()
            .and_then(|options| options.read(cx).profile().map(|p| p.name.clone()))
            .or_else(|| {
                self.editor
                    .as_ref()
                    .and_then(|editor| editor.read(cx).editor().saved_name().map(str::to_owned))
            })
    }

    /// Writes pending edits, then runs `then` with whether every edit is on
    /// disk: the launch options first, then the profile editor. Deferred:
    /// a settle can answer at once, inside an update.
    fn settle_then(self: &Rc<Self>, then: impl FnOnce(bool, &mut App) + 'static, cx: &mut App) {
        let then = Rc::new(RefCell::new(Some(then)));
        let targets = self.clone();
        let after_options = Rc::new(move |options_ok: bool, cx: &mut App| {
            let (targets, then) = (targets.clone(), then.clone());
            cx.defer(move |cx| {
                let finish = move |ok: bool, cx: &mut App| {
                    if let Some(then) = then.borrow_mut().take() {
                        cx.defer(move |cx| then(options_ok && ok, cx));
                    }
                };
                match targets.editor.clone() {
                    Some(editor) if editor.read(cx).has_unsaved_changes() => {
                        editor.update(cx, |editor, cx| {
                            editor.settle_then(cx, move |_, saved, cx| finish(saved, cx));
                        });
                    }
                    _ => finish(true, cx),
                }
            });
        });
        match self.options.clone() {
            Some(options) => {
                options.update(cx, |options, cx| options.settle_then(after_options, cx));
            }
            None => after_options(true, cx),
        }
    }

    /// Resolves every open conflict: `keep_mine` writes the edits over the
    /// newer file, otherwise the file replaces them.
    fn resolve(&self, keep_mine: bool, cx: &mut App) {
        if let Some(options) = &self.options {
            options.update(cx, |options, cx| options.resolve_conflicts(keep_mine, cx));
        }
        if let Some(editor) = &self.editor {
            if editor.read(cx).has_conflict() {
                let resolution = if keep_mine {
                    ConflictResolution::KeepMine
                } else {
                    ConflictResolution::ReloadTheirs
                };
                editor.update(cx, |editor, cx| editor.resolve_conflict(resolution, cx));
            }
        }
    }

    /// Retries every failed write.
    fn retry(&self, cx: &mut App) {
        if let Some(options) = &self.options {
            options.update(cx, LaunchSubTabs::retry_failed);
        }
        if let Some(editor) = &self.editor {
            let failed = {
                let editor = editor.read(cx);
                !editor.has_conflict() && editor.autosave_status().tone == AutosaveTone::Error
            };
            if failed {
                editor.update(cx, ProfileEditorView::retry_autosave);
            }
        }
    }

    /// Drops the profile editor's pending edits and waits for its running
    /// writes, then runs `then`. The launch options need nothing: no write
    /// starts once the window is gone.
    fn discard_then(&self, then: impl FnOnce(&mut App) + 'static, cx: &mut App) {
        match &self.editor {
            Some(editor) => editor.update(cx, |editor, cx| {
                editor.discard_autosave_then(cx, move |_, cx| then(cx));
            }),
            None => then(cx),
        }
    }
}

/// One window's close: what it waits for and where it stands.
struct Close {
    targets: Rc<Targets>,
    overlays: Overlays,
    phase: Rc<Cell<Phase>>,
    window: AnyWindowHandle,
}

impl Close {
    /// Waits for the writes, then closes the window or asks.
    fn attempt(self: &Rc<Self>, cx: &mut App) {
        self.phase.set(Phase::Settling);
        let close = self.clone();
        self.targets.settle_then(
            move |ok, cx| {
                if ok {
                    close.finish(cx);
                } else {
                    close.ask(cx);
                }
            },
            cx,
        );
    }

    /// Closes the window.
    fn finish(&self, cx: &mut App) {
        let window = self.window;
        cx.defer(move |cx| {
            window
                .update(cx, |_, window, _| window.remove_window())
                .ok();
        });
    }

    /// Opens the prompt for the writes that could not land.
    fn ask(self: &Rc<Self>, cx: &mut App) {
        let conflict = self.targets.conflict(cx);
        let name = self.targets.profile_name(cx).map_or_else(
            || "This profile".to_owned(),
            |name| format!("‘{}’", one_line(&name, 80)),
        );
        let (title, body) = if conflict {
            (
                CONFLICT_TITLE,
                format!("{name} was changed outside this window while you had unsaved edits. Keep my changes writes them over the newer file; Reload from disk drops them for the file; Discard and close drops them. The window then closes."),
            )
        } else {
            (
                FAILED_TITLE,
                format!("Your latest edits to {name} could not be saved. Retry writes them again; Discard and close drops them. The window then closes."),
            )
        };
        let phase = self.phase.clone();
        let spec = ModalSpec::new(title)
            .role(DialogRole::AlertDialog)
            .dismiss(DismissPolicy::DIALOG)
            .description(&body)
            // A stray Enter or Space never picks a side.
            .initial_focus("stay")
            .on_dismiss(move |closed, _, _, _| {
                if phase.get() == Phase::Asking(closed) {
                    phase.set(Phase::Idle);
                }
            });
        let mut choices = vec![
            ("stay", "Stay open", ButtonVariant::Ghost, Choice::Stay),
            (
                "discard",
                "Discard and close",
                ButtonVariant::Danger,
                Choice::Discard,
            ),
        ];
        if conflict {
            choices.push((
                "reload",
                "Reload from disk",
                ButtonVariant::Secondary,
                Choice::Reload,
            ));
            choices.push((
                "keep",
                "Keep my changes",
                ButtonVariant::Primary,
                Choice::Keep,
            ));
        } else {
            choices.push(("retry", "Retry", ButtonVariant::Primary, Choice::Keep));
        }
        let close = self.clone();
        let opened = self.overlays.open_modal(
            spec,
            move |mcx, focus, window, cx| {
                let theme = Theme::global(cx).clone();
                let buttons = choices
                    .iter()
                    .map(|&(suffix, label, variant, choice)| {
                        button(
                            mcx,
                            focus,
                            (suffix, label, variant),
                            &close,
                            choice,
                            window,
                            cx,
                        )
                    })
                    .collect();
                dialogs::frame(
                    &theme,
                    title,
                    vec![dialogs::paragraph(&theme, body.clone())],
                    buttons,
                )
            },
            cx,
        );
        match opened {
            Some(id) => self.phase.set(Phase::Asking(id)),
            None => {
                // No room for the prompt: the window stays open on the chip.
                tracing::warn!("window close prompt could not open");
                self.phase.set(Phase::Idle);
            }
        }
    }

    /// A prompt button.
    fn choose(self: &Rc<Self>, choice: Choice, cx: &mut App) {
        if let Phase::Asking(id) = self.phase.get() {
            self.overlays.close(id, cx);
        }
        match choice {
            Choice::Stay => self.phase.set(Phase::Idle),
            Choice::Discard => {
                self.phase.set(Phase::Settling);
                let close = self.clone();
                self.targets.discard_then(move |cx| close.finish(cx), cx);
            }
            Choice::Reload => {
                self.targets.resolve(false, cx);
                self.attempt(cx);
            }
            Choice::Keep => {
                self.targets.resolve(true, cx);
                self.targets.retry(cx);
                self.attempt(cx);
            }
        }
    }
}

/// What a prompt button does.
#[derive(Debug, Clone, Copy)]
enum Choice {
    Stay,
    Discard,
    Reload,
    /// Keep my changes, or Retry for a failed write.
    Keep,
}

/// A prompt button: focus suffix, label and variant.
fn button(
    mcx: &crosshook_widgets::overlay::ModalCx,
    focus: &mut crosshook_widgets::focus::FocusLayer,
    (suffix, label, variant): (&str, &str, ButtonVariant),
    close: &Rc<Close>,
    choice: Choice,
    window: &mut Window,
    cx: &mut App,
) -> gpui::AnyElement {
    let close = close.clone();
    dialogs::button(
        mcx,
        focus,
        suffix,
        label,
        variant,
        true,
        move |_, cx| close.choose(choice, cx),
        window,
        cx,
    )
}

impl Shell {
    /// Guards the window's close (see the module docs).
    pub(super) fn install_close_guard(&self, window: &mut Window, cx: &mut Context<Self>) {
        let shell = cx.weak_entity();
        let handle = window.window_handle();
        let overlays = self.overlays().clone();
        let phase = Rc::new(Cell::new(Phase::Idle));
        window.on_window_should_close(cx, move |_, cx| {
            let Some(hero) = shell.upgrade().and_then(|s| s.read(cx).hero.clone()) else {
                return true;
            };
            if hero.read(cx).history_writing(cx) {
                return false;
            }
            match phase.get() {
                Phase::Settling => return false,
                Phase::Asking(id) if overlays.is_open(id, cx) => return false,
                Phase::Asking(_) | Phase::Idle => {}
            }
            let targets = Targets::of(&hero, cx);
            if !targets.must_wait(cx) {
                return true;
            }
            tracing::info!("window close waits for pending launch option and profile edits");
            let close = Rc::new(Close {
                targets: Rc::new(targets),
                overlays: overlays.clone(),
                phase: phase.clone(),
                window: handle,
            });
            close.attempt(cx);
            false
        });
    }
}

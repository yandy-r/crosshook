//! Closing the window over unsaved Hero edits (YAN-3234).
//!
//! The close waits for pending writes of the Hero's launch options, its
//! Trainer tab and its mounted profile editor ([`Targets`]), then closes. When a write cannot land (a
//! conflict with the file on disk, or a failed write), the close never drops
//! the edits silently and never hangs: it asks.
//!
//! - **Conflict.** Keep my changes (writes them over the newer file),
//!   Reload from disk (drops them for the file) or Discard and close.
//! - **Failed write.** Retry or Discard and close. This includes a write a
//!   record tab (Optimizations, MangoHud, Gamescope) rolled back: its draft
//!   shows the file again and only its chip's Retry holds the edit. A write that cannot run
//!   now (nothing failed to retry, such as a draft the autosave gates)
//!   offers only Discard and close.
//! - **Stay open** (the first focus, and Escape) keeps the window and the
//!   edits; the chip still offers Resolve or Retry, and the next close asks
//!   again.
//!
//! After Keep my changes, Reload or Retry the close runs again, so it
//! finishes once the choice lands, or asks again if it cannot. A close
//! requested while the writes settle starts a fresh attempt; only the newest
//! attempt acts on its answer, so a write whose answer never comes cannot
//! keep the window open for good. gpui keeps one close handler per window,
//! so this one covers every editor.

mod targets;

use std::cell::Cell;
use std::rc::Rc;

use crosshook_widgets::overlay::{DialogRole, DismissPolicy, ModalId, ModalSpec, Overlays};
use crosshook_widgets::text::one_line;
use crosshook_widgets::theme::styles::ButtonVariant;
use crosshook_widgets::theme::Theme;
use gpui::{AnyWindowHandle, App, Context, Window};

use super::Shell;
use crate::screens::profiles::dialogs;
use targets::Targets;

/// The prompt's title for a conflict.
const CONFLICT_TITLE: &str = "Profile changed on disk";
/// The prompt's title for a failed write.
const FAILED_TITLE: &str = "Changes not saved";
/// The prompt's title when nothing failed that Retry could run again.
const BLOCKED_TITLE: &str = "Changes cannot be saved now";

/// Where the window's close stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// No close is under way.
    Idle,
    /// Waiting for writes.
    Settling,
    /// The prompt is open.
    Asking(ModalId),
    /// Discard and close was chosen: waiting for the profile editor's
    /// running writes. Another close request closes at once.
    Discarding,
}

/// One window's close: what it waits for and where it stands.
struct Close {
    targets: Rc<Targets>,
    overlays: Overlays,
    phase: Rc<Cell<Phase>>,
    /// Bumped by every attempt: only the newest acts on its answer.
    attempts: Rc<Cell<u64>>,
    window: AnyWindowHandle,
}

impl Close {
    /// Waits for the writes, then closes the window or asks.
    fn attempt(self: &Rc<Self>, cx: &mut App) {
        self.phase.set(Phase::Settling);
        let attempt = self.attempts.get().wrapping_add(1);
        self.attempts.set(attempt);
        let close = self.clone();
        self.targets.settle_then(
            move |ok, cx| {
                if close.attempts.get() != attempt || close.phase.get() != Phase::Settling {
                    return;
                }
                if ok && close.targets.dirty(cx) {
                    // An edit landed while a later editor settled: write it too.
                    close.attempt(cx);
                } else if ok && !close.targets.failed(cx) {
                    // A failed write a record tab rolled back settles as written
                    // (its draft shows the file again) while its chip's Retry still
                    // holds the edit: that one asks too.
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
        let retryable = conflict || self.targets.failed(cx);
        let name = self.targets.profile_name(cx).map_or_else(
            || "This profile".to_owned(),
            |name| format!("‘{}’", one_line(&name, 80)),
        );
        let (title, body) = if conflict {
            (
                CONFLICT_TITLE,
                format!("{name} was changed outside this window while you had unsaved edits. Keep my changes writes them over the newer file; Reload from disk drops them for the file; Discard and close drops them. The window then closes."),
            )
        } else if retryable {
            (
                FAILED_TITLE,
                format!("Your latest edits to {name} could not be saved. Retry writes them again; Discard and close drops them. The window then closes."),
            )
        } else {
            (
                BLOCKED_TITLE,
                format!("Your latest edits to {name} cannot be saved yet; the status next to them says why. Stay open to finish them, or Discard and close to drop them."),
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
        } else if retryable {
            choices.push(("retry", "Retry", ButtonVariant::Primary, Choice::Retry));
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
        // Only the open prompt's first answer counts (a double press).
        let Phase::Asking(id) = self.phase.get() else {
            return;
        };
        self.overlays.close(id, cx);
        match choice {
            Choice::Stay => self.phase.set(Phase::Idle),
            Choice::Discard => {
                self.phase.set(Phase::Discarding);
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
            // Never resolves a conflict: one that opened meanwhile asks again.
            Choice::Retry => {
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
    /// Keep my changes: resolves conflicts with the edits, retries failed writes.
    Keep,
    /// Retries failed writes only.
    Retry,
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
        let attempts = Rc::new(Cell::new(0));
        window.on_window_should_close(cx, move |_, cx| {
            let Some(hero) = shell.upgrade().and_then(|s| s.read(cx).hero.clone()) else {
                return true;
            };
            if hero.read(cx).history_writing(cx) {
                return false;
            }
            match phase.get() {
                Phase::Discarding => return true,
                Phase::Asking(id) if overlays.is_open(id, cx) => return false,
                Phase::Idle | Phase::Settling | Phase::Asking(_) => {}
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
                attempts: attempts.clone(),
                window: handle,
            });
            close.attempt(cx);
            false
        });
    }
}

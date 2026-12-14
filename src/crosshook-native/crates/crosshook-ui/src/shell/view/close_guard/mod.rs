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
//! requested while the writes settle supersedes the previous attempt. Each
//! attempt has a deadline so a write that stalls opens the prompt. Choosing
//! Discard cancels queued edits and gives a running profile editor write a
//! bounded wait to finish. gpui keeps one close handler per window, so this
//! one covers every editor.
//!
//! A close requested while a configuration history write runs waits for it
//! and then runs again. A termination signal skips this guard; the window's
//! [exit flush](exit_flush) writes the same editors instead.

mod exit_flush;
mod targets;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use crosshook_widgets::overlay::{DialogRole, DismissPolicy, ModalId, ModalSpec, Overlays};
use crosshook_widgets::text::one_line;
use crosshook_widgets::theme::styles::ButtonVariant;
use crosshook_widgets::theme::Theme;
use futures_util::future::{select, Either};
use gpui::{AnyWindowHandle, App, Context, Entity, Subscription, Task, WeakEntity, Window};
use tokio::sync::oneshot;

use super::Shell;
use crate::screens::hero::HeroScreen;
use crate::screens::profiles::dialogs;
use targets::Targets;

/// The prompt's title for a conflict.
const CONFLICT_TITLE: &str = "Profile changed on disk";
/// The prompt's title for a failed write.
const FAILED_TITLE: &str = "Changes not saved";
/// The prompt's title when nothing failed that Retry could run again.
const BLOCKED_TITLE: &str = "Changes cannot be saved now";
const SLOW_TITLE: &str = "Changes are still saving";
const WRITE_WAIT: Duration = Duration::from_secs(5);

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
        let (answer, result) = oneshot::channel();
        let deadline = cx.background_executor().timer(WRITE_WAIT);
        let pending = Rc::downgrade(self);
        self.targets.settle_then(
            move || {
                pending
                    .upgrade()
                    .is_some_and(|close| close.is_settling(attempt))
            },
            move |ok, _| {
                let _ = answer.send(ok);
            },
            cx,
        );
        let close = self.clone();
        cx.spawn(async move |cx| {
            let result = wait_for_write(result, deadline).await;
            cx.update(|cx| close.settled(attempt, result, cx));
        })
        .detach();
    }

    fn is_settling(&self, attempt: u64) -> bool {
        self.attempts.get() == attempt && self.phase.get() == Phase::Settling
    }

    fn settled(self: &Rc<Self>, attempt: u64, result: Option<bool>, cx: &mut App) {
        if !self.is_settling(attempt) {
            return;
        }
        if result == Some(true) && self.targets.dirty(cx) {
            // An edit landed while another section settled: write it too.
            self.attempt(cx);
        } else if result == Some(true) && !self.targets.failed(cx) && !self.targets.blocked(cx) {
            // A record tab can roll back its draft after a failed write while
            // its chip's Retry still holds the edits.
            self.finish(cx);
        } else {
            self.ask(result.is_none(), cx);
        }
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
    fn ask(self: &Rc<Self>, timed_out: bool, cx: &mut App) {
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
        } else if timed_out {
            (
                SLOW_TITLE,
                format!("A save for {name} is taking longer than expected. Stay open to let it finish, or choose Discard and close to drop your queued edits."),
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
                let (answer, result) = oneshot::channel();
                let deadline = cx.background_executor().timer(WRITE_WAIT);
                self.targets.discard_then(
                    move |_| {
                        let _ = answer.send(());
                    },
                    cx,
                );
                let window = self.window;
                cx.spawn(async move |cx| {
                    let _ = wait_for_write(result, deadline).await;
                    cx.update(|cx| {
                        window
                            .update(cx, |_, window, _| window.remove_window())
                            .ok();
                    });
                })
                .detach();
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

/// Bounds the wait for an answer. The write stays owned by the editor.
async fn wait_for_write<T>(answer: oneshot::Receiver<T>, deadline: Task<()>) -> Option<T> {
    match select(answer, deadline).await {
        Either::Left((answer, _)) => answer.ok(),
        Either::Right(_) => None,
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

/// One window's close handler and the state it keeps between requests.
struct Guard {
    shell: WeakEntity<Shell>,
    overlays: Overlays,
    phase: Rc<Cell<Phase>>,
    attempts: Rc<Cell<u64>>,
    /// Observes the configuration history write a close waits for.
    history_wait: RefCell<Option<Subscription>>,
    window: AnyWindowHandle,
}

impl Guard {
    /// Whether the window may close now; `false` while it waits or asks.
    fn should_close(self: &Rc<Self>, cx: &mut App) -> bool {
        let Some(hero) = self.shell.upgrade().and_then(|s| s.read(cx).hero.clone()) else {
            return true;
        };
        if hero.read(cx).history_writing(cx) {
            self.close_after_history_write(&hero, cx);
            return false;
        }
        match self.phase.get() {
            Phase::Discarding => return true,
            Phase::Asking(id) if self.overlays.is_open(id, cx) => return false,
            Phase::Idle | Phase::Settling | Phase::Asking(_) => {}
        }
        let targets = Targets::of(&hero, cx);
        if !targets.must_wait(cx) {
            return true;
        }
        tracing::info!("window close waits for pending launch option and profile edits");
        let close = Rc::new(Close {
            targets: Rc::new(targets),
            overlays: self.overlays.clone(),
            phase: self.phase.clone(),
            attempts: self.attempts.clone(),
            window: self.window,
        });
        close.attempt(cx);
        false
    }

    /// Runs the close again once the configuration history write ends: the
    /// request is kept rather than refused. One wait per window; a repeated
    /// request while it runs adds nothing.
    fn close_after_history_write(self: &Rc<Self>, hero: &Entity<HeroScreen>, cx: &mut App) {
        if self.history_wait.borrow().is_some() {
            return;
        }
        let Some(panel) = hero.read(cx).history_panel(cx) else {
            return;
        };
        tracing::info!("window close waits for the configuration history write");
        let guard = Rc::downgrade(self);
        let subscription = cx.observe(&panel, move |panel, cx| {
            if panel.read(cx).is_writing() {
                return;
            }
            let Some(guard) = guard.upgrade() else {
                return;
            };
            // Dropped on the next turn, outside its own callback.
            let ended = guard.history_wait.borrow_mut().take();
            cx.defer(move |cx| {
                drop(ended);
                if guard.should_close(cx) {
                    guard
                        .window
                        .update(cx, |_, window, _| window.remove_window())
                        .ok();
                }
            });
        });
        *self.history_wait.borrow_mut() = Some(subscription);
    }
}

impl Shell {
    /// Guards the window's close (see the module docs).
    pub(super) fn install_close_guard(&self, window: &mut Window, cx: &mut Context<Self>) {
        exit_flush::register(cx.weak_entity(), cx);
        let guard = Rc::new(Guard {
            shell: cx.weak_entity(),
            overlays: self.overlays().clone(),
            phase: Rc::new(Cell::new(Phase::Idle)),
            attempts: Rc::new(Cell::new(0)),
            history_wait: RefCell::new(None),
            window: window.window_handle(),
        });
        window.on_window_should_close(cx, move |_, cx| guard.should_close(cx));
    }
}

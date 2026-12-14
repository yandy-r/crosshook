//! A termination signal (logout, `systemctl --user stop`) quits the loop
//! without a window close, so the close guard never runs (YAN-3339). This
//! flush writes the same [`Targets`] first: pending autosaves run now, the
//! wait is bounded by [`WRITE_WAIT`], and edits that could not land (a
//! conflict, a failed write, rows that need correction, or a stalled write)
//! are logged. Nothing can ask the user at this point.

use std::rc::Rc;

use gpui::{App, Entity, Task, WeakEntity};
use tokio::sync::oneshot;

use super::targets::Targets;
use super::{wait_for_write, WRITE_WAIT};
use crate::shell::view::Shell;

/// Registers the window's flush with the termination signal handler.
pub(super) fn register(shell: WeakEntity<Shell>, cx: &mut App) {
    crate::bridge::flush_on_termination(cx, move |cx| {
        let shell = shell.upgrade()?;
        Some(flush(&shell, cx))
    });
}

/// Writes the Hero's pending edits; the task ends once they settled or the
/// wait expired.
fn flush(shell: &Entity<Shell>, cx: &mut App) -> Task<()> {
    let Some(hero) = shell.read(cx).hero.clone() else {
        return Task::ready(());
    };
    let targets = Targets::of(&hero, cx);
    if !targets.must_wait(cx) {
        return Task::ready(());
    }
    tracing::info!("termination signal: writing pending launch option and profile edits");
    // The settle holds only weak references: this task keeps the editors.
    let targets = Rc::new(targets);
    let (answer, result) = oneshot::channel();
    let deadline = cx.background_executor().timer(WRITE_WAIT);
    targets.settle_then(
        || true,
        move |ok, _| {
            let _ = answer.send(ok);
        },
        cx,
    );
    cx.spawn(async move |cx| {
        let result = wait_for_write(result, deadline).await;
        cx.update(|cx| report(&targets, result, cx));
    })
}

/// Logs whether every edit landed, and why not.
fn report(targets: &Targets, result: Option<bool>, cx: &App) {
    let conflict = targets.conflict(cx);
    let failed = targets.failed(cx);
    let blocked = targets.blocked(cx);
    let unsaved = targets.dirty(cx);
    if result == Some(true) && !conflict && !failed && !blocked && !unsaved {
        tracing::info!("pending launch option and profile edits written before exit");
        return;
    }
    tracing::warn!(
        timed_out = result.is_none(),
        conflict,
        failed,
        blocked,
        unsaved,
        "launch option or profile edits could not be written before exit and are lost"
    );
}

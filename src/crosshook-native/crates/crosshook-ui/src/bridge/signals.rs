//! Turns `SIGINT`/`SIGTERM`/`SIGHUP` into a normal exit: the registered
//! [termination flushes](flush_on_termination) run first (each window writes
//! its pending profile edits, since a signal skips the window close guard),
//! then gpui's loop quits and `Started::finish` saves pending layout and pane
//! sizes and cancels jobs within its bounds. The handler only wakes a tokio
//! task; no work runs in signal context.

use futures_util::future::join_all;
use gpui::{App, Global, Task};
use tokio::signal::unix::{signal, Signal, SignalKind};

use super::gpui_tokio::Tokio;

/// Listeners for the termination signals. Installing them replaces the
/// default (terminate) disposition for the rest of the process.
struct Termination {
    interrupt: Signal,
    terminate: Signal,
    hangup: Signal,
}

impl Termination {
    fn install() -> std::io::Result<Self> {
        Ok(Self {
            interrupt: signal(SignalKind::interrupt())?,
            terminate: signal(SignalKind::terminate())?,
            hangup: signal(SignalKind::hangup())?,
        })
    }

    async fn recv(&mut self) -> &'static str {
        tokio::select! {
            _ = self.interrupt.recv() => "SIGINT",
            _ = self.terminate.recv() => "SIGTERM",
            _ = self.hangup.recv() => "SIGHUP",
        }
    }
}

/// A flush that runs before a termination signal quits the loop. It returns
/// `None` once its owner is gone (it is then dropped), otherwise a task that
/// ends when its writes landed or its own bound expired.
type TerminationFlush = Box<dyn Fn(&mut App) -> Option<Task<()>>>;

/// The flushes registered with [`flush_on_termination`].
#[derive(Default)]
struct TerminationFlushes(Vec<TerminationFlush>);

impl Global for TerminationFlushes {}

/// Registers `flush` to run when a termination signal arrives, before the
/// loop quits. The task it returns must bound its own wait: the quit waits
/// for every flush. Return `None` once the owner is gone.
pub fn flush_on_termination(cx: &mut App, flush: impl Fn(&mut App) -> Option<Task<()>> + 'static) {
    cx.default_global::<TerminationFlushes>()
        .0
        .push(Box::new(flush));
}

/// Starts every registered flush, drops those whose owner is gone, and
/// returns a task that ends once every started flush ended.
pub(crate) fn run_termination_flushes(cx: &mut App) -> Task<()> {
    let flushes = std::mem::take(&mut cx.default_global::<TerminationFlushes>().0);
    let mut kept = Vec::with_capacity(flushes.len());
    let mut running = Vec::with_capacity(flushes.len());
    for flush in flushes {
        if let Some(task) = flush(cx) {
            running.push(task);
            kept.push(flush);
        }
    }
    // A flush may have registered another meanwhile: keep both.
    let registry = &mut cx.default_global::<TerminationFlushes>().0;
    kept.append(registry);
    *registry = kept;
    if running.is_empty() {
        return Task::ready(());
    }
    cx.spawn(async move |_| {
        join_all(running).await;
    })
}

/// Quits the gpui loop on the first termination signal, after the
/// [termination flushes](flush_on_termination) ended. Later signals are
/// ignored while the flushes and the bounded shutdown run.
pub fn quit_on_termination(cx: &mut gpui::App) {
    let received = Tokio::spawn(cx, async {
        let mut termination = Termination::install()?;
        // tokio keeps a registered handler for the process lifetime, so later
        // signals are swallowed even after `termination` is dropped.
        Ok::<_, std::io::Error>(termination.recv().await)
    });
    cx.spawn(async move |cx| match received.await {
        Ok(Ok(name)) => {
            tracing::info!(signal = name, "termination signal received; exiting");
            let flushed = cx.update(run_termination_flushes);
            flushed.await;
            cx.update(|cx| cx.quit());
        }
        Ok(Err(error)) => tracing::warn!(%error, "termination signal handler not installed"),
        Err(error) => tracing::warn!(%error, "termination signal listener stopped"),
    })
    .detach();
}

#[cfg(test)]
#[allow(clippy::disallowed_methods)] // #[tokio::test] drives the runtime from a test thread, never a UI thread
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use gpui::TestAppContext;

    use super::{flush_on_termination, run_termination_flushes, Termination, TerminationFlushes};

    #[gpui::test]
    fn termination_flushes_run_together_and_ownerless_ones_are_dropped(cx: &mut TestAppContext) {
        let runs = Rc::new(Cell::new(0));
        let (release, released) = tokio::sync::oneshot::channel::<()>();
        cx.update(|cx| {
            let counted = runs.clone();
            let released = Rc::new(Cell::new(Some(released)));
            flush_on_termination(cx, move |cx| {
                counted.set(counted.get() + 1);
                let released = released.take();
                Some(cx.spawn(async move |_| {
                    if let Some(released) = released {
                        let _ = released.await;
                    }
                }))
            });
            // An owner that is gone: dropped from the registry.
            flush_on_termination(cx, |_| None);
        });
        let done = Rc::new(Cell::new(false));
        let flag = done.clone();
        cx.update(|cx| {
            let flushed = run_termination_flushes(cx);
            cx.spawn(async move |_| {
                flushed.await;
                flag.set(true);
            })
            .detach();
        });
        cx.run_until_parked();
        assert_eq!(runs.get(), 1);
        assert!(!done.get(), "the quit waits for a running flush");
        release.send(()).unwrap();
        cx.run_until_parked();
        assert!(done.get());
        let registered = cx.update(|cx| cx.global::<TerminationFlushes>().0.len());
        assert_eq!(registered, 1, "only the flush with an owner stays");
    }

    #[tokio::test]
    async fn termination_signals_are_caught_instead_of_killing_the_process() {
        let mut termination = Termination::install().expect("install signal listeners");
        // Without the listeners these would terminate the test process.
        for (signal, name) in [
            (libc::SIGHUP, "SIGHUP"),
            (libc::SIGTERM, "SIGTERM"),
            (libc::SIGINT, "SIGINT"),
        ] {
            // SAFETY: `raise` only delivers a signal to this thread; tokio's
            // handler records it and wakes the listener.
            assert_eq!(unsafe { libc::raise(signal) }, 0, "raise {name}");
            assert_eq!(termination.recv().await, name);
        }
    }
}

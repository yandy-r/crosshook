//! Turns `SIGINT`/`SIGTERM`/`SIGHUP` into a normal exit: gpui's loop quits,
//! then `Started::finish` saves pending layout and pane sizes and cancels jobs
//! within its bounds (as Classic does). The handler only wakes a tokio task;
//! no work runs in signal context.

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

/// Quits the gpui loop on the first termination signal. Later signals are
/// ignored while the bounded shutdown runs.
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
    use super::Termination;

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

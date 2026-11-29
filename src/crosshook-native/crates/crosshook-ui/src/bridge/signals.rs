//! Turns `SIGINT`/`SIGTERM`/`SIGHUP` into a normal exit: gpui's loop quits,
//! then `Started::finish` cancels jobs within its bound (as Classic does).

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

//! Single-instance activation for the native UI (YAN-1939): when a second
//! CrossHook launch finds this instance holding the lock, it asks over the
//! session bus (`org.freedesktop.Application.Activate`, owned since Phase B)
//! and this side raises the main window.
//!
//! The D-Bus side lives in `crosshook_app::instance_lock`: the
//! [`ActivationRelay`] buffers requests until [`install`] hands it a
//! [`GpuiActivation`]. That handler runs on the relay's blocking pool, so it
//! only queues the request on a bounded channel and waits, bounded by
//! [`RAISE_CONFIRM_TIMEOUT`], for the foreground task [`install`] spawned.
//! The task is event-driven (it awaits the channel; no timer or poll) and
//! answers only after [`raise`] ran on gpui's thread, so the second launch
//! is told "activated" once the window was actually raised — the same
//! contract Classic's `TauriActivation` implements.
//!
//! The launcher's `XDG_ACTIVATION_TOKEN` / `DESKTOP_STARTUP_ID` arrive in
//! the request, but gpui exposes no way to hand an externally created token
//! to the window system: `Window::activate_window` requests a fresh token
//! from the compositor without the second launch's input serial (the same
//! upstream gap that made OpenURI ship tokenless, YAN-2704; tracked for
//! the raise in YAN-2792). The token is therefore not forwarded;
//! its value is never logged. On compositors with focus-stealing prevention
//! the raise may only mark the window as demanding attention until gpui
//! exposes a token API.

use std::sync::mpsc as std_mpsc;
use std::time::Duration;

use crosshook_app::instance_lock::{ActivationHandler, ActivationRequest, ActivationStatus};
use gpui::App;
use tokio::sync::mpsc;

use super::call::EventSource;
use super::Session;

/// How long the handler waits for the foreground thread to confirm the
/// raise; well inside the 2 s activation budget of the second launch.
pub(crate) const RAISE_CONFIRM_TIMEOUT: Duration = Duration::from_secs(1);
/// Requests that may queue between the handler and the foreground task.
/// The relay admits at most 16 waiting callers, and each `Activate` runs
/// its handler sequentially, so this only absorbs bursts.
const JOBS_CAPACITY: usize = 16;

/// One activation queued for the foreground thread, with its reply slot.
pub(crate) struct ActivationJob {
    request: ActivationRequest,
    reply: std_mpsc::SyncSender<ActivationStatus>,
}

impl ActivationJob {
    /// The window-activation details from the second launch.
    pub(crate) fn request(&self) -> &ActivationRequest {
        &self.request
    }

    /// Answers the waiting handler; a dropped receiver (the handler timed
    /// out first) makes this a no-op.
    pub(crate) fn answer(self, status: ActivationStatus) {
        let _ = self.reply.send(status);
    }
}

/// The [`ActivationHandler`] installed on the bootstrapped app: queues each
/// request for the foreground task and waits for its answer.
struct GpuiActivation {
    sender: mpsc::Sender<ActivationJob>,
    confirm_timeout: Duration,
}

impl GpuiActivation {
    fn with_timeout(sender: mpsc::Sender<ActivationJob>, confirm_timeout: Duration) -> Self {
        Self {
            sender,
            confirm_timeout,
        }
    }
}

impl ActivationHandler for GpuiActivation {
    /// Runs on the relay's blocking pool, never gpui's thread: blocking on
    /// the reply channel here is the Classic handler's pattern, bounded by
    /// `confirm_timeout` so a wedged UI cannot hold the D-Bus reply past
    /// the second launch's budget.
    #[allow(
        clippy::disallowed_methods,
        reason = "blocking-pool handler thread, never the UI thread; mirrors Classic's handler"
    )]
    fn activate(&self, request: ActivationRequest) -> ActivationStatus {
        let (reply, receiver) = std_mpsc::sync_channel(1);
        let job = ActivationJob { request, reply };
        match self.sender.try_send(job) {
            Ok(()) => {}
            Err(mpsc::error::TrySendError::Full(_)) => {
                tracing::warn!("activation queue full; the raise was not attempted");
                return ActivationStatus::RaiseFailed;
            }
            Err(mpsc::error::TrySendError::Closed(_)) => {
                tracing::info!("activation refused: the UI is gone (shutting down)");
                return ActivationStatus::NoWindow;
            }
        }
        match receiver.recv_timeout(self.confirm_timeout) {
            Ok(status) => status,
            Err(error) => {
                tracing::warn!(%error, "window activation was not confirmed in time");
                ActivationStatus::RaiseFailed
            }
        }
    }
}

/// The receiving end [`install`] feeds to the foreground task.
pub(crate) struct ActivationJobs {
    receiver: mpsc::Receiver<ActivationJob>,
}

impl EventSource for ActivationJobs {
    type Item = ActivationJob;

    async fn next(&mut self) -> Option<ActivationJob> {
        self.receiver.recv().await
    }
}

/// Both ends of the activation queue.
fn channel() -> (GpuiActivation, ActivationJobs) {
    let (sender, receiver) = mpsc::channel(JOBS_CAPACITY);
    (
        GpuiActivation::with_timeout(sender, RAISE_CONFIRM_TIMEOUT),
        ActivationJobs { receiver },
    )
}

/// Raises the main window on gpui's thread and reports what happened.
///
/// The native UI owns one main window (every root view opens exactly one),
/// so the focused window wins and any other window is the fallback. The
/// request's startup id cannot be forwarded (module docs); only its
/// presence is logged.
pub(crate) fn raise(cx: &mut App, request: &ActivationRequest) -> ActivationStatus {
    if request.startup_id().is_some() {
        tracing::debug!("activation token not forwarded: gpui exposes no token API (YAN-2792)");
    }
    let Some(handle) = cx
        .active_window()
        .or_else(|| cx.windows().into_iter().next())
    else {
        tracing::info!("activation refused: no window to raise (shutting down)");
        return ActivationStatus::NoWindow;
    };
    match handle.update(cx, |_, window, _| window.activate_window()) {
        Ok(()) => {
            tracing::info!("activated by a second CrossHook launch");
            ActivationStatus::Activated
        }
        Err(error) => {
            tracing::warn!(%error, "activation refused: the main window is gone");
            ActivationStatus::NoWindow
        }
    }
}

/// Installs the activation handler on `session`'s app and spawns the
/// foreground task that raises the window for each request. Call once,
/// after the main window exists: requests that arrived earlier stay
/// buffered in the relay and the latest one is delivered here.
pub fn install(session: &Session, cx: &mut App) {
    let (handler, mut jobs) = channel();
    session.app().instance().set_activation_handler(handler);
    cx.spawn(async move |cx| {
        while let Some(job) = jobs.next().await {
            let status = cx.update(|cx| raise(cx, job.request()));
            job.answer(status);
        }
    })
    .detach();
}

#[cfg(test)]
#[path = "activation_tests.rs"]
mod tests;

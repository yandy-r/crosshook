//! Running work off gpui's foreground thread and applying the result to a
//! view, gpui's counterpart of iced's `Task::perform(fut, Msg)`.
//!
//! The future handed to [`call`] is only *awaited* on the foreground thread;
//! the work itself runs on the app's tokio runtime ([`super::Session::run`]
//! wraps `App::spawn`). Awaiting registers a waker and costs nothing while the
//! work runs, so no polling or timer is involved.

use std::future::Future;
use std::pin::Pin;

use gpui::{Context, Task};

use super::stall;

/// A boxed future polled on gpui's foreground thread.
pub type LocalFuture<T> = Pin<Box<dyn Future<Output = T>>>;

/// Awaits `work` and applies its output to the view with `apply`. Returns the
/// gpui task: keep it to cancel the delivery when the view drops it, or
/// `detach` it. Nothing is applied once the view is gone.
pub fn call<V, T>(
    cx: &mut Context<V>,
    work: impl Future<Output = T> + 'static,
    apply: impl FnOnce(&mut V, T, &mut Context<V>) + 'static,
) -> Task<()>
where
    V: 'static,
    T: 'static,
{
    cx.spawn(async move |view, cx| {
        let output = work.await;
        // An error only means the view was released; the result is moot.
        let _ = view.update(cx, |view, cx| {
            stall::time_update(std::any::type_name::<V>(), || apply(view, output, cx));
        });
    })
}

/// A source of events awaited on the foreground thread: job and launch-session
/// streams, the app event bus, or a test channel. Receiving must not block;
/// every implementation awaits a channel.
pub trait EventSource: 'static {
    /// One event.
    type Item: 'static;
    /// The next event, or `None` once the stream ended.
    fn next(&mut self) -> impl Future<Output = Option<Self::Item>>;
}

/// Feeds every event of `source` to the view with `on_event` until the stream
/// ends or the view is released. Event-driven: the task sleeps between events.
/// Job and session streams end after their terminal event (`Finished`,
/// `Exited`); remove the id from its [`super::Keyed`] then, so a later
/// re-attach under the same id can start.
pub fn stream<V, S>(
    cx: &mut Context<V>,
    mut source: S,
    mut on_event: impl FnMut(&mut V, S::Item, &mut Context<V>) + 'static,
) -> Task<()>
where
    V: 'static,
    S: EventSource,
{
    cx.spawn(async move |view, cx| {
        while let Some(event) = source.next().await {
            if view
                .update(cx, |view, cx| {
                    stall::time_update(std::any::type_name::<V>(), || on_event(view, event, cx));
                })
                .is_err()
            {
                break;
            }
        }
    })
}

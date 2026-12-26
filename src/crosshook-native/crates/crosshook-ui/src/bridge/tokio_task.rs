//! Runs a future on the shared tokio runtime and awaits it as a gpui [`Task`].

use std::future::Future;

use gpui::{App, AppContext as _, Global, Task};
use tokio::runtime::Handle;
use tokio::task::JoinError;
use tokio_util::task::AbortOnDropHandle;

/// The runtime handle [`spawn`] uses.
struct TokioHandle(Handle);

impl Global for TokioHandle {}

/// Stores the handle of the runtime `crosshook-ui` owns. Call before [`spawn`].
pub(super) fn init_from_handle(cx: &mut App, handle: Handle) {
    cx.set_global(TokioHandle(handle));
}

/// Spawns `future` on tokio. Dropping the returned task aborts it.
pub(super) fn spawn<R: Send + 'static>(
    cx: &App,
    future: impl Future<Output = R> + Send + 'static,
) -> Task<Result<R, JoinError>> {
    let handle = AbortOnDropHandle::new(cx.global::<TokioHandle>().0.spawn(future));
    cx.background_spawn(handle)
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::time::Duration;

    use gpui::TestAppContext;
    use tokio::sync::oneshot;

    use super::{init_from_handle, spawn};
    use crate::bridge::runtime;

    const LIMIT: Duration = Duration::from_secs(5);

    #[gpui::test]
    async fn the_task_resolves_to_the_output_of_the_tokio_future(cx: &mut TestAppContext) {
        cx.executor().allow_parking();
        let runtime = runtime::build().unwrap();
        cx.update(|cx| init_from_handle(cx, runtime.handle().clone()));

        let task = cx.update(|cx| {
            spawn(cx, async {
                // Panics off a tokio runtime.
                tokio::time::sleep(Duration::from_millis(1)).await;
                7
            })
        });

        assert_eq!(task.await.unwrap(), 7);
    }

    #[gpui::test]
    fn dropping_the_task_aborts_the_tokio_future(cx: &mut TestAppContext) {
        let runtime = runtime::build().unwrap();
        cx.update(|cx| init_from_handle(cx, runtime.handle().clone()));
        let (started, has_started) = mpsc::channel();
        // Dropped with the future, which never ends by itself.
        let (alive, mut aborted) = oneshot::channel::<()>();

        let task = cx.update(|cx| {
            spawn(cx, async move {
                let _alive = alive;
                started.send(()).unwrap();
                std::future::pending::<()>().await;
            })
        });
        has_started.recv_timeout(LIMIT).unwrap();
        cx.run_until_parked();
        assert_eq!(
            aborted.try_recv(),
            Err(oneshot::error::TryRecvError::Empty),
            "the future runs while the task is held"
        );

        drop(task);
        cx.run_until_parked();

        let ended = gpui::block_on(async {
            let _runtime = runtime.enter();
            tokio::time::timeout(LIMIT, aborted).await
        });
        assert!(ended.expect("the future was not aborted").is_err());
    }
}

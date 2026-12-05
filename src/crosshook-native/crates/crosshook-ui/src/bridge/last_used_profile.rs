//! One queue shared by the Library and Hero, so their settings writes follow selection order.

use crosshook_app::services::SettingsService;
use tokio::sync::{mpsc, oneshot};

enum Request {
    Record(String),
    Flush(oneshot::Sender<()>),
}

#[derive(Clone)]
pub(super) struct LastUsedProfileWriter(mpsc::UnboundedSender<Request>);

impl LastUsedProfileWriter {
    pub(super) fn spawn(settings: SettingsService, handle: &tokio::runtime::Handle) -> Self {
        let (requests, mut queue) = mpsc::unbounded_channel();
        handle.spawn(async move {
            while let Some(request) = queue.recv().await {
                super::runtime::assert_off_ui_thread();
                match request {
                    Request::Record(name) => {
                        if let Err(error) = settings.record_last_used_profile(name).await {
                            tracing::warn!(%error, "last-used profile could not be saved");
                        }
                    }
                    Request::Flush(ack) => {
                        let _ = ack.send(());
                    }
                }
            }
        });
        Self(requests)
    }

    pub(super) fn record(&self, name: String) {
        if self.0.send(Request::Record(name)).is_err() {
            tracing::warn!("last-used profile could not be queued for saving");
        }
    }

    pub(super) async fn flush(&self) {
        let (ack, answer) = oneshot::channel();
        if self.0.send(Request::Flush(ack)).is_ok() {
            let _ = answer.await;
        }
    }
}

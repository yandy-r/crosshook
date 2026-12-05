//! Cancelling a cover lookup (YAN-2685): a lookup cancelled before it starts
//! never downloads, one cancelled mid-download drops the download future and
//! reports `Cancelled`, and an uncancelled token leaves the cache-first
//! lookup unchanged.

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

use crosshook_core::game_images::GameImageType;
use crosshook_core::metadata::MetadataStore;
use crosshook_core::settings::SettingsStore;
use tokio_util::sync::CancellationToken;

use super::super::super::metadata::{fetch_art_with, KeyPolicy};
use super::super::helpers::service;
use super::{counting_download, cover_row, FRESH};
use crate::AppErrorKind;

/// A download that never finishes and records when it is dropped.
struct Hanging(Arc<AtomicBool>);

impl Future for Hanging {
    type Output = Result<Option<String>, String>;

    fn poll(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<Self::Output> {
        Poll::Pending
    }
}

impl Drop for Hanging {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

/// Default settings: online and keyless, so the shared lookup downloads.
fn online_settings(root: &std::path::Path) -> SettingsStore {
    SettingsStore::with_base_path(root.join("settings"))
}

#[tokio::test]
async fn a_download_cancelled_midway_is_dropped_and_reports_cancelled() {
    let temp = tempfile::tempdir().unwrap();
    let dropped = Arc::new(AtomicBool::new(false));
    let (started_tx, started_rx) = tokio::sync::oneshot::channel();
    let cancel = CancellationToken::new();
    let flag = Arc::clone(&dropped);
    let lookup = tokio::spawn(fetch_art_with(
        MetadataStore::disabled(),
        online_settings(temp.path()),
        "220".into(),
        GameImageType::Cover,
        KeyPolicy::CdnWithoutKey,
        cancel.clone(),
        move |_, _, _, _| {
            let _ = started_tx.send(());
            Hanging(flag)
        },
    ));
    started_rx.await.expect("the download started");
    assert!(!dropped.load(Ordering::SeqCst));
    cancel.cancel();
    let result = tokio::time::timeout(Duration::from_secs(5), lookup)
        .await
        .expect("cancelling ends the lookup")
        .unwrap();
    assert_eq!(result.unwrap_err().kind(), AppErrorKind::Cancelled);
    assert!(
        dropped.load(Ordering::SeqCst),
        "the download future was dropped"
    );
}

#[tokio::test]
async fn a_lookup_cancelled_before_it_starts_never_downloads() {
    let temp = tempfile::tempdir().unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let cancel = CancellationToken::new();
    cancel.cancel();
    let result = fetch_art_with(
        MetadataStore::disabled(),
        online_settings(temp.path()),
        "220".into(),
        GameImageType::Cover,
        KeyPolicy::CdnWithoutKey,
        cancel,
        counting_download(&calls),
    )
    .await;
    assert_eq!(result.unwrap_err().kind(), AppErrorKind::Cancelled);
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

/// The public cancellable lookup: an uncancelled token returns the cached
/// file, a cancelled one returns `Cancelled`.
#[tokio::test]
async fn the_public_cancellable_lookup_honours_its_token() {
    let temp = tempfile::tempdir().unwrap();
    let metadata = MetadataStore::open_in_memory().unwrap();
    let cached = cover_row(&metadata, temp.path(), "fresh.png", FRESH, true);
    let steam = service(temp.path(), metadata);

    let result = steam
        .fetch_cover_art_cancellable("220".into(), None, CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(result, cached);

    let cancel = CancellationToken::new();
    cancel.cancel();
    let error = steam
        .fetch_cover_art_cancellable("220".into(), None, cancel)
        .await
        .unwrap_err();
    assert_eq!(error.kind(), AppErrorKind::Cancelled);
}

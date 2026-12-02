//! Result ownership of the batch job over the shared take-once owner: a
//! dropped awaitable waiter leaks neither a result nor a job, and untaken
//! results stay bounded without evicting a kept one.

use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;

use super::helpers::{imported_event, Harness};
use crate::jobs::{JobEventKind, JobId, JobKey, Outcome, TakeOnceResults};
use crate::services::lutris::batch::IMPORT_RESULT_UNAVAILABLE;
use crate::services::lutris::LUTRIS_IMPORT_JOB_KEY;
use crate::services::profiles::ProfileWriter;

/// Parks a commit that holds the writer lock until the returned sender is
/// used once; resolves once the lock is held.
async fn hold_writer(writer: &ProfileWriter) -> (mpsc::Sender<()>, tokio::task::JoinHandle<()>) {
    let (release, release_rx) = mpsc::channel();
    let (held_tx, held_rx) = tokio::sync::oneshot::channel();
    let holder = tokio::spawn({
        let writer = writer.clone();
        async move { writer.hold_write_lock(release_rx, held_tx).await }
    });
    held_rx.await.unwrap();
    (release, holder)
}

#[tokio::test(flavor = "current_thread")]
async fn a_dropped_import_profiles_waiter_leaks_neither_result_nor_job() {
    let mut harness = Harness::new();
    let library = harness.lutris_library();
    let entries = harness
        .service
        .prepare_import(Some(library))
        .await
        .unwrap()
        .entries;
    // The batch parks behind the writer lock: its commit cannot complete.
    let (release, holder) = hold_writer(&harness.writer).await;

    let service = harness.service.clone();
    let waiter = tokio::spawn(async move { service.import_profiles(entries).await });
    // One yield runs the waiter up to its first await: the batch is started
    // and waiting at the lock.
    tokio::task::yield_now().await;
    assert_eq!(harness.jobs.job_counts(), (1, 0));
    assert!(harness
        .jobs
        .is_key_held(&JobKey::new(LUTRIS_IMPORT_JOB_KEY)));

    waiter.abort();
    assert!(waiter.await.unwrap_err().is_cancelled());
    // Dropping the waiter abandons the batch; it keeps running, nothing cancels it.
    assert_eq!(harness.jobs.job_counts(), (1, 0));

    release.send(()).unwrap();
    tokio::time::timeout(Duration::from_secs(5), holder)
        .await
        .unwrap()
        .unwrap();
    // The batch completes behind the released lock; the waiter's reaper, which
    // waited for `Finished`, then reaps it.
    tokio::time::timeout(Duration::from_secs(5), async {
        while harness.jobs.job_counts() != (0, 0) {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert!(
        harness.profiles.profile_exists("sample-game"),
        "the abandoned batch still completed"
    );
    assert!(harness.service.import_results.is_empty());
    assert_eq!(
        harness.next_event().await,
        Some(imported_event(&["sample-game"]))
    );
}

/// Starts a batch, drops its run without consuming it and waits for the job
/// to finish unreaped, so its result stays takeable by id.
async fn start_unreaped(harness: &mut Harness, library: &Path) -> JobId {
    let entries = harness
        .service
        .prepare_import(Some(library.to_path_buf()))
        .await
        .unwrap()
        .entries;
    let run = harness.service.start_import(entries).unwrap();
    let id = run.job_id().clone();
    let mut events = harness.jobs.subscribe(&id).unwrap();
    drop(run);
    while let Some(event) = events.recv().await {
        if let JobEventKind::Finished(outcome) = event.kind {
            assert_eq!(outcome, Outcome::Succeeded);
            break;
        }
    }
    id
}

#[tokio::test]
async fn untaken_results_are_bounded_and_a_new_batch_keeps_the_previous_ones() {
    let mut harness = Harness::new();
    harness.service.import_results = TakeOnceResults::with_retention(IMPORT_RESULT_UNAVAILABLE, 2);
    let library = harness.lutris_library();

    let first = start_unreaped(&mut harness, &library).await;
    let second_id = start_unreaped(&mut harness, &library).await;
    // A new batch never evicts a kept result.
    assert_eq!(harness.service.import_results.len(), 2);

    let third_id = start_unreaped(&mut harness, &library).await;
    // Beyond the bound the oldest untaken result is dropped, not the newest;
    // its job is still known to the registry, so it reports no result.
    assert_eq!(harness.service.import_results.len(), 2);
    assert_eq!(harness.service.import_result(&first).unwrap(), None);

    let second = harness
        .service
        .import_result(&second_id)
        .unwrap()
        .expect("the previous batch's result is kept");
    let third = harness
        .service
        .import_result(&third_id)
        .unwrap()
        .expect("the latest batch's result is kept");
    assert_eq!(
        second.results[0].profile_name.as_deref(),
        Some("sample-game-2")
    );
    assert_eq!(
        third.results[0].profile_name.as_deref(),
        Some("sample-game-3")
    );
    assert!(harness.service.import_results.is_empty());

    for id in [first, second_id, third_id] {
        harness.jobs.reap(&id).unwrap();
    }
    assert_eq!(harness.jobs.job_counts(), (0, 0));
}

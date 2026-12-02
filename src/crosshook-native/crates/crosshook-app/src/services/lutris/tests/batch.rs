//! The supervised batch job: typed per-entry progress before completion, one
//! aggregated `Imported` event, take-once results and the exclusive start.

use crosshook_core::profile::{
    GameProfile, LutrisImportEntry, LutrisImportOutcome, LutrisImportProgress,
};

use super::helpers::{imported_event, write_game_config, Harness};
use crate::jobs::{JobEventKind, JobId, JobKey, JobProgress, Outcome};
use crate::log_tail::LogBatch;
use crate::services::lutris::{
    LutrisImportEvent, LutrisImportRun, LUTRIS_IMPORT_JOB_KEY, LUTRIS_IMPORT_JOB_KIND,
};
use crate::{AppErrorKind, AppEvent, ProfileChangeReason};

/// Drains `run` to its end: every entry report (in order), every log line,
/// then the outcome. Asserts `Finished` is last and nothing follows it.
async fn drain(run: &mut LutrisImportRun) -> (Vec<LutrisImportProgress>, Vec<String>, Outcome) {
    let mut entries = Vec::new();
    let mut logs = Vec::new();
    let mut finished = None;
    while let Some(event) = run.next().await {
        assert!(finished.is_none(), "no event follows Finished");
        match event {
            LutrisImportEvent::Entry(progress) => entries.push(progress),
            LutrisImportEvent::Log(LogBatch::Lines(lines)) => logs.extend(lines),
            LutrisImportEvent::Log(LogBatch::Dropped { .. } | LogBatch::Truncated { .. }) => {
                panic!("an unbounded stream must not lag or truncate")
            }
            LutrisImportEvent::Finished(outcome) => finished = Some(outcome),
        }
    }
    let finished = finished.expect("the stream ends with Finished");
    assert_eq!(run.next().await, None, "a finished run yields nothing more");
    (entries, logs, finished)
}

/// A non-importable entry named `name`, mapped like `template`.
fn disabled_entry(name: &str, source: &str, template: &LutrisImportEntry) -> LutrisImportEntry {
    LutrisImportEntry {
        source_path: source.into(),
        suggested_name: name.to_string(),
        game_name: name.to_string(),
        runner: template.runner.clone(),
        mapped: GameProfile::default(),
        warnings: Vec::new(),
        importable: false,
    }
}

#[tokio::test]
async fn batch_reports_each_entry_before_finishing_with_one_event_and_a_take_once_result() {
    let mut harness = Harness::new();
    let library = harness.lutris_library();
    write_game_config(&library, "other-game", "Other Game");
    let previewed = harness
        .service
        .prepare_import(Some(library.clone()))
        .await
        .unwrap()
        .entries;
    let disabled_path = library.join("games").join("disabled.yml");
    let mut entries = previewed.clone();
    entries.push(disabled_entry(
        "disabled",
        disabled_path.to_str().unwrap(),
        &previewed[0],
    ));

    let mut run = harness.service.start_import(entries).unwrap();
    let id = run.job_id().clone();
    let (progress, logs, outcome) = drain(&mut run).await;

    assert_eq!(outcome, Outcome::Succeeded);
    assert_eq!(progress.len(), 3);
    assert_eq!(
        progress.iter().map(|entry| entry.index).collect::<Vec<_>>(),
        [0, 1, 2]
    );
    assert!(progress.iter().all(|entry| entry.total == 3));
    let imported: Vec<&str> = progress
        .iter()
        .filter(|entry| entry.outcome == LutrisImportOutcome::Imported)
        .map(|entry| entry.profile_name.as_deref().unwrap())
        .collect();
    assert_eq!(imported, ["other-game", "sample-game"]);
    assert_eq!(progress[2].outcome, LutrisImportOutcome::Skipped);
    assert_eq!(progress[2].profile_name, None);
    assert_eq!(progress[2].source_path, disabled_path);
    assert_eq!(progress[2].suggested_name, "disabled");
    assert_eq!(
        logs,
        ["Lutris import finished: 2 imported, 1 skipped, 0 failed"]
    );

    // The aggregated event was published before the batch completed.
    let AppEvent::ProfilesChanged {
        reason: ProfileChangeReason::Imported,
        names: mut event_names,
        origin: None,
    } = harness.next_event().await.expect("one Imported event")
    else {
        panic!("expected an Imported event");
    };
    event_names.sort();
    assert_eq!(event_names, ["other-game", "sample-game"]);
    assert_eq!(harness.next_event().await, None);
    assert_eq!(harness.profiles.list().unwrap().len(), 2);

    let result = harness
        .service
        .import_result(&id)
        .unwrap()
        .expect("a succeeded batch stores its result");
    assert_eq!(result.imported_count, 2);
    assert_eq!(result.skipped_count, 1);
    assert_eq!(result.failed_count, 0);
    assert_eq!(
        result
            .results
            .iter()
            .map(|entry| entry.outcome)
            .collect::<Vec<_>>(),
        [
            LutrisImportOutcome::Imported,
            LutrisImportOutcome::Imported,
            LutrisImportOutcome::Skipped
        ]
    );
    // Taken once; the run reaped the job, so the id is unknown afterwards.
    assert_eq!(
        harness.service.import_result(&id).unwrap_err().kind(),
        AppErrorKind::NotFound
    );
    assert_eq!(harness.jobs.job_counts(), (0, 0));
}

#[tokio::test]
async fn an_invalid_name_fails_its_entry_without_breaking_the_batch() {
    let mut harness = Harness::new();
    let library = harness.lutris_library();
    let previewed = harness
        .service
        .prepare_import(Some(library.clone()))
        .await
        .unwrap()
        .entries;
    let mut entries = previewed.clone();
    let mut invalid = previewed[0].clone();
    invalid.suggested_name = "../escape".to_string();
    entries.push(invalid);
    entries.push(disabled_entry(
        "disabled",
        "/lutris/games/disabled.yml",
        &previewed[0],
    ));

    let mut run = harness.service.start_import(entries).unwrap();
    let (progress, _, outcome) = drain(&mut run).await;

    assert_eq!(
        outcome,
        Outcome::Succeeded,
        "a failed entry is not a failed batch"
    );
    assert_eq!(progress[1].outcome, LutrisImportOutcome::Failed);
    assert_eq!(progress[1].profile_name, None);
    assert_eq!(progress[1].suggested_name, "../escape");
    assert_eq!(
        progress[1].error.as_deref(),
        Some("invalid profile name: ../escape")
    );
    assert_eq!(progress[2].outcome, LutrisImportOutcome::Skipped);
    assert!(harness.profiles.profile_exists("sample-game"));
    assert_eq!(harness.profiles.list().unwrap(), ["sample-game"]);
    assert_eq!(
        harness.next_event().await,
        Some(imported_event(&["sample-game"]))
    );
    assert_eq!(harness.next_event().await, None);
}

#[tokio::test]
async fn an_empty_batch_completes_without_reports_or_event() {
    let mut harness = Harness::new();

    let mut run = harness.service.start_import(Vec::new()).unwrap();
    let id = run.job_id().clone();
    let (progress, _, outcome) = drain(&mut run).await;

    assert_eq!(outcome, Outcome::Succeeded);
    assert!(progress.is_empty());
    assert_eq!(harness.next_event().await, None);
    let result = harness.service.import_result(&id).unwrap().unwrap();
    assert!(result.results.is_empty());
}

#[tokio::test(flavor = "current_thread")]
async fn a_second_batch_while_one_runs_conflicts_and_publishes_nothing() {
    let mut harness = Harness::new();
    let library = harness.lutris_library();
    write_game_config(&library, "other-game", "Other Game");
    // Both selections come from the same preview; the second would write
    // `sample-game-2` and `other-game-2` if it ran.
    let entries = || async {
        harness
            .service
            .prepare_import(Some(library.clone()))
            .await
            .unwrap()
            .entries
    };
    let first_entries = entries().await;
    let second_entries = entries().await;

    let mut first = harness.service.start_import(first_entries).unwrap();
    let first_id = first.job_id().clone();
    assert!(harness
        .jobs
        .is_key_held(&JobKey::new(LUTRIS_IMPORT_JOB_KEY)));

    let conflict = harness
        .service
        .start_import(second_entries.clone())
        .err()
        .expect("a batch that cannot start conflicts");
    assert_eq!(conflict.kind(), AppErrorKind::Conflict);
    assert_eq!(conflict.message(), "a Lutris import is already running");
    assert_eq!(harness.jobs.job_counts(), (1, 0), "nothing spawned");

    let (progress, _, outcome) = drain(&mut first).await;
    assert_eq!(outcome, Outcome::Succeeded);
    assert_eq!(progress.len(), 2);
    assert_eq!(harness.profiles.list().unwrap().len(), 2);
    assert!(!harness.profiles.profile_exists("sample-game-2"));
    // Exactly the first batch's event: the rejected start published nothing.
    let AppEvent::ProfilesChanged { names, .. } = harness.next_event().await.unwrap() else {
        panic!("expected the first batch's event");
    };
    assert_eq!(names.len(), 2);
    assert_eq!(harness.next_event().await, None);
    assert!(harness.service.import_result(&first_id).unwrap().is_some());

    // The key is released with the first batch, so the same selection now starts.
    let mut second = harness.service.start_import(second_entries).unwrap();
    let (progress, _, outcome) = drain(&mut second).await;
    assert_eq!(outcome, Outcome::Succeeded);
    assert_eq!(progress.len(), 2);
    assert!(harness.profiles.profile_exists("sample-game-2"));
}

#[tokio::test]
async fn the_batch_holds_the_exclusive_lutris_import_key() {
    let harness = Harness::new();
    let library = harness.lutris_library();
    let entries = harness
        .service
        .prepare_import(Some(library))
        .await
        .unwrap()
        .entries;
    let spec = || {
        crate::jobs::JobSpec::new(LUTRIS_IMPORT_JOB_KIND)
            .with_key(JobKey::new(LUTRIS_IMPORT_JOB_KEY))
    };
    let held = harness
        .jobs
        .start(spec(), |ctx| async move {
            ctx.cancelled().await;
            Outcome::Cancelled
        })
        .unwrap();

    let conflict = harness
        .service
        .start_import(entries.clone())
        .err()
        .expect("a batch behind a held key conflicts");
    assert_eq!(conflict.kind(), AppErrorKind::Conflict);
    assert_eq!(harness.jobs.job_counts(), (1, 0));
    assert!(harness.service.import_results.is_empty());
    assert!(
        harness.profiles.list().unwrap().is_empty(),
        "nothing is written"
    );

    let held_id = held.id().clone();
    held.cancel();
    let mut held_events = held.into_events();
    while let Some(event) = held_events.recv().await {
        if let JobEventKind::Finished(outcome) = event.kind {
            assert_eq!(outcome, Outcome::Cancelled);
            break;
        }
    }
    harness.jobs.reap(&held_id).unwrap();

    let mut run = harness.service.start_import(entries).unwrap();
    assert_eq!(drain(&mut run).await.2, Outcome::Succeeded);
}

#[tokio::test]
async fn classic_import_profiles_awaits_the_batch_and_reaps_it() {
    let mut harness = Harness::new();
    let library = harness.lutris_library();
    let entries = harness
        .service
        .prepare_import(Some(library))
        .await
        .unwrap()
        .entries;

    let result = harness.service.import_profiles(entries).await.unwrap();

    assert_eq!(result.imported_count, 1);
    assert_eq!(
        result.results[0].profile_name.as_deref(),
        Some("sample-game")
    );
    assert_eq!(
        harness.next_event().await,
        Some(imported_event(&["sample-game"]))
    );
    assert_eq!(harness.next_event().await, None);
    assert_eq!(
        harness.jobs.job_counts(),
        (0, 0),
        "the waiter reaps its job"
    );
    assert!(harness.service.import_results.is_empty());
}

#[tokio::test(flavor = "current_thread")]
async fn generic_job_progress_is_published_on_the_registry_channel() {
    let harness = Harness::new();
    let library = harness.lutris_library();
    write_game_config(&library, "other-game", "Other Game");
    let entries = harness
        .service
        .prepare_import(Some(library))
        .await
        .unwrap()
        .entries;
    let mut run = harness.service.start_import(entries).unwrap();
    // Subscribed before the job ran on this single-threaded runtime.
    let mut generic = harness.jobs.subscribe(run.job_id()).unwrap();

    let (progress, _, _) = drain(&mut run).await;
    assert_eq!(progress.len(), 2);

    let mut reports = Vec::new();
    let mut logs = 0;
    let mut finished = None;
    while let Some(event) = generic.recv().await {
        match event.kind {
            JobEventKind::Progress(progress) => reports.push(progress),
            JobEventKind::Log(_) => logs += 1,
            JobEventKind::Finished(outcome) => {
                finished = Some(outcome);
                break;
            }
        }
    }
    assert_eq!(
        reports
            .iter()
            .map(|report: &JobProgress| (report.current, report.total))
            .collect::<Vec<_>>(),
        [(1, Some(2)), (2, Some(2))]
    );
    assert_eq!(reports[0].message.as_deref(), Some("Lutris entry imported"));
    assert_eq!(logs, 1);
    assert_eq!(finished, Some(Outcome::Succeeded));
}

#[tokio::test(flavor = "current_thread")]
async fn a_dropped_run_leaves_the_batch_running_and_its_result_untaken() {
    let harness = Harness::new();
    let library = harness.lutris_library();
    let entries = harness
        .service
        .prepare_import(Some(library))
        .await
        .unwrap()
        .entries;
    let run = harness.service.start_import(entries).unwrap();
    let id: JobId = run.job_id().clone();

    drop(run);
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while harness.jobs.job_counts() != (0, 1) {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();

    assert!(harness.profiles.profile_exists("sample-game"));
    let result = harness
        .service
        .import_result(&id)
        .unwrap()
        .expect("the result survives the dropped run until taken");
    assert_eq!(result.imported_count, 1);
    harness.jobs.reap(&id).unwrap();
    assert_eq!(harness.jobs.job_counts(), (0, 0));
}

//! Owned installer runs ([`InstallService::start_owned`]): the review result
//! after the logs, the owner-checked cancel before and after the spawn and
//! its sweep, the owner and prefix conflicts, and slot release on every
//! error path.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use super::super::{InstallCompletion, InstallService};
use super::Fixture;
use crate::jobs::{processes_using_prefix, unusable_log_dir, JobRegistry};
use crate::log_tail::LogBatch;
use crate::services::process::owner::MSG_OWNER_BUSY;
use crate::services::process::test_support::EscapeeFiles;
use crate::services::process::{JobOwner, ProcessRun, RunEvent, MSG_PREFIX_BUSY};
use crate::AppErrorKind;

/// Collects log lines until `Finished`; returns them with the completion.
async fn collect(run: &mut ProcessRun<InstallCompletion>) -> (Vec<String>, InstallCompletion) {
    let mut lines = Vec::new();
    loop {
        match run.next().await.expect("Finished before the stream ends") {
            RunEvent::Log(LogBatch::Lines(batch)) => lines.extend(batch),
            RunEvent::Log(_) => {}
            RunEvent::Finished(completion) => {
                return (lines, completion.expect("the job sent a completion"));
            }
        }
    }
}

/// Collects log lines until `expected` arrived; panics when the run finishes
/// first. The lines before it are returned.
async fn until_line(run: &mut ProcessRun<InstallCompletion>, expected: &str) -> Vec<String> {
    let mut lines = Vec::new();
    loop {
        match run.next().await.expect("run ended early") {
            RunEvent::Log(LogBatch::Lines(batch)) => {
                let found = batch.iter().any(|line| line == expected);
                lines.extend(batch);
                if found {
                    return lines;
                }
            }
            RunEvent::Log(_) => {}
            RunEvent::Finished(_) => panic!("run finished before {expected:?}"),
        }
    }
}

/// The installer blocks on the gate after `before`; nobody opens the gate
/// unless the test does.
fn gated(before: &str) -> String {
    format!("{before}\necho waiting\nread x < '@GATE@'\necho done\nexit 0")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn owned_success_preserves_the_review_result_after_the_logs() {
    // The runner lays down the game executable inside the provisioned
    // prefix, like a real installer.
    let fixture = Fixture::new(
        "[ \"$WINEPREFIX\" = '@PREFIX@' ] || exit 12\n\
         [ -d '@PREFIX@' ] || exit 13\n\
         echo installing\n\
         mkdir -p \"$WINEPREFIX/drive_c/Games/X\"\n\
         echo game > \"$WINEPREFIX/drive_c/Games/X/X.exe\"\n\
         exit 0",
    );
    let jobs = JobRegistry::default();
    let service = fixture.service(jobs.clone());
    let owner = JobOwner::new("main");

    let mut run = service
        .start_owned(owner.clone(), fixture.request())
        .await
        .unwrap();
    let (lines, completion) = collect(&mut run).await;

    let result = completion.unwrap();
    assert!(lines.iter().any(|line| line == "installing"), "{lines:?}");
    assert!(result.succeeded);
    assert_eq!(
        result.message,
        "Installer completed. Review the generated profile."
    );
    assert_eq!(result.profile_name, "x-game");
    let expected = fixture
        .prefix
        .join("drive_c/Games/X/X.exe")
        .to_string_lossy()
        .into_owned();
    assert_eq!(result.discovered_game_executable_candidates, vec![expected]);
    let logs = fixture.log_files();
    assert_eq!(logs.len(), 1);
    assert_eq!(result.helper_log_path, logs[0].to_string_lossy());
    assert_eq!(fs::read_to_string(&logs[0]).unwrap(), "installing\n");
    assert_eq!(jobs.job_counts(), (0, 0));
    // The slot went with the job.
    assert!(!service.cancel(&owner));
    assert_eq!(service.active.len(), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn owner_cancel_yields_cancelled_after_the_logs_without_a_review_result() {
    // The executable exists before the cancel: a review result would mean
    // `finish_install` ran on a cancelled installer.
    let fixture = Fixture::new(&gated(
        "mkdir -p \"$WINEPREFIX/drive_c/Games/X\"\n\
         echo game > \"$WINEPREFIX/drive_c/Games/X/X.exe\"",
    ));
    let jobs = JobRegistry::default();
    let service = fixture.service(jobs.clone());
    let owner = JobOwner::new("main");

    let mut run = service
        .start_owned(owner.clone(), fixture.request())
        .await
        .unwrap();
    let mut lines = until_line(&mut run, "waiting").await;
    assert_eq!(jobs.job_counts(), (1, 0));

    assert!(service.cancel(&owner), "the owner's run is cancelled");
    // Everything the installer still wrote is delivered before `Finished`.
    let (rest, completion) = collect(&mut run).await;
    lines.extend(rest);

    let error = completion.unwrap_err();
    assert_eq!(error.kind(), AppErrorKind::Cancelled);
    assert_eq!(error.message(), "The installer was cancelled.");
    assert!(lines.iter().any(|line| line == "waiting"), "{lines:?}");
    assert!(
        lines.iter().all(|line| line != "done"),
        "the installer never left the gate: {lines:?}"
    );
    assert_eq!(jobs.job_counts(), (0, 0));
    // The slot is released: nothing is left to cancel, and the owner may
    // start again.
    assert!(!service.cancel(&owner));
    assert_eq!(service.active.len(), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_owner_slot_stays_claimed_during_cancellation_teardown() {
    // The runner's TERM trap makes the drain window deterministic: the second
    // start must see the owner slot, not merely the prefix key, still held.
    let fixture = Fixture::new(&gated("trap 'echo stopping; sleep 3' TERM"));
    let jobs = JobRegistry::default();
    let service = fixture.service(jobs.clone());
    let owner = JobOwner::new("main");

    let mut run = service
        .start_owned(owner.clone(), fixture.request())
        .await
        .unwrap();
    until_line(&mut run, "waiting").await;
    assert!(service.cancel(&owner));
    until_line(&mut run, "stopping").await;

    let error = service
        .start_owned(owner.clone(), fixture.request())
        .await
        .err()
        .expect("the teardown still owns the window's slot");
    assert_eq!(error.kind(), AppErrorKind::Conflict);
    assert_eq!(error.message(), MSG_OWNER_BUSY);
    assert_eq!(service.active.len(), 1);

    let (_, completion) = collect(&mut run).await;
    assert_eq!(completion.unwrap_err().kind(), AppErrorKind::Cancelled);
    assert_eq!(service.active.len(), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cancel_by_a_foreign_owner_is_refused_and_the_job_keeps_running() {
    let fixture = Fixture::new(&gated(""));
    let jobs = JobRegistry::default();
    let service = fixture.service(jobs.clone());
    let owner = JobOwner::new("main");

    let mut run = service
        .start_owned(owner.clone(), fixture.request())
        .await
        .unwrap();
    until_line(&mut run, "waiting").await;

    assert!(!service.cancel(&JobOwner::new("other-window")));
    assert_eq!(jobs.job_counts(), (1, 0));

    // Still alive: it reads the gate and exits naturally.
    fixture.open_gate().await;
    let (lines, completion) = collect(&mut run).await;
    assert!(lines.iter().any(|line| line == "done"), "{lines:?}");
    assert!(completion.unwrap().succeeded);
    assert_eq!(jobs.job_counts(), (0, 0));
    assert!(!service.cancel(&owner));
}

#[tokio::test]
async fn cancel_without_an_active_run_is_false() {
    let fixture = Fixture::new("exit 0");
    let jobs = JobRegistry::default();
    let service = fixture.service(jobs.clone());
    assert!(!service.cancel(&JobOwner::new("main")));
    assert_eq!(jobs.job_counts(), (0, 0));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_second_start_of_the_same_owner_conflicts_before_any_preparation() {
    let fixture = Fixture::new(&gated(""));
    let jobs = JobRegistry::default();
    let service = fixture.service(jobs.clone());
    let owner = JobOwner::new("main");

    let mut run = service
        .start_owned(owner.clone(), fixture.request())
        .await
        .unwrap();
    until_line(&mut run, "waiting").await;

    // The owner is refused with the owner text, not the prefix text, and
    // before any provisioning or log creation.
    let error = service
        .start_owned(owner.clone(), fixture.request())
        .await
        .err()
        .unwrap();
    assert_eq!(error.kind(), AppErrorKind::Conflict);
    assert_eq!(error.message(), MSG_OWNER_BUSY);
    assert_eq!(
        fixture.log_files().len(),
        1,
        "the rejected attempt left no log"
    );
    assert_eq!(jobs.job_counts(), (1, 0));
    assert_eq!(service.active.len(), 1, "the running owner keeps its slot");

    // The unowned path on the same prefix is refused with the prefix text.
    let error = service.start(fixture.request()).await.err().unwrap();
    assert_eq!(error.kind(), AppErrorKind::Conflict);
    assert_eq!(error.message(), MSG_PREFIX_BUSY);
    assert_eq!(fixture.log_files().len(), 1);

    // The cancel frees the slot, and the owner may start again.
    assert!(service.cancel(&owner));
    let (_, completion) = collect(&mut run).await;
    assert_eq!(completion.unwrap_err().kind(), AppErrorKind::Cancelled);
    assert_eq!(service.active.len(), 0);
    let mut again = service
        .start_owned(owner.clone(), fixture.request())
        .await
        .unwrap();
    until_line(&mut again, "waiting").await;
    fixture.open_gate().await;
    let (_, completion) = collect(&mut again).await;
    assert!(completion.unwrap().succeeded);
    assert_eq!(jobs.job_counts(), (0, 0));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_same_prefix_under_another_owner_conflicts_and_frees_that_owner() {
    let fixture = Fixture::new(&gated(""));
    let jobs = JobRegistry::default();
    let service = fixture.service(jobs.clone());

    let mut first = service
        .start_owned(JobOwner::new("main"), fixture.request())
        .await
        .unwrap();
    until_line(&mut first, "waiting").await;

    let other = JobOwner::new("other-window");
    let error = service
        .start_owned(other.clone(), fixture.request())
        .await
        .err()
        .unwrap();
    assert_eq!(error.kind(), AppErrorKind::Conflict);
    assert_eq!(error.message(), MSG_PREFIX_BUSY);
    assert_eq!(
        fixture.log_files().len(),
        1,
        "the rejected attempt left no log"
    );
    assert_eq!(
        service.active.len(),
        1,
        "only the running owner holds a slot"
    );
    assert_eq!(jobs.job_counts(), (1, 0));

    // The rejected owner is free: on its own prefix it runs beside the first
    // (a different key), gated on its own FIFO.
    let runner = fixture.dir.path().join("other-runner");
    let other_gate = make_fifo(&fixture.dir.path().join("other-gate"));
    fs::write(
        &runner,
        format!(
            "#!/bin/sh\n[ \"$1\" = run ] || exit 9\necho other-waiting\nread x < '{}'\necho other-done\nexit 0\n",
            other_gate.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&runner, fs::Permissions::from_mode(0o755)).unwrap();
    let other_prefix = fixture.dir.path().join("other-prefix");
    let mut request = fixture.request();
    request.profile_name = "y-game".to_owned();
    request.prefix_path = other_prefix.to_string_lossy().into_owned();
    request.proton_path = runner.to_string_lossy().into_owned();
    let mut second = service.start_owned(other.clone(), request).await.unwrap();
    until_line(&mut second, "other-waiting").await;
    assert_eq!(
        jobs.job_counts(),
        (2, 0),
        "different prefixes run in parallel"
    );

    // Each ends on its own gate.
    open_gate(&other_gate).await;
    let (lines, completion) = collect(&mut second).await;
    assert!(lines.iter().any(|line| line == "other-done"), "{lines:?}");
    assert!(completion.unwrap().succeeded);
    assert_eq!(
        jobs.job_counts(),
        (1, 0),
        "the first still holds its prefix"
    );
    fixture.open_gate().await;
    let (lines, completion) = collect(&mut first).await;
    assert!(lines.iter().any(|line| line == "done"), "{lines:?}");
    assert!(completion.unwrap().succeeded);
    assert_eq!(jobs.job_counts(), (0, 0));
    assert_eq!(service.active.len(), 0);
    assert!(!service.cancel(&other));
}

/// Creates a FIFO at `path`.
fn make_fifo(path: &Path) -> std::path::PathBuf {
    let status = std::process::Command::new("mkfifo")
        .arg(path)
        .status()
        .unwrap();
    assert!(status.success());
    path.to_path_buf()
}

/// Opens the FIFO `gate` the fake blocks on (open-for-write rendezvous).
async fn open_gate(gate: &Path) {
    let gate = gate.to_path_buf();
    tokio::task::spawn_blocking(move || fs::write(gate, b"go\n"))
        .await
        .unwrap()
        .unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cancel_before_the_job_started_spawns_nothing_and_removes_the_log() {
    let fixture = Fixture::new("exit 0");
    // Any spawn would leave a marker.
    let marker = fixture.dir.path().join("ran");
    fs::write(
        &fixture.runner,
        format!(
            "#!/bin/sh\n[ \"$1\" = run ] || exit 9\ntouch '{}'\nexit 0\n",
            marker.display()
        ),
    )
    .unwrap();
    let jobs = JobRegistry::default();
    let service = fixture.service(jobs.clone());
    let owner = JobOwner::new("main");

    // The run is still being prepared: the cancel is parked on the slot
    // before the job exists (`start_owned` claims it first).
    let slot = service.active.claim(owner.clone()).unwrap();
    assert!(service.cancel(&owner));
    let error = service
        .start_inner(fixture.request(), Some(slot))
        .await
        .err()
        .expect("cancelled before the spawn");

    assert_eq!(error.kind(), AppErrorKind::Cancelled);
    assert_eq!(error.message(), "the process job was cancelled");
    assert!(!marker.exists(), "nothing may run after a cancel");
    // The provisioning itself may have completed ...
    assert!(fixture.prefix.exists(), "prepare ran before the job");
    // ... but the empty log of the attempt is gone.
    assert!(fixture.log_files().is_empty());
    assert_eq!(service.active.len(), 0, "the owner slot is released");
    assert_eq!(jobs.job_counts(), (0, 0));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn owner_cancel_sweeps_a_setsid_descendant_left_on_the_prefix() {
    let files_dir = tempfile::tempdir().unwrap();
    let escapee = EscapeeFiles::in_dir(files_dir.path());
    let fixture = Fixture::new(&format!(
        "export WINEPREFIX='@PREFIX@'\n{}\necho waiting\nread x < '@GATE@'\nexit 0",
        escapee.script()
    ));
    let jobs = JobRegistry::default();
    let service = fixture.service(jobs.clone());
    let owner = JobOwner::new("main");

    let mut run = service
        .start_owned(owner.clone(), fixture.request())
        .await
        .unwrap();
    until_line(&mut run, "waiting").await;
    let escapee = escapee.attach().await;

    assert!(service.cancel(&owner));
    let (_, completion) = collect(&mut run).await;

    assert_eq!(completion.unwrap_err().kind(), AppErrorKind::Cancelled);
    assert!(processes_using_prefix(&fixture.prefix).is_empty());
    assert!(escapee.died().await, "the escapee survived the cancel");
    assert!(fixture.prefix.exists(), "the user prefix is never deleted");
    assert_eq!(jobs.job_counts(), (0, 0));
    assert_eq!(service.active.len(), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn every_error_path_releases_the_owner_slot() {
    let owner = JobOwner::new("main");
    let jobs = JobRegistry::default();

    // Validation.
    let fixture = Fixture::new("exit 0");
    let service = fixture.service(jobs.clone());
    let mut invalid = fixture.request();
    invalid.installer_path = fixture.dir.path().join("missing.exe").display().to_string();
    let error = service
        .start_owned(owner.clone(), invalid)
        .await
        .err()
        .unwrap();
    assert_eq!(
        error.kind(),
        AppErrorKind::Validation {
            field: "installer_path"
        }
    );
    assert_eq!(service.active.len(), 0);

    // The log directory.
    let service = InstallService::new(jobs.clone(), unusable_log_dir());
    let error = service
        .start_owned(owner.clone(), fixture.request())
        .await
        .err()
        .unwrap();
    assert_eq!(error.kind(), AppErrorKind::Io);
    assert_eq!(error.message(), "no private log directory available");
    assert_eq!(service.active.len(), 0);

    // The spawn.
    let fixture = Fixture::new("exit 0");
    let missing_interpreter = fixture.dir.path().join("no-such-interpreter");
    fs::write(
        &fixture.runner,
        format!("#!{}\nexit 0\n", missing_interpreter.display()),
    )
    .unwrap();
    let service = fixture.service(jobs.clone());
    let error = service
        .start_owned(owner.clone(), fixture.request())
        .await
        .err()
        .unwrap();
    assert_eq!(error.kind(), AppErrorKind::Io);
    assert!(fixture.log_files().is_empty());
    assert_eq!(service.active.len(), 0);

    // A failed installer releases it with the job.
    let fixture = Fixture::new("exit 3");
    let service = fixture.service(jobs.clone());
    let mut run = service
        .start_owned(owner.clone(), fixture.request())
        .await
        .unwrap();
    let (_, completion) = collect(&mut run).await;
    let error = completion.unwrap_err();
    assert_eq!(error.kind(), AppErrorKind::Io);
    assert!(error.message().contains("status code 3"), "{error}");
    assert_eq!(jobs.job_counts(), (0, 0));
    assert!(!service.cancel(&owner));
    assert_eq!(service.active.len(), 0);

    // After all of that the owner starts normally.
    let fixture = Fixture::new("echo installing\nexit 0");
    let service = fixture.service(jobs.clone());
    let mut run = service
        .start_owned(owner.clone(), fixture.request())
        .await
        .unwrap();
    let (_, completion) = collect(&mut run).await;
    assert!(completion.unwrap().succeeded);
    assert_eq!(jobs.job_counts(), (0, 0));
}

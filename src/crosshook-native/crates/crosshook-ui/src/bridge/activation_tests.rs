//! Handler/queue tests drive the two ends with fakes on plain threads (no
//! gpui, no bus); the `#[gpui::test]` cases drive [`super::raise`] against
//! the test platform's windows.

use std::time::Duration;

use crosshook_app::instance_lock::{ActivationHandler, ActivationRequest, ActivationStatus};
use gpui::TestAppContext;
use tokio::sync::mpsc;

use super::{channel, ActivationJobs, GpuiActivation, RAISE_CONFIRM_TIMEOUT};

fn request(token: &str) -> ActivationRequest {
    ActivationRequest {
        activation_token: Some(token.to_owned()),
        desktop_startup_id: None,
    }
}

/// Runs `handler` on its own thread, as the relay's blocking pool does, and
/// answers the first queued job with `status`; returns what the handler
/// reported and the request it was given.
fn round_trip(
    handler: GpuiActivation,
    jobs: &mut ActivationJobs,
    status: ActivationStatus,
) -> (ActivationStatus, ActivationRequest) {
    let (done_tx, done_rx) = std::sync::mpsc::sync_channel(1);
    let worker = std::thread::spawn(move || {
        let reported = handler.activate(request("tok"));
        let _ = done_tx.send(reported);
    });
    // The foreground side: take the job, record its request, answer it.
    let job = jobs
        .receiver
        .blocking_recv()
        .expect("the handler queued a job");
    let seen = job.request().clone();
    job.answer(status);
    let reported = done_rx
        .recv_timeout(Duration::from_secs(2))
        .expect("the handler reported");
    drop(worker);
    (reported, seen)
}

#[test]
fn handler_answers_only_after_the_foreground_side() {
    let (handler, mut jobs) = channel();
    let (reported, seen) = round_trip(handler, &mut jobs, ActivationStatus::Activated);
    assert_eq!(reported, ActivationStatus::Activated);
    assert_eq!(seen, request("tok"));
}

#[test]
fn handler_passes_through_every_status() {
    for status in [
        ActivationStatus::Activated,
        ActivationStatus::NoWindow,
        ActivationStatus::RaiseFailed,
    ] {
        let (handler, mut jobs) = channel();
        let (reported, _) = round_trip(handler, &mut jobs, status);
        assert_eq!(reported, status, "{status:?}");
    }
}

#[test]
fn handler_times_out_as_raise_failed_when_nobody_answers() {
    let (sender, receiver) = mpsc::channel(1);
    let handler = GpuiActivation::with_timeout(sender, Duration::from_millis(50));
    let mut jobs = ActivationJobs { receiver };
    let reported = handler.activate(request("tok"));
    assert_eq!(reported, ActivationStatus::RaiseFailed);
    // The unanswered job is still queued; answering it late is a no-op.
    let job = jobs.receiver.blocking_recv().expect("the job was queued");
    job.answer(ActivationStatus::Activated);
}

#[test]
fn handler_reports_no_window_once_the_ui_is_gone() {
    let (handler, jobs) = channel();
    drop(jobs);
    assert_eq!(handler.activate(request("tok")), ActivationStatus::NoWindow);
}

#[test]
fn production_handler_waits_one_second_for_confirmation() {
    assert_eq!(RAISE_CONFIRM_TIMEOUT, Duration::from_secs(1));
    let (handler, _jobs) = channel();
    assert_eq!(handler.confirm_timeout, RAISE_CONFIRM_TIMEOUT);
}

/// A second `pre_runtime` against the same lock files is `AlreadyRunning`
/// before any other startup step: the native shell then activates the
/// running instance and exits (no double-instance, YAN-1939).
#[test]
fn lock_contention_is_already_running_before_any_other_step() {
    use std::ffi::{OsStr, OsString};
    use std::time::Duration as StdDuration;

    use crosshook_app::bootstrap::{
        pre_runtime_with_host, BootstrapError, FlatpakMigrationReport, PreRuntimeHost,
        PreRuntimeOptions,
    };
    use crosshook_app::instance_lock::{
        AcquireError, InstanceLock, InstanceLockAttempt, InstanceLockPaths,
    };

    struct Host(InstanceLockPaths);
    impl PreRuntimeHost for Host {
        fn thread_count(&self) -> Option<u32> {
            None
        }
        fn acquire_instance_lock(&mut self, _: Option<StdDuration>) -> InstanceLockAttempt {
            match InstanceLock::try_acquire(&self.0) {
                Ok(lock) => InstanceLockAttempt::Acquired(lock),
                Err(AcquireError::Contended) => InstanceLockAttempt::Contended,
                Err(AcquireError::Unavailable(reason, _)) => {
                    InstanceLockAttempt::Unavailable(reason.reason())
                }
            }
        }
        fn is_flatpak(&self) -> bool {
            false
        }
        fn host_xdg_opt_in(&self) -> bool {
            false
        }
        fn override_xdg(&mut self) {
            unreachable!("outside Flatpak")
        }
        fn run_flatpak_migration(&mut self) -> Result<FlatpakMigrationReport, String> {
            unreachable!("outside Flatpak")
        }
        fn migrate_legacy_app_id(&mut self) {}
        fn env_var(&self, _: &OsStr) -> Option<OsString> {
            None
        }
        fn set_env_var(&mut self, _: &OsStr, _: &OsStr) {
            unreachable!("no environment policy")
        }
        fn remove_env_var(&mut self, _: &OsStr) {
            unreachable!("no environment policy")
        }
    }

    let runtime = tempfile::tempdir().expect("tempdir");
    let paths = InstanceLockPaths::in_dir(runtime.path());
    let _held = InstanceLock::try_acquire(&paths).expect("first instance takes the lock");
    let result = pre_runtime_with_host(PreRuntimeOptions::new(), &mut Host(paths));
    assert!(
        matches!(result, Err(BootstrapError::AlreadyRunning)),
        "a held lock must stop the second instance in Phase A"
    );
}

#[gpui::test]
fn raise_with_no_window_reports_no_window(cx: &mut TestAppContext) {
    let status = cx.update(|cx| super::raise(cx, &request("tok")));
    assert_eq!(status, ActivationStatus::NoWindow);
}

#[gpui::test]
fn raise_activates_the_existing_window(cx: &mut TestAppContext) {
    let window: gpui::AnyWindowHandle = cx.add_window(|_, _| gpui::EmptyView).into();
    let status = cx.update(|cx| super::raise(cx, &request("tok")));
    assert_eq!(status, ActivationStatus::Activated);
    // The window is now the active one (the test platform tracks it).
    assert_eq!(cx.update(|cx| cx.active_window()), Some(window));
}

#[gpui::test]
fn raise_prefers_the_active_window(cx: &mut TestAppContext) {
    let _first: gpui::AnyWindowHandle = cx.add_window(|_, _| gpui::EmptyView).into();
    let second: gpui::AnyWindowHandle = cx.add_window(|_, _| gpui::EmptyView).into();
    second
        .update(cx, |_, window, _| window.activate_window())
        .unwrap();
    assert_eq!(cx.update(|cx| cx.active_window()), Some(second));
    let status = cx.update(|cx| super::raise(cx, &ActivationRequest::default()));
    assert_eq!(status, ActivationStatus::Activated);
    assert_eq!(cx.update(|cx| cx.active_window()), Some(second));
}

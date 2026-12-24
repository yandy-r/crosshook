//! The CLI construction: log names, `--scripts-dir` trust, and waiting for
//! the post-exit work.

use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::ExitStatus;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use crosshook_core::launch::{
    LaunchRequest, LaunchSessionRegistry, SessionKind, TeardownReason, METHOD_PROTON_RUN,
};
use crosshook_core::platform::inherited_env::InheritedEnvRestore;
use crosshook_core::profile::{HookStage, LaunchHook};
use crosshook_core::runtime_files::{open_private_dir, CandidateRoot, LogDirCandidate, PrivateDir};

use super::super::finalizer::SessionGuard;
use super::super::types::EventPublisher;
use super::super::{CliLaunchOptions, InheritedEnvSource, LaunchEnv, LaunchEvent, LaunchService};
use super::helpers::{
    collect_until_exited, seeded, session_context, with_game, Harness, LaunchCase, Metadata,
    GUARD_PROFILE,
};
use crate::log_tail::LogBatch;

const HELPER: &str = "steam-launch-helper.sh";
const SIBLING_HELPER: &str = "steam-host-trainer-runner.sh";

fn log_dir(harness: &Harness) -> PrivateDir {
    open_private_dir(&LogDirCandidate {
        root: harness.root.path().to_path_buf(),
        relative: vec!["logs"],
        kind: CandidateRoot::State,
    })
    .expect("usable log dir")
}

/// The CLI service over the harness stores and its recording spawner.
pub(super) fn cli_service(
    harness: &Harness,
    profile: &str,
    scripts_dir: Option<PathBuf>,
) -> LaunchService {
    LaunchService::for_cli(
        harness.profiles.clone(),
        harness.settings.clone(),
        harness.metadata.clone(),
        log_dir(harness),
        CliLaunchOptions {
            profile_name: profile.to_owned(),
            scripts_dir,
            record_profile: true,
        },
    )
    .with_spawner(harness.spawner.clone())
    .with_inherited_env(InheritedEnvSource::Fixed(InheritedEnvRestore::new()))
    .with_env(LaunchEnv {
        is_flatpak: false,
        inside_gamescope_session: false,
    })
}

/// A private scripts directory holding `name` with `mode`.
fn scripts_dir(root: &Path, name: &str, mode: u32) -> PathBuf {
    let dir = root.join("scripts");
    fs::create_dir_all(&dir).unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
    write_script(&dir.join(name), mode);
    dir
}

fn write_script(path: &Path, mode: u32) {
    fs::write(path, "#!/bin/sh\nexit 0\n").unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

fn assert_untrusted(error: &str) {
    assert!(
        error.contains("unable to resolve runtime helper"),
        "{error}"
    );
    assert!(error.contains("; rejected ("), "{error}");
}

async fn start_error(harness: &Harness, scripts: PathBuf) -> String {
    let request = harness.steam_request("rejected");
    cli_service(harness, "rejected", Some(scripts))
        .start_game(request)
        .await
        .expect_err("scripts directory is rejected")
        .to_string()
}

#[tokio::test]
async fn sessions_log_to_a_private_cli_file_named_after_the_profile() {
    let harness = Harness::new(Metadata::Disabled);
    let service = cli_service(&harness, "My Profile!", None);
    for kind in [SessionKind::Game, SessionKind::Trainer] {
        let request = harness.proton_request("logged");
        let session = match kind {
            SessionKind::Game => service.start_game(request).await,
            SessionKind::Trainer => service.start_trainer(request).await,
        }
        .expect("launch");
        let name = session.log_path.file_name().unwrap().to_str().unwrap();
        let millis = name
            .strip_prefix("cli-my-profile-")
            .and_then(|rest| rest.strip_suffix(".log"))
            .unwrap_or_else(|| panic!("unexpected log name {name}"));
        assert!(millis.starts_with(|c: char| c.is_ascii_digit()), "{name}");
        assert_eq!(session.log_path.parent(), Some(harness.log_dir.as_path()));
        let mode = fs::metadata(&session.log_path)
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
        Harness::collect(session).await;
    }
}

#[tokio::test]
async fn cli_launch_live_stream_ignores_a_replacement_log_file() {
    let harness = Harness::new(Metadata::Disabled);
    let session = cli_service(&harness, "pinned", None)
        .start_game(harness.proton_request("pinned"))
        .await
        .expect("launch");

    // On the current-thread runtime the stream task has not run yet.
    fs::rename(&session.log_path, harness.log_dir.join("original.log")).unwrap();
    let replacement = "replacement log line";
    fs::write(&session.log_path, format!("{replacement}\n")).unwrap();

    let events = Harness::collect(session).await;
    assert!(!events.iter().any(|event| matches!(
        event,
        LaunchEvent::Log { batch: LogBatch::Lines(lines), .. }
            if lines.iter().any(|line| line == replacement)
    )));
}

#[tokio::test]
async fn a_trusted_scripts_dir_supplies_the_helper() {
    let harness = Harness::new(Metadata::Disabled);
    let scripts = scripts_dir(harness.root.path(), HELPER, 0o755);
    let session = cli_service(&harness, "trusted", Some(scripts.clone()))
        .start_game(harness.steam_request("trusted"))
        .await
        .expect("launch");
    let helper = fs::canonicalize(scripts.join(HELPER)).unwrap();
    let command = harness.spawner.captured().remove(0);
    let mut words = command.args.clone();
    words.push(command.program.clone());
    assert!(words.iter().any(|word| word == helper.as_os_str()));
    Harness::collect(session).await;
}

#[tokio::test]
async fn a_scripts_dir_failing_the_trust_check_is_never_spawned() {
    // Group/world-writable script.
    let harness = Harness::new(Metadata::Disabled);
    let scripts = scripts_dir(harness.root.path(), HELPER, 0o777);
    let error = start_error(&harness, scripts.clone()).await;
    assert!(
        error.contains("unable to resolve runtime helper"),
        "{error}"
    );

    // World-writable directory.
    write_script(&scripts.join(HELPER), 0o755);
    fs::set_permissions(&scripts, fs::Permissions::from_mode(0o777)).unwrap();
    assert_untrusted(&start_error(&harness, scripts.clone()).await);

    // A writable sibling helper taints the directory.
    fs::set_permissions(&scripts, fs::Permissions::from_mode(0o700)).unwrap();
    write_script(&scripts.join(SIBLING_HELPER), 0o777);
    assert_untrusted(&start_error(&harness, scripts.clone()).await);

    // A symlink is judged by its real target.
    let open = harness.root.path().join("open");
    fs::create_dir(&open).unwrap();
    write_script(&open.join(HELPER), 0o777);
    fs::remove_file(scripts.join(SIBLING_HELPER)).unwrap();
    fs::remove_file(scripts.join(HELPER)).unwrap();
    symlink(open.join(HELPER), scripts.join(HELPER)).unwrap();
    assert_untrusted(&start_error(&harness, scripts).await);

    assert!(harness.spawner.captured().is_empty());
}

#[tokio::test]
async fn a_scripts_dir_never_falls_back_to_the_detected_helpers() {
    let harness = Harness::new(Metadata::Disabled);
    // `<dir>/../resources/<helper>` would be found through an `exe_dir` root.
    let empty = harness.root.path().join("empty");
    fs::create_dir(&empty).unwrap();
    scripts_dir(harness.root.path(), HELPER, 0o755);
    fs::rename(
        harness.root.path().join("scripts"),
        harness.root.path().join("resources"),
    )
    .unwrap();
    start_error(&harness, empty).await;
    assert!(harness.spawner.captured().is_empty());
}

#[tokio::test]
async fn finished_waits_for_the_post_exit_hooks() {
    let harness = Harness::new(Metadata::Disabled);
    let request = harness.proton_request("hooked");
    let service = finish_with_a_slow_hook(&harness, request).await;
    assert!(service.running_sessions_snapshot().sessions.is_empty());
}

/// The Steam helper exits first. Only game exit releases the CLI, and even
/// then the slow hook must finish before the runtime can shut down.
#[tokio::test]
async fn finished_waits_for_the_post_exit_hooks_of_a_steam_launch() {
    let harness = Harness::new(Metadata::Disabled);
    let request = harness.steam_request("hooked");
    finish_with_a_slow_hook(&harness, request).await;
}

/// Launches `request` through the CLI service with a slow post-exit hook and
/// checks that the hook has run when `finished()` returns.
async fn finish_with_a_slow_hook(harness: &Harness, mut request: LaunchRequest) -> LaunchService {
    let marker = harness.root.path().join("hook-ran");
    let hook = harness.root.path().join("hook.sh");
    fs::write(
        &hook,
        format!("#!/bin/sh\nsleep 0.3\necho run >>'{}'\n", marker.display()),
    )
    .unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    request.post_exit_hooks = vec![LaunchHook {
        id: "marker".into(),
        name: "marker".into(),
        path: hook.to_string_lossy().into_owned(),
        stage: HookStage::PostExit,
        enabled: true,
        ..Default::default()
    }];
    let scripts = scripts_dir(harness.root.path(), HELPER, 0o755);
    let steam = request.method == crosshook_core::launch::METHOD_STEAM_APPLAUNCH;
    let (service, game) = with_game(&cli_service(harness, "hooked", Some(scripts)), true);
    let mut session = service.start_game(request).await.expect("launch");
    collect_until_exited(&mut session.events).await;
    let finished = session.events.finished();
    tokio::pin!(finished);
    if steam {
        tokio::time::pause();
        assert!(
            tokio::time::timeout(Duration::from_secs(30), &mut finished)
                .await
                .is_err(),
            "CLI returned while the Steam game was running"
        );
        assert!(!marker.exists(), "hook ran at helper exit");
        game.store(false, Ordering::SeqCst);
    }
    tokio::time::timeout(Duration::from_secs(10), finished)
        .await
        .expect("session finishes");
    assert_eq!(
        fs::read_to_string(marker).unwrap(),
        "run\n",
        "hook ran once before finished()"
    );
    service
}

/// A `GUARD_PROFILE` session whose watchdog either ended it or stood down.
/// Returns what `finished` reports and whether the consumer task completed.
async fn finish_with_watchdog(killed: bool) -> (bool, bool) {
    let (harness, _, operation_id) = seeded(METHOD_PROTON_RUN);
    let registry = Arc::new(LaunchSessionRegistry::new());
    let (session_id, _cancel) = registry.register(SessionKind::Game, GUARD_PROFILE.to_owned());
    let case = LaunchCase::new(SessionKind::Game, METHOD_PROTON_RUN, operation_id);
    if killed {
        case.outcome.mark(TeardownReason::WatchdogNaturalExit);
    }
    let ctx = session_context(&harness, registry, session_id, &case);
    let (publisher, mut events) = EventPublisher::channel(session_id);
    let cleaned = Arc::new(AtomicBool::new(false));
    let done = cleaned.clone();
    events.cancel_consumer = Some(tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(if killed { 200 } else { 60_000 })).await;
        done.store(true, Ordering::SeqCst);
    }));
    SessionGuard::new(ctx, publisher)
        .finish(Some(ExitStatus::from_raw(15)))
        .await;
    let end = tokio::time::timeout(Duration::from_secs(10), events.finished())
        .await
        .expect("session finishes");
    (end.gamescope_cleaned_up, cleaned.load(Ordering::SeqCst))
}

#[tokio::test]
async fn finished_reports_and_waits_for_a_gamescope_cleanup() {
    assert_eq!(finish_with_watchdog(true).await, (true, true));
}

#[tokio::test]
async fn finished_does_not_wait_for_a_watchdog_that_did_not_act() {
    assert_eq!(finish_with_watchdog(false).await, (false, false));
}

#[tokio::test]
async fn an_unrecorded_profile_keeps_the_umu_cache() {
    let harness = Harness::new(Metadata::Enabled);
    let service = LaunchService::for_cli(
        harness.profiles.clone(),
        harness.settings.clone(),
        harness.metadata.clone(),
        log_dir(&harness),
        CliLaunchOptions {
            profile_name: "elsewhere".to_owned(),
            scripts_dir: None,
            record_profile: false,
        },
    )
    .with_spawner(harness.spawner.clone());
    assert!(service.umu_cache.is_available());
    assert!(!service.metadata.is_available());

    let session = service
        .start_game(harness.proton_request("elsewhere"))
        .await
        .expect("launch");
    session.events.finished().await;
    let history = harness
        .metadata
        .query_launch_history_for_profile("elsewhere", 10)
        .unwrap();
    assert!(history.is_empty());
}

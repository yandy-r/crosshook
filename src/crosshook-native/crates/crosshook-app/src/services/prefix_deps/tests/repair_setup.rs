//! YAN-3203: a Proton prefix's Wine DLLs are links into the build that set it
//! up, so once that build is uninstalled no other build's Wine can start in
//! it. An explicit repair with another build therefore first sets the prefix
//! up with that build (`proton run wineboot -u`, which upgrades the prefix to
//! it), then restores. Startup and pre-install recovery never do.

use std::fs;
use std::path::Path;

use crosshook_core::prefix_deps::MSG_PROTON_REQUIRED;
use tokio_util::sync::CancellationToken;

use std::sync::Arc;

use crosshook_core::prefix_deps::{PrefixVersionRestoreOutcome, PrefixVersionRestorePlan};

use super::super::journal::{PrefixVersionJournal, RecoveryResult};
use super::super::seams::{MetadataJournalStore, PrefixVersionRestorer};
use super::super::{RepairProton, RepairProtonSource};
use super::fakes::FakeInUse;
use super::helpers::{
    fail_fake_proton, fake_proton, pending_row, read_calls, read_proton_calls, Harness, ToolScript,
};
use super::install::raw_prefix;
use super::repair_proton::{save_profile, service, stuck_row, uninstall_prefix_build};
use crate::services::BoxFuture;

/// The profile asking for the repair.
const REQUESTER: &str = "other-game";

/// The call `proton run wineboot -u` records for the harness prefix.
fn setup_call(h: &Harness) -> String {
    format!("run wineboot -u {}", h.prefix_root.display())
}

/// The build directory `config_info` names now.
fn recorded_build(h: &Harness) -> String {
    let text = fs::read_to_string(h.prefix_root.join("config_info")).unwrap();
    text.lines()
        .nth(1)
        .unwrap()
        .trim_end_matches("/files/share/fonts/")
        .to_string()
}

fn build_dir(proton: &str) -> String {
    Path::new(proton)
        .parent()
        .unwrap()
        .to_string_lossy()
        .into_owned()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_repair_with_the_requester_build_sets_the_prefix_up_before_the_restore() {
    let h = Harness::new();
    let tool = h.tool(&ToolScript::default());
    stuck_row(&h, &tool);
    let requester_build = fake_proton(&h.dir.path().join("requester"));
    save_profile(&h, REQUESTER, &h.prefix_root, &requester_build);
    let service = service(&h, &tool);

    let preview = service
        .repair_status_for(raw_prefix(&h), Some(REQUESTER.to_string()))
        .await
        .unwrap();
    assert_eq!(
        preview.repair_proton,
        Some(RepairProton {
            source: RepairProtonSource::RequestingProfile,
            build_name: Some("Proton - Fake".to_string()),
            sets_up_prefix: true,
        })
    );
    assert!(
        read_proton_calls(&requester_build).is_empty(),
        "a status ran Proton"
    );

    let status = service
        .repair_for(raw_prefix(&h), Some(REQUESTER.to_string()))
        .await
        .unwrap();

    assert!(!status.required, "{status:?}");
    assert_eq!(read_proton_calls(&requester_build), vec![setup_call(&h)]);
    assert_eq!(read_calls(&h.calls), vec!["-q win10"]);
    assert_eq!(recorded_build(&h), build_dir(&requester_build));
    assert!(h.row().is_none(), "a verified restore deletes the row");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failed_setup_keeps_the_row_failed_with_wine_error_and_never_runs_winetricks() {
    let h = Harness::new();
    let tool = h.tool(&ToolScript::default());
    stuck_row(&h, &tool);
    let requester_build = fake_proton(&h.dir.path().join("requester"));
    fail_fake_proton(&requester_build, 1);
    save_profile(&h, REQUESTER, &h.prefix_root, &requester_build);
    let service = service(&h, &tool);

    let status = service
        .repair_for(raw_prefix(&h), Some(REQUESTER.to_string()))
        .await
        .unwrap();

    assert!(status.required);
    let error = status.last_error.unwrap();
    assert!(
        error.contains("setting up the prefix with Proton build “Proton - Fake” failed"),
        "{error}"
    );
    assert!(error.contains("could not load kernel32.dll"), "{error}");
    assert!(read_calls(&h.calls).is_empty(), "winetricks ran");
    assert_eq!(h.row().unwrap().state, "failed");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_explicit_repair_with_the_installing_profile_build_sets_the_prefix_up() {
    let h = Harness::new();
    let tool = h.tool(&ToolScript::default());
    uninstall_prefix_build(&h);
    let mut row = pending_row(&h.prefix, &tool);
    row.profile_id = Some(h.profile_id.clone());
    h.seed_row(&row);
    h.fail_row("restoring Windows version win10 failed");
    let service = service(&h, &tool);

    let preview = service.repair_status(raw_prefix(&h)).await.unwrap();
    assert_eq!(
        preview
            .repair_proton
            .map(|proton| (proton.source, proton.sets_up_prefix)),
        Some((RepairProtonSource::InstallProfile, true))
    );

    let status = service.repair(raw_prefix(&h)).await.unwrap();

    assert!(!status.required, "{status:?}");
    assert_eq!(read_proton_calls(&h.proton), vec![setup_call(&h)]);
    assert_eq!(read_calls(&h.calls), vec!["-q win10"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn startup_and_pre_install_recovery_never_set_the_prefix_up() {
    let h = Harness::new();
    let tool = h.tool(&ToolScript::default());
    uninstall_prefix_build(&h);
    h.seed_row(&pending_row(&h.prefix, &tool));
    let (journal, _) = h.journal(false);
    let cancel = CancellationToken::new();

    let result = journal.recover(&h.prefix, false, true, &cancel).await;

    // The fake winetricks restores without a working prefix; a real one
    // fails. Either way Proton never upgraded the prefix.
    assert_eq!(result, RecoveryResult::Restored);
    assert!(
        read_proton_calls(&h.proton).is_empty(),
        "startup ran Proton"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_repair_with_the_prefix_build_or_on_a_non_proton_prefix_sets_nothing_up() {
    // The prefix's own build is installed: it never needs a setup.
    let h = Harness::new();
    let tool = h.tool(&ToolScript::default());
    fs::write(
        h.prefix_root.join("config_info"),
        format!("11.0-100\n{}/files/share/fonts/\n", build_dir(&h.proton)),
    )
    .unwrap();
    h.seed_row(&pending_row(&h.prefix, &tool));
    h.fail_row(MSG_PROTON_REQUIRED);
    let status = service(&h, &tool).repair(raw_prefix(&h)).await.unwrap();
    assert!(!status.required, "{status:?}");
    assert!(read_proton_calls(&h.proton).is_empty());

    // No `config_info`: not a prefix Proton set up, so nothing to re-link.
    let h = Harness::new();
    let tool = h.tool(&ToolScript::default());
    let mut row = pending_row(&h.prefix, &tool);
    row.profile_id = Some(h.profile_id.clone());
    h.seed_row(&row);
    h.fail_row(MSG_PROTON_REQUIRED);
    let service = service(&h, &tool);
    let preview = service.repair_status(raw_prefix(&h)).await.unwrap();
    assert_eq!(
        preview.repair_proton.map(|proton| proton.sets_up_prefix),
        Some(false)
    );
    let status = service.repair(raw_prefix(&h)).await.unwrap();
    assert!(!status.required, "{status:?}");
    assert!(read_proton_calls(&h.proton).is_empty());
}

/// Restorer whose setup ends as app shutdown cancels the job; a restore
/// after it would be a bug.
struct CancelDuringSetup(CancellationToken);

impl PrefixVersionRestorer for CancelDuringSetup {
    fn restore(
        &self,
        _plan: PrefixVersionRestorePlan,
    ) -> BoxFuture<'static, PrefixVersionRestoreOutcome> {
        panic!("restored after the job was cancelled");
    }

    fn setup_prefix(
        &self,
        _prefix: String,
        _proton_path: String,
    ) -> BoxFuture<'static, Result<(), String>> {
        self.0.cancel();
        Box::pin(async { Ok(()) })
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn shutdown_during_the_setup_skips_the_restore_and_keeps_the_row() {
    let h = Harness::new();
    let tool = h.tool(&ToolScript::default());
    stuck_row(&h, &tool);
    let cancel = CancellationToken::new();
    let journal = PrefixVersionJournal::new(
        Arc::new(MetadataJournalStore(h.metadata.clone())),
        Arc::new(CancelDuringSetup(cancel.clone())),
        Arc::new(FakeInUse::new(false, &h.prefix)),
    )
    .with_proton_locator(h.proton_locator());

    let result = journal.repair(&h.prefix, None, &cancel).await;

    assert_eq!(result, RecoveryResult::SkippedCancelled);
    assert_eq!(h.row().unwrap().state, "failed");
}

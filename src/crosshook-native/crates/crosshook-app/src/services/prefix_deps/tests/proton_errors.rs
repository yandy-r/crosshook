//! YAN-2857: every path that runs winetricks picks its Proton build with
//! core's one ordered resolver, so an uninstalled build that is the last
//! candidate reports "no wine and wineserver" on each of them, and a missing
//! one reports "set the profile's Proton path". winetricks never runs.

use std::sync::Arc;

use crosshook_core::launch::METHOD_PROTON_RUN;
use crosshook_core::metadata::PrefixVersionRestoreJournalRow;
use crosshook_core::prefix_deps::{
    PrefixVersionRestoreState, MSG_PROTON_REQUIRED, MSG_PROTON_WINE_NOT_FOUND,
};
use crosshook_core::profile::GameProfile;
use tokio_util::sync::CancellationToken;

use super::super::journal::{PrefixVersionJournal, RecoveryResult};
use super::super::seams::MetadataJournalStore;
use super::super::{PrefixDepsService, RecoveryLedger, RepairProton, RepairProtonSource};
use super::fakes::FakeInUse;
use super::helpers::{pending_row, read_calls, Harness, ToolScript};
use super::install::raw_prefix;
use super::repair_proton::{locator, save_profile, service, uninstall_prefix_build};

const UNINSTALLED: &str = "/nonexistent/Proton/proton";

/// A harness whose installing profile's Proton build is uninstalled, with a
/// pending winetricks row of that profile on a prefix whose own build is
/// gone too.
fn uninstalled_install_profile() -> (Harness, String) {
    let h = Harness::with_profile(|_| {
        let mut profile = GameProfile::default();
        profile.launch.method = METHOD_PROTON_RUN.to_string();
        profile.runtime.proton_path = UNINSTALLED.to_string();
        profile
    });
    uninstall_prefix_build(&h);
    let tool = h.tool(&ToolScript::default());
    h.seed_row(&PrefixVersionRestoreJournalRow {
        profile_id: Some(h.profile_id.clone()),
        ..pending_row(&h.prefix, &tool)
    });
    (h, tool)
}

fn failed_with(h: &Harness, error: &str) {
    let row = h.row().expect("the row stays for repair");
    assert_eq!(row.state, "failed");
    assert_eq!(row.last_error.as_deref(), Some(error));
    assert!(read_calls(&h.calls).is_empty(), "winetricks ran");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn startup_recovery_reports_an_uninstalled_install_profile_build() {
    let (h, tool) = uninstalled_install_profile();
    let service = service(&h, &tool);

    let results = service.recover_on_startup().await;

    assert_eq!(
        results,
        vec![(
            h.prefix.clone(),
            RecoveryResult::RestoreFailed {
                error: MSG_PROTON_WINE_NOT_FOUND.to_string()
            }
        )]
    );
    failed_with(&h, MSG_PROTON_WINE_NOT_FOUND);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pre_install_recovery_reports_an_uninstalled_install_profile_build() {
    let (h, _tool) = uninstalled_install_profile();
    let journal = PrefixVersionJournal::new(
        Arc::new(MetadataJournalStore(h.metadata.clone())),
        h.restorer(),
        Arc::new(FakeInUse::new(false, &h.prefix)),
    )
    .with_proton_locator(Arc::new(locator(&h)));
    let ledger = RecoveryLedger::default();

    let gate = journal
        .recover_before_install(&h.prefix, &ledger, &CancellationToken::new())
        .await;

    assert!(gate.is_err(), "the install stays blocked");
    let recovery = ledger.get(&h.prefix).expect("the failure is recorded");
    assert_eq!(recovery.message.as_deref(), Some(MSG_PROTON_WINE_NOT_FOUND));
    failed_with(&h, MSG_PROTON_WINE_NOT_FOUND);
}

async fn repair(service: &PrefixDepsService, h: &Harness, requester: Option<&str>) {
    let status = service
        .repair_for(raw_prefix(h), requester.map(str::to_owned))
        .await
        .unwrap();
    assert!(status.required);
    assert_eq!(status.state, Some(PrefixVersionRestoreState::Failed));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn repair_without_a_requester_on_the_prefix_reports_the_install_profile_build() {
    let (h, tool) = uninstalled_install_profile();
    let elsewhere = h.dir.path().join("elsewhere");
    std::fs::create_dir_all(elsewhere.join("pfx")).unwrap();
    save_profile(&h, "elsewhere", &elsewhere, &h.proton);
    let service = service(&h, &tool);

    // A repair with no profile, and one from a profile on another prefix
    // (no candidate), both end on the installing profile's build.
    for requester in [None, Some("elsewhere")] {
        repair(&service, &h, requester).await;
        failed_with(&h, MSG_PROTON_WINE_NOT_FOUND);
    }
    let status = service
        .repair_status_for(raw_prefix(&h), Some("elsewhere".to_string()))
        .await
        .unwrap();
    assert_eq!(
        status.repair_proton,
        Some(RepairProton {
            source: RepairProtonSource::Missing,
            build_name: None,
            sets_up_prefix: false,
        })
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn repair_reports_the_requester_build_as_the_last_candidate() {
    let (h, tool) = uninstalled_install_profile();
    let service = service(&h, &tool);

    save_profile(&h, "broken", &h.prefix_root, UNINSTALLED);
    repair(&service, &h, Some("broken")).await;
    failed_with(&h, MSG_PROTON_WINE_NOT_FOUND);

    // A requester on the prefix without a Proton path names no build.
    save_profile(&h, "unset", &h.prefix_root, "");
    repair(&service, &h, Some("unset")).await;
    failed_with(&h, MSG_PROTON_REQUIRED);
}

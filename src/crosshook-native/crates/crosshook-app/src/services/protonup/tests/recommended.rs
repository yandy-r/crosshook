//! `install_recommended`: the provider is resolved from the provider catalogs
//! (never force-refreshed) and the install runs through `install_version`.

use std::sync::atomic::Ordering;
use std::sync::Mutex;

use crosshook_core::protonup::{ProtonUpInstallErrorKind, ProtonUpInstallRequest};
use serde_json::Value;

use super::super::messages::{MSG_OFFLINE, MSG_SETTINGS_UNREADABLE};
use super::helpers::{catalog_of, corrupt_settings, finished, Harness, Mode};

const FAILED_FIXTURE: &str =
    include_str!("../../../ipc/fixtures/protonup/install_recommended_failed.json");

/// `(provider_id, force_refresh, include_prereleases)` of every catalog read.
fn catalog_reads(harness: &Harness) -> Vec<(String, bool, bool)> {
    harness.catalog.args_log.lock().unwrap().clone()
}

/// The one request the installer received.
fn installed_request(harness: &Harness) -> ProtonUpInstallRequest {
    let requests: &Mutex<Vec<ProtonUpInstallRequest>> = &harness.installer.requests;
    requests.lock().unwrap()[0].clone()
}

/// Every catalog read used `force_refresh` off and `prereleases` as set.
fn assert_cache_only(reads: &[(String, bool, bool)], prereleases: bool) {
    assert!(reads
        .iter()
        .all(|(_, force, prerelease)| !force && *prerelease == prereleases));
}

#[tokio::test]
async fn version_listed_by_ge_proton_installs_through_it() {
    let harness = Harness::new(Mode::Succeed);

    let result = harness
        .service
        .install_recommended("  GE-Proton9-21  ".to_string())
        .await
        .unwrap();

    assert!(result.success, "{result:?}");
    let request = installed_request(&harness);
    assert_eq!(request.provider, "ge-proton");
    assert_eq!(request.version, "GE-Proton9-21");
    assert!(!request.force);
    // The empty target was replaced by the backend-resolved trusted root.
    assert_eq!(
        request.target_root,
        harness
            .steam_root()
            .join("compatibilitytools.d")
            .to_string_lossy()
    );
    let reads = catalog_reads(&harness);
    assert_eq!(
        reads,
        vec![
            ("ge-proton".to_string(), false, false), // provider resolution
            ("ge-proton".to_string(), false, false), // install_version's own read
        ]
    );
    assert_eq!(harness.jobs.job_counts(), (0, 0));
}

#[tokio::test]
async fn first_provider_listing_the_version_wins_in_registry_order() {
    let harness = Harness::new(Mode::Succeed);
    // Listed by both later providers: the earlier one, proton-cachyos, wins.
    harness.catalog.set_provider_response(
        "proton-cachyos",
        catalog_of("proton-cachyos", &["proton-cachyos-11.0-1"]),
    );
    harness
        .catalog
        .set_provider_response("proton-em", catalog_of("proton-em", &["proton-em-10"]));

    let result = harness
        .service
        .install_recommended("proton-cachyos-11.0-1".to_string())
        .await
        .unwrap();

    assert!(result.success, "{result:?}");
    assert_eq!(installed_request(&harness).provider, "proton-cachyos");
    let providers: Vec<String> = catalog_reads(&harness)
        .into_iter()
        .map(|(provider, _, _)| provider)
        .collect();
    assert_eq!(
        providers,
        vec!["ge-proton", "proton-cachyos", "proton-cachyos"]
    );
}

#[tokio::test]
async fn version_no_catalog_lists_falls_back_to_the_default_provider() {
    let harness = Harness::new(Mode::Succeed);
    harness
        .catalog
        .set_response(catalog_of("ge-proton", &["GE-Proton9-21"]));

    let result = harness
        .service
        .install_recommended("GE-Proton99-0".to_string())
        .await
        .unwrap();

    // `install_version` then reports the version as absent from that catalog.
    assert!(!result.success);
    assert_eq!(
        result.error_kind,
        Some(ProtonUpInstallErrorKind::DependencyMissing)
    );
    assert_eq!(
        result.error_message.as_deref(),
        Some("version GE-Proton99-0 not found in catalog")
    );
    let providers: Vec<String> = catalog_reads(&harness)
        .into_iter()
        .map(|(provider, _, _)| provider)
        .collect();
    assert_eq!(
        providers,
        vec!["ge-proton", "proton-cachyos", "proton-em", "ge-proton"]
    );
    assert_eq!(harness.installer.calls.load(Ordering::SeqCst), 0);
    harness.assert_rejected();
}

#[tokio::test]
async fn catalogs_are_read_cache_first_with_the_prerelease_setting() {
    let harness = Harness::new(Mode::Succeed);
    let mut settings = harness.settings.load().unwrap();
    settings.protonup_include_prereleases = true;
    harness.settings.save(&settings).unwrap();

    harness
        .service
        .install_recommended("GE-Proton9-21".to_string())
        .await
        .unwrap();

    assert_cache_only(&catalog_reads(&harness), true);
    finished(&harness.jobs).await;
}

#[tokio::test]
async fn blank_version_skips_provider_resolution() {
    let harness = Harness::new(Mode::Succeed);

    let result = harness
        .service
        .install_recommended("   ".to_string())
        .await
        .unwrap();

    assert!(!result.success);
    assert_eq!(
        result.error_kind,
        Some(ProtonUpInstallErrorKind::DependencyMissing)
    );
    // Only `install_version`'s own read of the default provider.
    assert_eq!(
        catalog_reads(&harness),
        vec![("ge-proton".to_string(), false, false)]
    );
    harness.assert_rejected();
}

#[tokio::test]
async fn offline_install_is_refused_without_reading_any_catalog() {
    let harness = Harness::new(Mode::Succeed).with_offline();

    let result = harness
        .service
        .install_recommended("GE-Proton9-21".to_string())
        .await
        .unwrap();

    assert!(!result.success);
    assert_eq!(
        result.error_kind,
        Some(ProtonUpInstallErrorKind::NetworkError)
    );
    assert_eq!(result.error_message.as_deref(), Some(MSG_OFFLINE));
    assert_eq!(
        serde_json::to_value(&result).unwrap(),
        serde_json::from_str::<Value>(FAILED_FIXTURE).unwrap()
    );
    assert_eq!(harness.catalog.calls.load(Ordering::SeqCst), 0);
    harness.assert_rejected();
}

#[tokio::test]
async fn unreadable_settings_fail_closed_without_reading_any_catalog() {
    let harness = Harness::new(Mode::Succeed);
    corrupt_settings(&harness);

    let result = harness
        .service
        .install_recommended("GE-Proton9-21".to_string())
        .await
        .unwrap();

    assert!(!result.success);
    assert_eq!(
        result.error_kind,
        Some(ProtonUpInstallErrorKind::NetworkError)
    );
    assert_eq!(
        result.error_message.as_deref(),
        Some(MSG_SETTINGS_UNREADABLE)
    );
    assert_eq!(harness.catalog.calls.load(Ordering::SeqCst), 0);
    harness.assert_rejected();
}

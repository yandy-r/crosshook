use super::*;
use crate::testing::Script;
use crate::{ServiceError, ServiceErrorKind, ViewModel};

use ProtonManagerEffect as E;
use ProtonManagerIntent as I;

fn provider(id: &str, installs: bool) -> ProviderInfo {
    ProviderInfo {
        id: id.into(),
        display_name: id.to_uppercase(),
        supports_install: installs,
        checksum: ChecksumKind::Sha512Sidecar,
    }
}

fn root(path: &str, writable: bool) -> InstallRoot {
    InstallRoot {
        kind: RootKind::NativeSteam,
        path: path.into(),
        display: path.into(),
        writable,
    }
}

fn version(provider: &str, tag: &str, published: Option<&str>) -> CatalogVersion {
    CatalogVersion {
        key: VersionKey::new(provider, tag),
        published_at: published.map(str::to_owned),
        asset_size: Some(400 << 20),
    }
}

fn tool(name: &str) -> InstalledTool {
    InstalledTool {
        name: name.into(),
        path: format!("/steam/compatibilitytools.d/{name}"),
        display: String::new(),
        is_official: false,
    }
}

fn page(versions: Vec<CatalogVersion>) -> CatalogPage {
    CatalogPage {
        versions,
        stale: false,
        offline: false,
    }
}

fn progress(phase: InstallPhase, done: u64, total: Option<u64>) -> InstallProgress {
    InstallProgress {
        phase,
        bytes_done: done,
        bytes_total: total,
        message: None,
    }
}

fn catalog(generation: u64, versions: Vec<CatalogVersion>) -> ProtonManagerIntent {
    I::CatalogLoaded {
        generation,
        pages: vec![("ge-proton".into(), Ok(page(versions)))],
    }
}

/// Mounted with GE-Proton selected by default, one writable root and a
/// catalog of two releases.
fn loaded() -> Script<ProtonManagerViewModel> {
    Script::new(ProtonManagerViewModel::default())
        .step(
            I::Mount,
            [
                E::LoadDefaults,
                E::LoadProviders,
                E::LoadRoots,
                E::LoadInstalls,
            ],
        )
        .step(
            I::DefaultsLoaded {
                provider: "ge-proton".into(),
                root: String::new(),
            },
            [],
        )
        .step(
            I::ProvidersLoaded(vec![
                provider("ge-proton", true),
                provider("proton-cachyos", true),
            ]),
            [E::LoadCatalog {
                providers: vec!["ge-proton".into()],
                force_refresh: false,
                generation: 1,
            }],
        )
        .step(
            I::RootsLoaded(Ok(vec![root("/ro", false), root("/rw", true)])),
            [],
        )
        .step(I::InstallsLoaded(Ok(vec![tool("GE-Proton9-1")])), [])
        .step(
            catalog(
                1,
                vec![
                    version("ge-proton", "GE-Proton9-1", Some("2024-01-01T00:00:00Z")),
                    version("ge-proton", "GE-Proton10-1", Some("2025-01-01T00:00:00Z")),
                ],
            ),
            [],
        )
}

fn key(tag: &str) -> VersionKey {
    VersionKey::new("ge-proton", tag)
}

#[test]
fn mount_applies_the_stored_default_provider_and_lists_what_is_not_installed() {
    loaded()
        .assert_state(|vm| {
            assert_eq!(vm.load_state(), LoadState::Loaded);
            assert_eq!(vm.selected_provider(), Some("ge-proton"));
            let available: Vec<_> = vm.available().iter().map(|v| v.key.clone()).collect();
            assert_eq!(available, [key("GE-Proton10-1")]);
            let installed = vm.installed_rows();
            assert_eq!(installed.len(), 1);
            assert_eq!(installed[0].provider, Some("ge-proton"));
            assert!(
                installed[0].published_at.is_some(),
                "catalog metadata joins"
            );
            assert_eq!(vm.effective_root().map(|r| r.path.as_str()), Some("/rw"));
            assert!(vm.can_install());
        })
        .into_inner();
}

#[test]
fn defaults_arriving_after_the_providers_reload_the_catalog_once() {
    Script::new(ProtonManagerViewModel::default())
        .step(
            I::ProvidersLoaded(vec![
                provider("ge-proton", true),
                provider("proton-em", true),
            ]),
            [E::LoadCatalog {
                providers: vec!["ge-proton".into(), "proton-em".into()],
                force_refresh: false,
                generation: 1,
            }],
        )
        .step(
            I::DefaultsLoaded {
                provider: "proton-em".into(),
                root: String::new(),
            },
            [E::LoadCatalog {
                providers: vec!["proton-em".into()],
                force_refresh: false,
                generation: 2,
            }],
        )
        // A stale answer from generation 1 is ignored.
        .step(catalog(1, vec![version("ge-proton", "x", None)]), [])
        .assert_state(|vm| assert!(vm.available().is_empty() && vm.catalog_loading()))
        .into_inner();
}

#[test]
fn a_user_pick_wins_over_the_default_and_an_unknown_default_means_all() {
    loaded()
        .step(
            I::SelectProvider(None),
            [E::LoadCatalog {
                providers: vec!["ge-proton".into(), "proton-cachyos".into()],
                force_refresh: false,
                generation: 2,
            }],
        )
        .step(
            I::DefaultsLoaded {
                provider: "ge-proton".into(),
                root: String::new(),
            },
            [],
        )
        .step(I::SelectProvider(Some("nope".into())), [])
        .assert_state(|vm| assert_eq!(vm.selected_provider(), None))
        .into_inner();
}

#[test]
fn all_mode_merges_pages_and_a_failed_provider_counts_as_offline() {
    let mut vm = loaded().into_inner();
    let pages = vec![
        (
            "ge-proton".to_owned(),
            Ok(CatalogPage {
                stale: true,
                ..page(vec![version("ge-proton", "GE-Proton10-1", Some("2025"))])
            }),
        ),
        (
            "proton-cachyos".to_owned(),
            Err(ServiceError::new(ServiceErrorKind::Io, "boom")),
        ),
    ];
    vm.reduce(I::SelectProvider(None));
    vm.reduce(I::CatalogLoaded {
        generation: 2,
        pages,
    });
    assert!(vm.catalog_stale());
    assert!(!vm.offline(), "offline only when every provider is");
}

#[test]
fn install_passes_the_catalog_row_and_a_backend_root_then_tracks_progress() {
    loaded()
        .step(
            I::Install(key("GE-Proton10-1")),
            [E::StartInstall {
                key: key("GE-Proton10-1"),
                root: "/rw".into(),
            }],
        )
        // A second press while starting does nothing.
        .step(I::Install(key("GE-Proton10-1")), [])
        .step(
            I::InstallStarted {
                key: key("GE-Proton10-1"),
                result: Ok("op-1".into()),
            },
            [],
        )
        .assert_state(|vm| assert_eq!(vm.live_ops().collect::<Vec<_>>(), ["op-1"]))
        .step(
            I::Progress {
                op_id: "op-1".into(),
                progress: progress(InstallPhase::Downloading, 50, Some(200)),
            },
            [],
        )
        .assert_state(|vm| {
            let card = &vm.active_installs()[0];
            assert_eq!(
                card.progress.as_ref().unwrap().phase_label(),
                "Downloading 25%"
            );
        })
        .step(
            I::Progress {
                op_id: "op-1".into(),
                progress: progress(InstallPhase::Done, 200, Some(200)),
            },
            [E::LoadInstalls],
        )
        // Late snapshots after the end are ignored.
        .step(
            I::Progress {
                op_id: "op-1".into(),
                progress: progress(InstallPhase::Downloading, 1, None),
            },
            [],
        )
        .assert_state(|vm| assert_eq!(vm.live_ops().count(), 0))
        .step(I::Dismiss("op-1".into()), [])
        .assert_state(|vm| assert!(vm.active_installs().is_empty()))
        .into_inner();
}

#[test]
fn only_catalog_rows_of_installing_providers_can_install() {
    loaded()
        .step(I::Install(key("not-in-catalog")), [])
        .step(I::Install(VersionKey::new("proton-cachyos", "x")), [])
        .assert_state(|vm| assert!(vm.banners().is_empty()))
        .into_inner();
}

#[test]
fn an_offline_catalog_disables_installs_with_an_explanation() {
    let offline = CatalogPage {
        offline: true,
        ..page(vec![version("ge-proton", "GE-Proton10-1", None)])
    };
    loaded()
        .step(
            I::RefreshCatalog,
            [E::LoadCatalog {
                providers: vec!["ge-proton".into()],
                force_refresh: true,
                generation: 2,
            }],
        )
        .step(
            I::CatalogLoaded {
                generation: 2,
                pages: vec![("ge-proton".into(), Ok(offline))],
            },
            [],
        )
        .assert_state(|vm| assert!(vm.offline() && !vm.can_install()))
        .step(I::Install(key("GE-Proton10-1")), [])
        .assert_state(|vm| {
            assert_eq!(
                vm.banners(),
                [Banner::InstallOffline(OFFLINE_INSTALLS.into())]
            );
        })
        .into_inner();
}

#[test]
fn refused_installs_show_the_service_text_and_offline_is_called_out() {
    loaded()
        .step(
            I::Install(key("GE-Proton10-1")),
            [E::StartInstall {
                key: key("GE-Proton10-1"),
                root: "/rw".into(),
            }],
        )
        .step(
            I::InstallStarted {
                key: key("GE-Proton10-1"),
                result: Err(ServiceError::new(
                    ServiceErrorKind::Unavailable,
                    "offline mode is enabled",
                )),
            },
            [],
        )
        .assert_state(|vm| {
            assert_eq!(
                vm.banners(),
                [Banner::InstallOffline("offline mode is enabled".into())]
            );
            assert!(!vm.is_installing(&key("GE-Proton10-1")));
        })
        .step(
            I::Install(key("GE-Proton10-1")),
            [E::StartInstall {
                key: key("GE-Proton10-1"),
                root: "/rw".into(),
            }],
        )
        .step(
            I::InstallStarted {
                key: key("GE-Proton10-1"),
                result: Err(ServiceError::new(
                    ServiceErrorKind::Conflict,
                    "this Proton version is already being installed",
                )),
            },
            [],
        )
        .assert_state(|vm| {
            assert_eq!(
                vm.banners(),
                [Banner::InstallFailed(
                    "this Proton version is already being installed".into()
                )]
            );
        })
        .into_inner();
}

#[test]
fn no_writable_root_refuses_before_any_service_call() {
    Script::new(loaded().into_inner())
        .step(I::RootsLoaded(Ok(vec![root("/ro", false)])), [])
        .step(I::SelectRoot("/ro".into()), [])
        .step(I::Install(key("GE-Proton10-1")), [])
        .assert_state(|vm| {
            assert!(!vm.has_writable_root());
            assert_eq!(
                vm.banners(),
                [Banner::InstallFailed(NO_WRITABLE_ROOT.into())]
            );
        })
        .into_inner();
}

fn started() -> Script<ProtonManagerViewModel> {
    loaded()
        .step(
            I::Install(key("GE-Proton10-1")),
            [E::StartInstall {
                key: key("GE-Proton10-1"),
                root: "/rw".into(),
            }],
        )
        .step(
            I::InstallStarted {
                key: key("GE-Proton10-1"),
                result: Ok("op-1".into()),
            },
            [],
        )
}

#[test]
fn cancel_is_sent_once_and_waits_for_the_cancelled_phase() {
    started()
        .step(
            I::Cancel("op-1".into()),
            [E::CancelInstall {
                op_id: "op-1".into(),
            }],
        )
        .step(I::Cancel("op-1".into()), [])
        .step(
            I::CancelAnswered {
                op_id: "op-1".into(),
                result: Ok(()),
            },
            [],
        )
        .assert_state(|vm| assert_eq!(vm.live_ops().count(), 1))
        .step(
            I::Progress {
                op_id: "op-1".into(),
                progress: progress(InstallPhase::Cancelled, 0, None),
            },
            [],
        )
        .step(I::Cancel("op-1".into()), [])
        .assert_state(|vm| {
            assert_eq!(vm.active_installs()[0].phase(), InstallPhase::Cancelled);
            assert!(!vm.is_installing(&key("GE-Proton10-1")));
        })
        .into_inner();
}

#[test]
fn not_found_cancel_reads_as_nothing_to_cancel() {
    started()
        .step(
            I::Cancel("op-1".into()),
            [E::CancelInstall {
                op_id: "op-1".into(),
            }],
        )
        .step(
            I::CancelAnswered {
                op_id: "op-1".into(),
                result: Err(ServiceError::new(
                    ServiceErrorKind::NotFound,
                    "install operation was not found",
                )),
            },
            [],
        )
        .assert_state(|vm| assert_eq!(vm.banners(), [Banner::NothingToCancel]))
        .into_inner();
}

#[test]
fn a_stream_that_ends_early_fails_the_card_and_unfinished_cards_stay() {
    started()
        .step(I::Dismiss("op-1".into()), [])
        .assert_state(|vm| assert_eq!(vm.active_installs().len(), 1))
        .step(I::ProgressEnded("op-1".into()), [])
        .assert_state(|vm| {
            let card = &vm.active_installs()[0];
            assert_eq!(card.phase(), InstallPhase::Failed);
            assert_eq!(
                card.progress.as_ref().unwrap().message.as_deref(),
                Some(STREAM_LOST)
            );
        })
        .into_inner();
}

#[test]
fn load_failures_become_banners_and_reload_clears_them() {
    loaded()
        .step(
            I::InstallsLoaded(Err(ServiceError::new(ServiceErrorKind::Io, "no steam"))),
            [],
        )
        .assert_state(|vm| assert_eq!(vm.banners(), [Banner::LoadFailed("no steam".into())]))
        .step(I::Reload, [E::LoadProviders, E::LoadRoots, E::LoadInstalls])
        .assert_state(|vm| assert!(vm.banners().is_empty()))
        .into_inner();
}

#[test]
fn the_stored_default_root_wins_when_writable_and_a_pick_overrides_it() {
    let mut vm = loaded().into_inner();
    vm.reduce(I::RootsLoaded(Ok(vec![
        root("/a", true),
        root("/b", true),
        root("/c", false),
    ])));
    vm.reduce(I::DefaultsLoaded {
        provider: "ge-proton".into(),
        root: "/b".into(),
    });
    assert_eq!(vm.effective_root().unwrap().path, "/b");
    vm.reduce(I::SelectRoot("/c".into()));
    assert_eq!(
        vm.effective_root().unwrap().path,
        "/b",
        "read-only is not pickable"
    );
    vm.reduce(I::SelectRoot("/a".into()));
    assert_eq!(vm.effective_root().unwrap().path, "/a");
    assert_eq!(vm.default_root().unwrap().path, "/a");
}

#[test]
fn classification_matches_classic() {
    assert_eq!(
        classify_install_provider("GE-Proton9-27"),
        Some("ge-proton")
    );
    assert_eq!(
        classify_install_provider("proton-cachyos-10.0-20260410-slr-x86_64"),
        Some("proton-cachyos")
    );
    assert_eq!(
        classify_install_provider("ProtonCachyOS"),
        Some("proton-cachyos")
    );
    assert_eq!(
        classify_install_provider("proton-EM-10.0-37-HDR"),
        Some("proton-em")
    );
    assert_eq!(classify_install_provider("Proton 9.0"), None);
    assert_eq!(
        normalize_install_to_tag(
            "proton-cachyos-10.0-20260410-slr-x86_64_v3",
            Some("proton-cachyos")
        ),
        "cachyos-10.0-20260410-slr"
    );
    assert_eq!(
        normalize_install_to_tag("proton-EM-10.0-37-HDR", Some("proton-em")),
        "EM-10.0-37-HDR"
    );
    assert_eq!(
        normalize_install_to_tag("GE-Proton11-5-x86_64", Some("ge-proton")),
        "GE-Proton11-5"
    );
    assert_eq!(
        normalize_install_to_tag("GE-Proton9-1", Some("ge-proton")),
        "GE-Proton9-1"
    );
}

#[test]
fn installed_rows_sort_official_first_then_newest_then_natural_name() {
    let mut vm = ProtonManagerViewModel::default();
    vm.reduce(I::ProvidersLoaded(vec![provider("ge-proton", true)]));
    let mut official = tool("Proton 9.0");
    official.is_official = true;
    vm.reduce(I::InstallsLoaded(Ok(vec![
        tool("GE-Proton10-9"),
        tool("GE-Proton10-10"),
        official,
        tool("GE-Proton8-1"),
    ])));
    vm.reduce(I::CatalogLoaded {
        generation: 1,
        pages: vec![(
            "ge-proton".into(),
            Ok(page(vec![version(
                "ge-proton",
                "GE-Proton8-1",
                Some("2030"),
            )])),
        )],
    });
    let names: Vec<_> = vm
        .installed_rows()
        .into_iter()
        .map(|row| row.tool.name)
        .collect();
    assert_eq!(
        names,
        [
            "Proton 9.0",
            "GE-Proton8-1",
            "GE-Proton10-10",
            "GE-Proton10-9"
        ]
    );
}

#[test]
fn percent_is_bounded_and_unknown_without_a_size() {
    assert_eq!(
        progress(InstallPhase::Downloading, 5, Some(0)).percent(),
        None
    );
    assert_eq!(
        progress(InstallPhase::Downloading, 900, Some(100)).percent(),
        Some(100)
    );
    assert_eq!(
        progress(InstallPhase::Downloading, 5, None).phase_label(),
        "Downloading…"
    );
}

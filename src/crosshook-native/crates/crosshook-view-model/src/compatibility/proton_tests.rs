use super::*;
use crate::proton_manager::{CatalogPage, ChecksumKind, InstallProgress, ProviderInfo, RootKind};
use crate::testing::Script;
use crate::{ServiceError, ServiceErrorKind};

use ProtonManagerEffect as E;
use ProtonManagerIntent as M;
use ProtonVersionsIntent as I;

fn providers() -> Vec<ProviderInfo> {
    ["ge-proton", "proton-cachyos", "proton-em"]
        .into_iter()
        .map(|id| ProviderInfo {
            id: id.into(),
            display_name: id.into(),
            supports_install: true,
            checksum: ChecksumKind::Sha512Sidecar,
        })
        .collect()
}

fn root(path: &str) -> InstallRoot {
    InstallRoot {
        kind: RootKind::NativeSteam,
        path: path.into(),
        display: path.into(),
        writable: true,
    }
}

fn version(provider: &str, tag: &str, published: &str) -> CatalogVersion {
    CatalogVersion {
        key: VersionKey::new(provider, tag),
        published_at: Some(published.into()),
        asset_size: Some(400 << 20),
    }
}

fn tool(name: &str, official: bool) -> InstalledTool {
    InstalledTool {
        name: name.into(),
        path: format!("/steam/compatibilitytools.d/{name}"),
        display: String::new(),
        is_official: official,
    }
}

fn page(versions: Vec<CatalogVersion>, stale: bool, offline: bool) -> CatalogPage {
    CatalogPage {
        versions,
        stale,
        offline,
    }
}

fn catalog(generation: u64, provider: &str, page: Result<CatalogPage, ServiceError>) -> I {
    I::Service(M::CatalogLoaded {
        generation,
        pages: vec![(provider.into(), page)],
    })
}

fn load(provider: &str, generation: u64, force_refresh: bool) -> E {
    E::LoadCatalog {
        providers: vec![provider.into()],
        force_refresh,
        generation,
    }
}

fn mount_effects() -> [E; 4] {
    [
        E::LoadDefaults,
        E::LoadProviders,
        E::LoadRoots,
        E::LoadInstalls,
    ]
}

/// Mounted with the providers, one writable root, the given installs and GE-Proton releases.
fn loaded(installs: Vec<InstalledTool>, versions: Vec<CatalogVersion>) -> ProtonVersionsViewModel {
    Script::new(ProtonVersionsViewModel::default())
        .step(I::Mount, mount_effects())
        .step(
            I::Service(M::ProvidersLoaded(providers())),
            [load("ge-proton", 1, false)],
        )
        .step(I::Service(M::RootsLoaded(Ok(vec![root("/steam/ct")]))), [])
        .step(I::Service(M::InstallsLoaded(Ok(installs))), [])
        .step(
            catalog(1, "ge-proton", Ok(page(versions, false, false))),
            [],
        )
        .into_inner()
}

fn error(kind: ServiceErrorKind, message: &str) -> ServiceError {
    ServiceError {
        kind,
        message: message.into(),
    }
}

#[test]
fn mount_reads_ge_proton_first_even_when_the_stored_default_differs() {
    let _ = Script::new(ProtonVersionsViewModel::default())
        .step(I::Mount, mount_effects())
        .step(I::Mount, [])
        .step(
            I::Service(M::DefaultsLoaded {
                provider: "proton-em".into(),
                root: "/steam/ct".into(),
            }),
            [],
        )
        .step(
            I::Service(M::ProvidersLoaded(providers())),
            [load("ge-proton", 1, false)],
        )
        .assert_state(|vm| {
            assert!(vm.mounted());
            assert_eq!(vm.source(), CatalogSource::GeProton);
            assert_eq!(vm.manager().selected_provider(), Some("ge-proton"));
            assert_eq!(vm.available_meta(), "Loading…");
        });
}

#[test]
fn picking_a_source_reads_its_catalog_and_picking_it_again_does_nothing() {
    let vm = loaded(
        vec![],
        vec![version("ge-proton", "GE-Proton10-1", "2026-01-01")],
    );
    let _ = Script::new(vm)
        .step(
            I::PickSource(CatalogSource::ProtonCachyos),
            [load("proton-cachyos", 2, false)],
        )
        .step(I::PickSource(CatalogSource::ProtonCachyos), [])
        .assert_state(|vm| assert_eq!(vm.source().label(), "Proton-CachyOS"));
}

#[test]
fn a_source_picked_before_the_providers_arrive_is_the_first_catalog_read() {
    let _ = Script::new(ProtonVersionsViewModel::default())
        .step(I::Mount, mount_effects())
        .step(
            I::Service(M::DefaultsLoaded {
                provider: String::new(),
                root: "/steam/ct".into(),
            }),
            [],
        )
        .step(I::PickSource(CatalogSource::ProtonCachyos), [])
        .step(
            I::Service(M::ProvidersLoaded(providers())),
            [load("proton-cachyos", 1, false)],
        )
        .step(
            I::Service(M::RootsLoaded(Ok(vec![root("/other"), root("/steam/ct")]))),
            [],
        )
        .assert_state(|vm| {
            // The stored root default survived the re-seed.
            assert_eq!(
                vm.target().map(|root| root.path.as_str()),
                Some("/steam/ct")
            );
        });
}

#[test]
fn every_release_is_listed_and_installed_ones_match_like_classic() {
    let vm = loaded(
        vec![
            tool("GE-Proton10-2-x86_64", false),
            tool("proton-cachyos-10.0-20260101-slr-x86_64_v3", false),
        ],
        vec![
            version("ge-proton", "GE-Proton10-3", "2026-03-01"),
            version("ge-proton", "GE-Proton10-2", "2026-02-01"),
        ],
    );
    let rows = vm.versions();
    let summary: Vec<(&str, bool)> = rows
        .iter()
        .map(|row| (row.version.key.version.as_str(), row.installed))
        .collect();
    assert_eq!(summary, [("GE-Proton10-3", false), ("GE-Proton10-2", true)]);
    assert_eq!(vm.available_meta(), "2 versions");
    assert!(vm.can_install());
    assert_eq!(vm.empty_line(), None);
}

#[test]
fn installed_tools_are_ordered_official_first_then_by_name_then_by_path() {
    let vm = loaded(
        vec![
            tool("proton-cachyos-b", false),
            tool("Proton 9.0", true),
            tool("GE-Proton9-1", false),
            tool("ge-proton9-1", false),
        ],
        vec![],
    );
    let names: Vec<&str> = vm.installed().iter().map(|t| t.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "Proton 9.0",
            "GE-Proton9-1",
            "ge-proton9-1",
            "proton-cachyos-b"
        ]
    );
    assert_eq!(vm.empty_line(), Some(EMPTY));
    assert_eq!(vm.available_meta(), "0 versions");
}

#[test]
fn one_install_at_a_time_and_its_outcome_stays_until_dismissed() {
    let first = VersionKey::new("ge-proton", "GE-Proton10-3");
    let second = VersionKey::new("ge-proton", "GE-Proton10-2");
    let vm = loaded(
        vec![],
        vec![
            version("ge-proton", "GE-Proton10-3", "2026-03-01"),
            version("ge-proton", "GE-Proton10-2", "2026-02-01"),
        ],
    );
    let _ = Script::new(vm)
        .step(
            I::Install(first.clone()),
            [E::StartInstall {
                key: first.clone(),
                root: "/steam/ct".into(),
            }],
        )
        .assert_state(|vm| {
            assert!(!vm.can_install());
            assert_eq!(vm.versions()[0].installing.as_deref(), Some("Installing…"));
        })
        .step(I::Install(second.clone()), [])
        .step(
            I::Service(M::InstallStarted {
                key: first.clone(),
                result: Ok("op-1".into()),
            }),
            [],
        )
        .step(
            I::Service(M::Progress {
                op_id: "op-1".into(),
                progress: InstallProgress {
                    phase: InstallPhase::Downloading,
                    bytes_done: 50,
                    bytes_total: Some(100),
                    message: None,
                },
            }),
            [],
        )
        .assert_state(|vm| {
            assert_eq!(
                vm.versions()[0].installing.as_deref(),
                Some("Downloading 50%")
            );
            assert!(vm.outcomes().is_empty());
        })
        .step(
            I::Service(M::Progress {
                op_id: "op-1".into(),
                progress: InstallProgress {
                    phase: InstallPhase::Done,
                    bytes_done: 100,
                    bytes_total: Some(100),
                    message: None,
                },
            }),
            [E::LoadInstalls],
        )
        .assert_state(|vm| {
            let outcomes = vm.outcomes();
            assert_eq!(outcomes.len(), 1);
            assert!(outcomes[0].success);
            assert_eq!(outcomes[0].text, "Installed GE-Proton10-3.");
            assert!(vm.can_install());
        })
        .step(I::Dismiss("op-1".into()), [])
        .assert_state(|vm| assert!(vm.outcomes().is_empty()));
}

#[test]
fn a_failed_install_reads_its_reason() {
    let key = VersionKey::new("ge-proton", "GE-Proton10-3");
    let vm = loaded(
        vec![],
        vec![version("ge-proton", "GE-Proton10-3", "2026-03-01")],
    );
    let _ = Script::new(vm)
        .step(
            I::Install(key.clone()),
            [E::StartInstall {
                key: key.clone(),
                root: "/steam/ct".into(),
            }],
        )
        .step(
            I::Service(M::InstallStarted {
                key,
                result: Ok("op-1".into()),
            }),
            [],
        )
        .step(
            I::Service(M::Progress {
                op_id: "op-1".into(),
                progress: InstallProgress {
                    phase: InstallPhase::Failed,
                    bytes_done: 0,
                    bytes_total: None,
                    message: Some("checksum mismatch".into()),
                },
            }),
            [],
        )
        .assert_state(|vm| {
            let outcomes = vm.outcomes();
            assert!(!outcomes[0].success);
            assert_eq!(outcomes[0].text, "Install failed: checksum mismatch");
        });
}

#[test]
fn a_refused_install_shows_the_services_text_until_dismissed() {
    let key = VersionKey::new("ge-proton", "GE-Proton10-3");
    let vm = loaded(
        vec![],
        vec![version("ge-proton", "GE-Proton10-3", "2026-03-01")],
    );
    let _ = Script::new(vm)
        .step(
            I::Install(key.clone()),
            [E::StartInstall {
                key: key.clone(),
                root: "/steam/ct".into(),
            }],
        )
        .step(
            I::Service(M::InstallStarted {
                key,
                result: Err(error(ServiceErrorKind::Conflict, "already installing")),
            }),
            [],
        )
        .assert_state(|vm| {
            assert_eq!(vm.refusal(), Some("Install failed: already installing"));
            assert!(vm.can_install());
        })
        .step(I::DismissRefusal, [])
        .assert_state(|vm| assert_eq!(vm.refusal(), None));
}

#[test]
fn offline_shows_the_cached_line_and_refuses_installs_without_a_call() {
    let key = VersionKey::new("ge-proton", "GE-Proton10-3");
    let vm = Script::new(ProtonVersionsViewModel::default())
        .step(I::Mount, mount_effects())
        .step(
            I::Service(M::ProvidersLoaded(providers())),
            [load("ge-proton", 1, false)],
        )
        .step(I::Service(M::RootsLoaded(Ok(vec![root("/steam/ct")]))), [])
        .step(
            catalog(
                1,
                "ge-proton",
                Ok(page(
                    vec![version("ge-proton", "GE-Proton10-3", "2026-03-01")],
                    true,
                    true,
                )),
            ),
            [],
        )
        .assert_state(|vm| {
            assert_eq!(vm.cache_line(), Some(OFFLINE_LINE));
            assert!(!vm.can_install());
        })
        .step(I::Install(key), [])
        .into_inner();
    assert!(vm
        .refusal()
        .is_some_and(|text| text.starts_with("Install failed: Offline")));
}

#[test]
fn offline_with_nothing_cached_says_so_and_stale_says_refresh() {
    let vm = Script::new(ProtonVersionsViewModel::default())
        .step(I::Mount, mount_effects())
        .step(
            I::Service(M::ProvidersLoaded(providers())),
            [load("ge-proton", 1, false)],
        )
        .step(catalog(1, "ge-proton", Ok(page(vec![], false, true))), [])
        .assert_state(|vm| assert_eq!(vm.empty_line(), Some(OFFLINE_EMPTY)))
        .step(I::Refresh, [load("ge-proton", 2, true)])
        .step(
            catalog(
                2,
                "ge-proton",
                Ok(page(
                    vec![version("ge-proton", "A", "2026-01-01")],
                    true,
                    false,
                )),
            ),
            [],
        )
        .into_inner();
    assert_eq!(vm.cache_line(), Some(STALE_LINE));
}

#[test]
fn a_failed_catalog_read_shows_its_error_and_only_the_newest_answer_counts() {
    let _ = Script::new(ProtonVersionsViewModel::default())
        .step(I::Mount, mount_effects())
        .step(
            I::Service(M::ProvidersLoaded(providers())),
            [load("ge-proton", 1, false)],
        )
        .step(
            I::PickSource(CatalogSource::ProtonCachyos),
            [load("proton-cachyos", 2, false)],
        )
        // The superseded GE-Proton answer is ignored, error and all.
        .step(
            catalog(
                1,
                "ge-proton",
                Err(error(ServiceErrorKind::Internal, "old")),
            ),
            [],
        )
        .assert_state(|vm| assert_eq!(vm.catalog_error(), None))
        .step(
            catalog(
                2,
                "proton-cachyos",
                Err(error(ServiceErrorKind::Internal, "HTTP 503")),
            ),
            [],
        )
        .assert_state(|vm| {
            assert_eq!(vm.catalog_error(), Some("HTTP 503"));
            assert_eq!(vm.empty_line(), None);
        })
        .step(I::Refresh, [load("proton-cachyos", 3, true)])
        .assert_state(|vm| assert_eq!(vm.catalog_error(), None));
}

#[test]
fn a_failed_installed_list_read_is_reported() {
    let _ = Script::new(ProtonVersionsViewModel::default())
        .step(I::Mount, mount_effects())
        .step(
            I::Service(M::InstallsLoaded(Err(error(
                ServiceErrorKind::Internal,
                "could not read Steam libraries",
            )))),
            [],
        )
        .assert_state(|vm| {
            assert_eq!(
                vm.load_errors().collect::<Vec<_>>(),
                ["could not read Steam libraries"]
            );
            assert!(vm.installed().is_empty());
        });
}

#[test]
fn reload_reads_everything_again_once_mounted() {
    let vm = loaded(
        vec![],
        vec![version("ge-proton", "GE-Proton10-3", "2026-03-01")],
    );
    let _ = Script::new(ProtonVersionsViewModel::default())
        .step(I::Reload, [])
        .into_inner();
    let _ = Script::new(vm)
        .step(I::Reload, [E::LoadProviders, E::LoadRoots, E::LoadInstalls])
        .step(
            I::Service(M::ProvidersLoaded(providers())),
            [load("ge-proton", 2, false)],
        );
}

#[test]
fn a_failed_read_is_not_called_offline_and_a_later_success_clears_load_errors() {
    let _ = Script::new(ProtonVersionsViewModel::default())
        .step(I::Mount, mount_effects())
        .step(
            I::Service(M::ProvidersLoaded(providers())),
            [load("ge-proton", 1, false)],
        )
        .step(
            catalog(
                1,
                "ge-proton",
                Err(error(ServiceErrorKind::Internal, "HTTP 503")),
            ),
            [],
        )
        .assert_state(|vm| assert_eq!(vm.cache_line(), None))
        .step(
            I::Service(M::InstallsLoaded(Err(error(
                ServiceErrorKind::Internal,
                "busy",
            )))),
            [],
        )
        .assert_state(|vm| assert_eq!(vm.load_errors().count(), 1))
        .step(I::Service(M::InstallsLoaded(Ok(vec![]))), [])
        .assert_state(|vm| assert_eq!(vm.load_errors().count(), 0));
}

#[test]
fn a_finished_install_stays_installed_until_the_list_is_read_again() {
    let key = VersionKey::new("ge-proton", "GE-Proton10-3");
    let vm = loaded(
        vec![],
        vec![version("ge-proton", "GE-Proton10-3", "2026-03-01")],
    );
    let _ = Script::new(vm)
        .step(
            I::Install(key.clone()),
            [E::StartInstall {
                key: key.clone(),
                root: "/steam/ct".into(),
            }],
        )
        .step(
            I::Service(M::InstallStarted {
                key,
                result: Ok("op-1".into()),
            }),
            [],
        )
        .step(
            I::Service(M::Progress {
                op_id: "op-1".into(),
                progress: InstallProgress {
                    phase: InstallPhase::Done,
                    bytes_done: 1,
                    bytes_total: Some(1),
                    message: None,
                },
            }),
            [E::LoadInstalls],
        )
        .assert_state(|vm| assert!(vm.versions()[0].installed))
        // Uninstalled elsewhere before the reread: the refreshed list wins, outcome still shown.
        .step(I::Service(M::InstallsLoaded(Ok(vec![]))), [])
        .assert_state(|vm| {
            assert!(!vm.versions()[0].installed);
            assert_eq!(vm.outcomes().len(), 1);
            assert!(vm.can_install());
        });
}

#[test]
fn a_dismissed_refusal_does_not_come_back_on_an_ignored_install() {
    let vm = loaded(
        vec![],
        vec![version("ge-proton", "GE-Proton10-3", "2026-03-01")],
    );
    let _ = Script::new(vm)
        .step(
            I::Service(M::InstallStarted {
                key: VersionKey::new("ge-proton", "GE-Proton10-3"),
                result: Err(error(ServiceErrorKind::Conflict, "busy")),
            }),
            [],
        )
        .step(I::DismissRefusal, [])
        // Not in the catalog: the manager ignores it and raises nothing.
        .step(I::Install(VersionKey::new("ge-proton", "missing")), [])
        .assert_state(|vm| assert_eq!(vm.refusal(), None));
}

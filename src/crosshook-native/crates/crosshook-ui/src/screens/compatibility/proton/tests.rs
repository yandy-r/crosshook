//! The Proton tab on the Compatibility page: loaded on first show, the source toggle, installs
//! through the Proton Manager's runner, offline and stale lines, and the installed list over a
//! fixture Steam library through the production port.

use std::cell::RefCell;
use std::future::ready;
use std::rc::Rc;
use std::time::Duration;

use crosshook_view_model::proton_manager::migration::{
    BatchSummary, MigrationRequest, MigrationScan, RowOutcome,
};
use crosshook_view_model::proton_manager::{
    CatalogPage, CatalogVersion, ChecksumKind, InstallPhase, InstallProgress, InstallRoot,
    InstalledTool, ProviderInfo, RootKind, UninstallPlan, VersionKey,
};
use crosshook_view_model::ServiceError;
use gpui::{Entity, TestAppContext};
use tokio::sync::mpsc::UnboundedSender;

use super::super::tests::{open, Answer, Fake as Reports, Harness};
use crate::bridge::{
    LocalFuture, ProgressFeed, ProgressFeeds, ProtonDefaults, ProtonManagerEffects,
    ProtonManagerPort,
};
use crate::screens::proton_manager::ProtonManagerHost;
use crate::testing::{self, FixtureApp};

/// What the fake Proton services hold and what they were asked.
#[derive(Default)]
struct Backend {
    installed: Vec<InstalledTool>,
    offline: bool,
    stale: bool,
    catalog_loads: Vec<(String, bool)>,
    installs: Vec<(VersionKey, String)>,
    feeds: Vec<UnboundedSender<InstallProgress>>,
}

#[derive(Clone, Default)]
struct Services(Rc<RefCell<Backend>>);

const ROOT: &str = "/home/u/.steam/root/compatibilitytools.d";

impl ProtonManagerPort for Services {
    fn defaults(&self) -> LocalFuture<Result<ProtonDefaults, ServiceError>> {
        // A stored default the panel must not follow (it always opens on GE-Proton).
        Box::pin(ready(Ok(ProtonDefaults {
            provider: "proton-cachyos".into(),
            root: String::new(),
        })))
    }
    fn providers(&self) -> LocalFuture<Vec<ProviderInfo>> {
        let provider = |id: &str| ProviderInfo {
            id: id.into(),
            display_name: id.into(),
            supports_install: true,
            checksum: ChecksumKind::Sha512Sidecar,
        };
        Box::pin(ready(vec![
            provider("ge-proton"),
            provider("proton-cachyos"),
        ]))
    }
    fn roots(&self) -> LocalFuture<Result<Vec<InstallRoot>, ServiceError>> {
        Box::pin(ready(Ok(vec![InstallRoot {
            kind: RootKind::NativeSteam,
            path: ROOT.into(),
            display: "~/.steam/root/compatibilitytools.d".into(),
            writable: true,
        }])))
    }
    fn installs(&self) -> LocalFuture<Result<Vec<InstalledTool>, ServiceError>> {
        Box::pin(ready(Ok(self.0.borrow().installed.clone())))
    }
    fn catalog(
        &self,
        provider: String,
        force: bool,
    ) -> LocalFuture<Result<CatalogPage, ServiceError>> {
        let mut backend = self.0.borrow_mut();
        backend.catalog_loads.push((provider.clone(), force));
        let prefix = if provider == "ge-proton" {
            "GE-Proton10-"
        } else {
            "cachyos-10.0-"
        };
        let versions = (1..=3)
            .rev()
            .map(|n| CatalogVersion {
                key: VersionKey::new(provider.clone(), format!("{prefix}{n}")),
                published_at: Some(format!("2026-0{n}-01T00:00:00Z")),
                asset_size: Some(400 << 20),
            })
            .collect();
        Box::pin(ready(Ok(CatalogPage {
            versions,
            stale: backend.stale,
            offline: backend.offline,
        })))
    }
    fn start_install(
        &self,
        key: VersionKey,
        root: String,
    ) -> LocalFuture<Result<(String, ProgressFeed), ServiceError>> {
        let mut backend = self.0.borrow_mut();
        backend.installs.push((key, root));
        let (tx, feed) = ProgressFeed::scripted();
        backend.feeds.push(tx);
        Box::pin(ready(Ok((format!("op-{}", backend.feeds.len()), feed))))
    }
    fn cancel(&self, _: String) -> LocalFuture<Result<(), ServiceError>> {
        unreachable!("the Proton tab has no cancel")
    }
    fn plan_uninstall(&self, _: String) -> LocalFuture<Result<UninstallPlan, ServiceError>> {
        unreachable!("the Proton tab never uninstalls")
    }
    fn uninstall(&self, _: String) -> LocalFuture<Result<(), ServiceError>> {
        unreachable!("the Proton tab never uninstalls")
    }
    fn migration_scan(&self) -> LocalFuture<Result<MigrationScan, ServiceError>> {
        unreachable!("the Proton tab never migrates")
    }
    fn migration_apply(
        &self,
        _: MigrationRequest,
    ) -> LocalFuture<Result<RowOutcome, ServiceError>> {
        unreachable!("the Proton tab never migrates")
    }
    fn migration_apply_batch(
        &self,
        _: Vec<MigrationRequest>,
    ) -> LocalFuture<Result<BatchSummary, ServiceError>> {
        unreachable!("the Proton tab never migrates")
    }
}

fn manager_host(port: impl ProtonManagerPort) -> ProtonManagerHost {
    let feeds = ProgressFeeds::default();
    ProtonManagerHost {
        runner: Rc::new(ProtonManagerEffects::new(port, feeds.clone())),
        feeds,
    }
}

fn tool(name: &str, official: bool) -> InstalledTool {
    InstalledTool {
        name: name.into(),
        path: format!("{ROOT}/{name}"),
        display: format!("~/.steam/root/compatibilitytools.d/{name}"),
        is_official: official,
    }
}

fn open_with(
    cx: &mut TestAppContext,
    backend: Backend,
) -> (testing::Simulator, Entity<Harness>, Rc<RefCell<Backend>>) {
    let services = Services(Rc::new(RefCell::new(backend)));
    let backend = services.0.clone();
    let (mut host, _) = Reports::host(Answer::Reports(Vec::new()));
    host.proton = Some(manager_host(services));
    let (sim, harness) = open(cx, host);
    (sim, harness, backend)
}

fn show_proton(sim: &testing::Simulator, cx: &mut TestAppContext) {
    sim.click(cx, "compatibility.tab.1");
    cx.run_until_parked();
}

#[gpui::test]
fn the_tab_loads_on_first_show_and_keeps_its_state_across_switches(cx: &mut TestAppContext) {
    let (sim, harness, backend) = open_with(
        cx,
        Backend {
            installed: vec![tool("GE-Proton10-2", false), tool("Proton 9.0", true)],
            ..Backend::default()
        },
    );
    assert!(
        backend.borrow().catalog_loads.is_empty(),
        "a Trainer-only visit never reads the catalog"
    );
    assert!(sim.drawn(cx, "pill:Source: GE-Proton").is_none());

    show_proton(&sim, cx);
    assert_eq!(
        backend.borrow().catalog_loads,
        [("ge-proton".to_owned(), false)]
    );
    for text in [
        "Proton runtime catalog",
        "Install compatibility tools without leaving Compatibility",
        "pill:Active: Proton",
        "pill:2 installed",
        "pill:Target: ~/.steam/root/compatibilitytools.d",
        "pill:Source: GE-Proton",
        "status:3 versions",
        "version:GE-Proton10-3, 400 MB, Install",
        "version:GE-Proton10-2, 400 MB, Installed",
        "installed:Proton 9.0",
        "installed:GE-Proton10-2",
    ] {
        assert!(sim.drawn(cx, text).is_some(), "{text} is drawn");
    }
    assert_eq!(
        sim.find(cx, "compatibility.proton.installed").label(),
        Some("Installed Proton versions")
    );

    sim.click(cx, "compatibility.tab.0");
    show_proton(&sim, cx);
    assert_eq!(
        backend.borrow().catalog_loads.len(),
        1,
        "shown again, not reloaded"
    );
    assert!(sim.drawn(cx, "pill:Source: GE-Proton").is_some());

    // Entering the route again picks up an install made elsewhere (the Proton Manager page).
    backend
        .borrow_mut()
        .installed
        .push(tool("GE-Proton10-3", false));
    harness.update(cx, |harness, cx| {
        harness
            .screen
            .update(cx, |screen, cx| screen.set_active(true, cx));
    });
    cx.run_until_parked();
    assert_eq!(backend.borrow().catalog_loads.len(), 2);
    assert!(sim.drawn(cx, "pill:3 installed").is_some());
    assert!(sim
        .drawn(cx, "version:GE-Proton10-3, 400 MB, Installed")
        .is_some());
}

#[gpui::test]
fn the_source_toggle_reads_proton_cachyos_and_refresh_bypasses_the_cache(cx: &mut TestAppContext) {
    let (sim, _, backend) = open_with(cx, Backend::default());
    show_proton(&sim, cx);
    sim.click(cx, "compatibility.proton.source.1");
    cx.run_until_parked();
    assert!(sim.drawn(cx, "pill:Source: Proton-CachyOS").is_some());
    assert!(sim
        .drawn(cx, "version:cachyos-10.0-3, 400 MB, Install")
        .is_some());
    sim.click(cx, "compatibility.proton.refresh");
    cx.run_until_parked();
    assert_eq!(
        backend.borrow().catalog_loads,
        [
            ("ge-proton".to_owned(), false),
            ("proton-cachyos".to_owned(), false),
            ("proton-cachyos".to_owned(), true),
        ]
    );
}

#[gpui::test]
fn an_install_runs_one_supervised_job_and_reports_its_outcome(cx: &mut TestAppContext) {
    let (sim, harness, backend) = open_with(cx, Backend::default());
    show_proton(&sim, cx);
    sim.click(cx, ("compatibility.proton.install", 0usize));
    cx.run_until_parked();
    assert_eq!(
        backend.borrow().installs,
        [(
            VersionKey::new("ge-proton", "GE-Proton10-3"),
            ROOT.to_owned()
        )],
        "the catalog row and the backend's own root, nothing else"
    );
    // One at a time: a second row's button does nothing while the first runs.
    sim.click(cx, ("compatibility.proton.install", 1usize));
    cx.run_until_parked();
    assert_eq!(backend.borrow().installs.len(), 1);

    let feed = backend.borrow().feeds[0].clone();
    feed.send(InstallProgress {
        phase: InstallPhase::Downloading,
        bytes_done: 25,
        bytes_total: Some(100),
        message: None,
    })
    .unwrap();
    cx.run_until_parked();
    assert!(sim
        .drawn(cx, "version:GE-Proton10-3, 400 MB, Downloading 25%")
        .is_some());

    backend.borrow_mut().installed = vec![tool("GE-Proton10-3", false)];
    feed.send(InstallProgress {
        phase: InstallPhase::Done,
        bytes_done: 100,
        bytes_total: Some(100),
        message: None,
    })
    .unwrap();
    cx.run_until_parked();
    assert!(sim.drawn(cx, "status:Installed GE-Proton10-3.").is_some());
    assert!(sim
        .drawn(cx, "version:GE-Proton10-3, 400 MB, Installed")
        .is_some());
    assert!(sim.drawn(cx, "pill:1 installed").is_some());

    sim.click(cx, "compatibility.proton.dismiss.0");
    cx.run_until_parked();
    assert!(sim.drawn(cx, "status:Installed GE-Proton10-3.").is_none());
    let live = harness.read_with(cx, |harness, cx| {
        let screen = harness.screen.read(cx);
        let panel = screen.proton.clone().expect("linked");
        panel.read(cx).view_model().manager().live_ops().count()
    });
    assert_eq!(live, 0);
}

#[gpui::test]
fn offline_shows_the_cached_line_and_installs_stay_disabled(cx: &mut TestAppContext) {
    let (sim, _, backend) = open_with(
        cx,
        Backend {
            offline: true,
            stale: true,
            ..Backend::default()
        },
    );
    show_proton(&sim, cx);
    assert!(sim
        .drawn(cx, "status:Offline — showing cached versions.")
        .is_some());
    assert!(sim
        .drawn(cx, "version:GE-Proton10-3, 400 MB, Install")
        .is_some());
    sim.click(cx, ("compatibility.proton.install", 0usize));
    cx.run_until_parked();
    assert!(
        backend.borrow().installs.is_empty(),
        "offline never starts an install"
    );
}

/// Waits (bounded) until the production port's off-thread install scan has answered.
fn wait_for_installs(cx: &mut TestAppContext, fixture: &FixtureApp, harness: &Entity<Harness>) {
    let panel = harness.read_with(cx, |harness, cx| {
        harness.screen.read(cx).proton.clone().expect("linked")
    });
    let loaded = |panel: &super::ProtonVersionsPanel| !panel.view_model().installed().is_empty();
    if panel.read_with(cx, |panel, _| loaded(panel)) {
        return;
    }
    let (tx, rx) = tokio::sync::oneshot::channel();
    let mut tx = Some(tx);
    let _observation = cx.update(|cx| {
        cx.observe(&panel, move |panel, cx| {
            if loaded(panel.read(cx)) {
                if let Some(tx) = tx.take() {
                    _ = tx.send(());
                }
            }
        })
    });
    let wait = fixture
        .app()
        .spawn(async move { tokio::time::timeout(Duration::from_secs(10), rx).await });
    cx.foreground_executor()
        .block_test(wait)
        .unwrap()
        .expect("installs listed")
        .unwrap();
    cx.run_until_parked();
}

#[gpui::test]
#[allow(clippy::disallowed_methods)] // builds the fixture Steam library on the test thread
fn the_tab_lists_the_same_installs_as_classic_for_the_fixture_steam_library(
    cx: &mut TestAppContext,
) {
    cx.executor().allow_parking();
    let fixture = testing::fixture_app().expect("fixture app");
    let steam = tempfile::tempdir().expect("steam root");
    for (dir, name) in [
        ("compatibilitytools.d", "GE-Proton10-3"),
        (
            "compatibilitytools.d",
            "proton-cachyos-10.0-20260101-slr-x86_64_v3",
        ),
        ("compatibilitytools.d", "Aardvark-Custom"),
        ("steamapps/common", "Proton 9.0"),
    ] {
        let tool = steam.path().join(dir).join(name);
        std::fs::create_dir_all(&tool).unwrap(); // allow: ui-layering fixture Steam library
        std::fs::write(tool.join("proton"), b"#!/bin/sh\n").unwrap(); // allow: ui-layering fixture Steam library
    }
    // What the Steam service's `list_proton_installs` answers for this library (system roots
    // included).
    let steam_service = fixture.app().services().steam.clone();
    let classic = fixture
        .block_on(
            steam_service.list_proton_installs(Some(steam.path().to_string_lossy().into_owned())),
        )
        .expect("installs");

    let port = crate::bridge::AppProtonManager::for_fixture_steam(&fixture, steam.path());
    let (mut host, _) = Reports::host(Answer::Reports(Vec::new()));
    host.proton = Some(manager_host(port));
    let (sim, harness) = open(cx, host);
    show_proton(&sim, cx);
    wait_for_installs(cx, &fixture, &harness);

    let listed: Vec<(String, bool)> = harness.read_with(cx, |harness, cx| {
        let screen = harness.screen.read(cx);
        let panel = screen.proton.clone().expect("linked");
        let panel = panel.read(cx);
        panel
            .view_model()
            .installed()
            .into_iter()
            .map(|tool| (tool.name.clone(), tool.is_official))
            .collect()
    });
    let mut expected: Vec<(String, bool)> = classic
        .iter()
        .map(|install| (install.name.clone(), install.is_official))
        .collect();
    expected.sort();
    let mut same = listed.clone();
    same.sort();
    assert_eq!(same, expected, "the same installs as Classic");

    // The order of the fixture's own tools: official first, then by name.
    let fixture_only: Vec<&str> = listed
        .iter()
        .map(|(name, _)| name.as_str())
        .filter(|name| {
            [
                "GE-Proton10-3",
                "proton-cachyos-10.0-20260101-slr-x86_64_v3",
                "Aardvark-Custom",
                "Proton 9.0",
            ]
            .contains(name)
        })
        .collect();
    assert_eq!(
        fixture_only,
        [
            "Proton 9.0",
            "Aardvark-Custom",
            "GE-Proton10-3",
            "proton-cachyos-10.0-20260101-slr-x86_64_v3",
        ]
    );
    assert!(sim.drawn(cx, "installed:Aardvark-Custom").is_some());
}

use std::cell::RefCell;
use std::rc::Rc;
use std::task::{Context, Poll, Waker};

use crosshook_view_model::proton_manager::migration::{
    BatchSummary, MigrationEffect, MigrationIntent, MigrationRequest, MigrationScan, ProtonField,
    RowOutcome,
};
use crosshook_view_model::proton_manager::{
    CatalogPage, InstallPhase, InstallProgress, InstallRoot, InstalledTool,
    ProtonManagerEffect as Effect, ProtonManagerIntent as Intent, ProviderInfo, UninstallPlan,
    VersionKey,
};
use crosshook_view_model::{ServiceError, ServiceErrorKind};

use super::*;

/// Polls a future that the fake port resolves without a runtime.
fn ready<T>(future: LocalFuture<T>) -> T {
    let mut future = future;
    match future
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
    {
        Poll::Ready(value) => value,
        Poll::Pending => panic!("fake port futures resolve at once"),
    }
}

#[derive(Default)]
struct Fake {
    catalog_calls: RefCell<Vec<(String, bool)>>,
    cancel_result: RefCell<Option<Result<(), ServiceError>>>,
}

impl ProtonManagerPort for Rc<Fake> {
    fn defaults(&self) -> LocalFuture<Result<ProtonDefaults, ServiceError>> {
        Box::pin(async { Err(ServiceError::new(ServiceErrorKind::Io, "unreadable")) })
    }
    fn providers(&self) -> LocalFuture<Vec<ProviderInfo>> {
        Box::pin(async { Vec::new() })
    }
    fn roots(&self) -> LocalFuture<Result<Vec<InstallRoot>, ServiceError>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn installs(&self) -> LocalFuture<Result<Vec<InstalledTool>, ServiceError>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn catalog(
        &self,
        provider: String,
        force: bool,
    ) -> LocalFuture<Result<CatalogPage, ServiceError>> {
        self.catalog_calls
            .borrow_mut()
            .push((provider.clone(), force));
        Box::pin(async move {
            if provider == "broken" {
                Err(ServiceError::new(ServiceErrorKind::Io, "fetch failed"))
            } else {
                Ok(CatalogPage::default())
            }
        })
    }
    fn start_install(
        &self,
        key: VersionKey,
        _root: String,
    ) -> LocalFuture<Result<(String, ProgressFeed), ServiceError>> {
        Box::pin(async move {
            let (_, feed) = ProgressFeed::scripted();
            Ok((format!("op-{}", key.version), feed))
        })
    }
    fn cancel(&self, _op_id: String) -> LocalFuture<Result<(), ServiceError>> {
        let result = self.cancel_result.borrow_mut().take().unwrap_or(Ok(()));
        Box::pin(async move { result })
    }
    fn plan_uninstall(&self, path: String) -> LocalFuture<Result<UninstallPlan, ServiceError>> {
        Box::pin(async move {
            Ok(UninstallPlan {
                conflicting_app_ids: vec![path],
            })
        })
    }
    fn uninstall(&self, _path: String) -> LocalFuture<Result<(), ServiceError>> {
        Box::pin(async { Err(ServiceError::validation("tool_path", "refused")) })
    }
    fn migration_scan(&self) -> LocalFuture<Result<MigrationScan, ServiceError>> {
        Box::pin(async { Ok(MigrationScan::default()) })
    }
    fn migration_apply(
        &self,
        request: MigrationRequest,
    ) -> LocalFuture<Result<RowOutcome, ServiceError>> {
        Box::pin(async move { Ok(RowOutcome::Failed(request.profile_name)) })
    }
    fn migration_apply_batch(
        &self,
        requests: Vec<MigrationRequest>,
    ) -> LocalFuture<Result<BatchSummary, ServiceError>> {
        Box::pin(async move {
            Ok(BatchSummary {
                applied: requests.len(),
                ..BatchSummary::default()
            })
        })
    }
}

fn runner() -> (Rc<Fake>, ProgressFeeds, ProtonManagerEffects<Rc<Fake>>) {
    let fake = Rc::new(Fake::default());
    let feeds = ProgressFeeds::default();
    let runner = ProtonManagerEffects::new(fake.clone(), feeds.clone());
    (fake, feeds, runner)
}

#[test]
fn unreadable_defaults_fall_back_to_none() {
    let (_, _, runner) = runner();
    assert_eq!(
        ready(runner.run(Effect::LoadDefaults)),
        Some(Intent::DefaultsLoaded {
            provider: String::new(),
            root: String::new(),
        })
    );
}

#[test]
fn the_catalog_fans_out_in_order_and_keeps_per_provider_errors() {
    let (fake, _, runner) = runner();
    let answer = ready(runner.run(Effect::LoadCatalog {
        providers: vec!["ge-proton".into(), "broken".into()],
        force_refresh: true,
        generation: 7,
    }));
    assert_eq!(
        *fake.catalog_calls.borrow(),
        [("ge-proton".to_owned(), true), ("broken".to_owned(), true)]
    );
    let Some(Intent::CatalogLoaded { generation, pages }) = answer else {
        panic!("catalog answer");
    };
    assert_eq!(generation, 7);
    assert_eq!(pages[0], ("ge-proton".into(), Ok(CatalogPage::default())));
    assert_eq!(pages[1].1.as_ref().unwrap_err().message, "fetch failed");
}

#[test]
fn a_started_install_parks_its_feed_for_the_screen_once() {
    let (_, feeds, runner) = runner();
    let key = VersionKey::new("ge-proton", "GE-Proton10-1");
    let answer = ready(runner.run(Effect::StartInstall {
        key: key.clone(),
        root: "/rw".into(),
    }));
    assert_eq!(
        answer,
        Some(Intent::InstallStarted {
            key,
            result: Ok("op-GE-Proton10-1".into()),
        })
    );
    assert!(feeds.take("op-GE-Proton10-1").is_some());
    assert!(feeds.take("op-GE-Proton10-1").is_none());
}

#[test]
fn cancel_answers_pass_not_found_through() {
    let (fake, _, runner) = runner();
    *fake.cancel_result.borrow_mut() = Some(Err(ServiceError::new(
        ServiceErrorKind::NotFound,
        "install operation was not found",
    )));
    let answer = ready(runner.run(Effect::CancelInstall {
        op_id: "op-1".into(),
    }));
    let Some(Intent::CancelAnswered { op_id, result }) = answer else {
        panic!("cancel answer");
    };
    assert_eq!(op_id, "op-1");
    assert_eq!(result.unwrap_err().kind, ServiceErrorKind::NotFound);
}

#[test]
fn feeds_coalesce_queued_snapshots_into_the_newest() {
    let (tx, mut feed) = ProgressFeed::scripted();
    let snapshot = |done| InstallProgress {
        phase: InstallPhase::Downloading,
        bytes_done: done,
        bytes_total: Some(100),
        message: None,
    };
    for done in [10, 20, 30] {
        tx.send(snapshot(done)).unwrap();
    }
    let next = ready(Box::pin(async move {
        let first = feed.next().await;
        drop(tx);
        (first, feed.next().await)
    }));
    assert_eq!(next, (Some(snapshot(30)), None));
}

#[test]
fn live_feeds_coalesce_and_map_core_phases() {
    use crosshook_core::protonup::progress::ProgressEmitter;
    let (emitter, rx) = ProgressEmitter::new("op-1");
    let mut feed = ProgressFeed::live(rx);
    emitter.emit(Phase::Downloading, 5, Some(10), None);
    emitter.emit(Phase::Verifying, 10, Some(10), None);
    let first = ready(Box::pin(async move {
        let first = feed.next().await;
        drop(emitter);
        (first, feed.next().await)
    }));
    assert_eq!(first.0.map(|p| p.phase), Some(InstallPhase::Verifying));
    assert_eq!(first.1, None);
}

#[test]
fn uninstall_effects_carry_the_path_and_the_answer_back() {
    let (_, _, runner) = runner();
    assert_eq!(
        ready(runner.run(Effect::PlanUninstall { path: "/t".into() })),
        Some(Intent::UninstallPlanned {
            path: "/t".into(),
            result: Ok(UninstallPlan {
                conflicting_app_ids: vec!["/t".into()],
            }),
        })
    );
    let Some(Intent::Uninstalled { path, result }) =
        ready(runner.run(Effect::Uninstall { path: "/t".into() }))
    else {
        panic!("uninstall answer");
    };
    assert_eq!(path, "/t");
    assert_eq!(result.unwrap_err().message, "refused");
}

#[test]
fn migration_effects_answer_with_their_token_and_row_key() {
    let (_, _, runner) = runner();
    let request = MigrationRequest {
        profile_name: "alpha".into(),
        field: ProtonField::SteamProton,
        new_path: "~/p".into(),
    };
    let one = MigrationEffect::ApplyOne {
        token: 4,
        request: request.clone(),
    };
    assert_eq!(
        ready(runner.run(Effect::Migration(one))),
        Some(Intent::Migration(MigrationIntent::RowApplied {
            token: 4,
            key: ("alpha".into(), ProtonField::SteamProton),
            result: Ok(RowOutcome::Failed("alpha".into())),
        }))
    );
    let batch = MigrationEffect::ApplyBatch {
        token: 5,
        requests: vec![request],
    };
    let Some(Intent::Migration(MigrationIntent::BatchApplied {
        token: 5,
        result: Ok(summary),
    })) = ready(runner.run(Effect::Migration(batch)))
    else {
        panic!("batch answer");
    };
    assert_eq!(summary.applied, 1);
}

/// The production port lists what the Steam service lists for a Steam library on disk.
#[cfg(feature = "test-support")]
#[test]
#[allow(clippy::disallowed_methods)] // builds the fixture Steam library on the test thread
fn the_production_port_lists_the_fixture_steam_librarys_installs() {
    let fixture = crate::testing::fixture_app().expect("fixture app");
    let steam = tempfile::tempdir().expect("steam root");
    let tools = [
        ("compatibilitytools.d", "GE-Proton10-3", false),
        ("compatibilitytools.d", "Aardvark-Custom", false),
        ("steamapps/common", "Proton 9.0", true),
    ];
    for (dir, name, _) in tools {
        let tool = steam.path().join(dir).join(name);
        std::fs::create_dir_all(&tool).unwrap(); // allow: ui-layering fixture Steam library
        std::fs::write(tool.join("proton"), b"#!/bin/sh\n").unwrap(); // allow: ui-layering fixture Steam library
    }
    let port = AppProtonManager::for_fixture_steam(&fixture, steam.path());
    let listed = fixture.block_on(port.installs()).expect("installs");
    let service = fixture.app().services().steam.clone();
    let root = steam.path().to_string_lossy().into_owned();
    let expected = fixture
        .block_on(service.list_proton_installs(Some(root)))
        .expect("service installs");

    // System roots count too, so compare with the service, then look for the fixture's tools.
    let mut names: Vec<_> = listed
        .iter()
        .map(|t| (t.name.as_str(), t.is_official))
        .collect();
    let mut service_names: Vec<_> = expected
        .iter()
        .map(|t| (t.name.as_str(), t.is_official))
        .collect();
    names.sort_unstable();
    service_names.sort_unstable();
    assert_eq!(names, service_names);
    for (_, name, official) in tools {
        assert!(names.contains(&(name, official)), "{name} is listed");
    }
}

//! Proton Manager page tests (`#[gpui::test]`): the real shell with a fake port behind the
//! bridge's effect runner, driven by keys, focus and scripted progress.

use std::cell::RefCell;
use std::future::ready;
use std::rc::Rc;

use crosshook_view_model::proton_manager::migration::{
    BatchSummary, MigrationRequest, MigrationScan, ProtonField, ReviewNotice, RowOutcome,
    Suggestion,
};
use crosshook_view_model::proton_manager::{
    Banner, CatalogPage, CatalogVersion, ChecksumKind, InstallPhase, InstallProgress, InstallRoot,
    InstalledTool, ProviderInfo, RootKind, UninstallPlan, VersionKey,
};
use crosshook_view_model::{ServiceError, ServiceErrorKind};
use crosshook_widgets::focus::FocusId;
use crosshook_widgets::theme::Theme;
use gpui::{px, size, Entity, TestAppContext, VisualTestContext};
use tokio::sync::mpsc::UnboundedSender;

use super::{
    available, header, installed, migration_review, status, ProtonManagerHost, ProtonManagerScreen,
};
use crate::bridge::{
    LocalFuture, ProgressFeed, ProgressFeeds, ProtonDefaults, ProtonManagerEffects,
    ProtonManagerPort,
};
use crate::shell::layout::{LayoutLimits, LayoutPrefs};
use crate::shell::{Route, Shell, ShellHost};

#[derive(Default)]
pub(super) struct Backend {
    catalog_loads: Vec<(String, bool)>,
    installs: Vec<(VersionKey, String)>,
    cancels: Vec<String>,
    cancel_answer: Option<ServiceError>,
    refuse_install: Option<ServiceError>,
    /// The test's end of each started install's feed.
    pub(super) feeds: Vec<UnboundedSender<InstallProgress>>,
    installed: Vec<InstalledTool>,
    plans: Vec<String>,
    removals: Vec<String>,
    scans: usize,
    stale: Vec<Suggestion>,
    migrated: Vec<Vec<MigrationRequest>>,
}

#[derive(Clone, Default)]
struct Fake(Rc<RefCell<Backend>>);

impl ProtonManagerPort for Fake {
    fn defaults(&self) -> LocalFuture<Result<ProtonDefaults, ServiceError>> {
        Box::pin(ready(Ok(ProtonDefaults::default())))
    }
    fn providers(&self) -> LocalFuture<Vec<ProviderInfo>> {
        Box::pin(ready(vec![
            ProviderInfo {
                id: "ge-proton".into(),
                display_name: "GE-Proton".into(),
                supports_install: true,
                checksum: ChecksumKind::Sha512Sidecar,
            },
            ProviderInfo {
                id: "proton-cachyos".into(),
                display_name: "Proton-CachyOS".into(),
                supports_install: true,
                checksum: ChecksumKind::Sha256Manifest,
            },
        ]))
    }
    fn roots(&self) -> LocalFuture<Result<Vec<InstallRoot>, ServiceError>> {
        Box::pin(ready(Ok(vec![InstallRoot {
            kind: RootKind::NativeSteam,
            path: "/home/u/.steam/root/compatibilitytools.d".into(),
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
        self.0
            .borrow_mut()
            .catalog_loads
            .push((provider.clone(), force));
        // Built when the future is polled, like the production port's off-thread work, so it is
        // not charged to the UI update that dispatched the effect.
        Box::pin(async move {
            let versions = (0..300)
                .map(|n| CatalogVersion {
                    key: VersionKey::new(provider.clone(), format!("{provider}-{n:03}")),
                    published_at: Some(format!("2025-01-01T00:{:02}:{:02}Z", n / 60, n % 60)),
                    asset_size: Some(500 << 20),
                })
                .collect();
            Ok(CatalogPage {
                versions,
                stale: false,
                offline: false,
            })
        })
    }
    fn start_install(
        &self,
        key: VersionKey,
        root: String,
    ) -> LocalFuture<Result<(String, ProgressFeed), ServiceError>> {
        let mut backend = self.0.borrow_mut();
        if let Some(error) = backend.refuse_install.clone() {
            return Box::pin(ready(Err(error)));
        }
        backend.installs.push((key.clone(), root));
        let (tx, feed) = ProgressFeed::scripted();
        backend.feeds.push(tx);
        Box::pin(ready(Ok((format!("op-{}", backend.feeds.len()), feed))))
    }
    fn cancel(&self, op_id: String) -> LocalFuture<Result<(), ServiceError>> {
        let mut backend = self.0.borrow_mut();
        backend.cancels.push(op_id);
        let answer = backend.cancel_answer.clone().map_or(Ok(()), Err);
        Box::pin(ready(answer))
    }
    fn plan_uninstall(&self, path: String) -> LocalFuture<Result<UninstallPlan, ServiceError>> {
        self.0.borrow_mut().plans.push(path);
        Box::pin(ready(Ok(UninstallPlan {
            conflicting_app_ids: vec!["620".into()],
        })))
    }
    fn migration_scan(&self) -> LocalFuture<Result<MigrationScan, ServiceError>> {
        let mut backend = self.0.borrow_mut();
        backend.scans += 1;
        Box::pin(ready(Ok(MigrationScan {
            suggestions: backend.stale.clone(),
            unmatched: Vec::new(),
        })))
    }
    fn migration_apply(
        &self,
        request: MigrationRequest,
    ) -> LocalFuture<Result<RowOutcome, ServiceError>> {
        let mut backend = self.0.borrow_mut();
        backend
            .stale
            .retain(|s| s.profile_name != request.profile_name);
        backend.migrated.push(vec![request]);
        Box::pin(ready(Ok(RowOutcome::Applied)))
    }
    fn migration_apply_batch(
        &self,
        requests: Vec<MigrationRequest>,
    ) -> LocalFuture<Result<BatchSummary, ServiceError>> {
        let mut backend = self.0.borrow_mut();
        backend
            .stale
            .retain(|s| !requests.iter().any(|r| r.profile_name == s.profile_name));
        let applied = requests.len();
        backend.migrated.push(requests);
        Box::pin(ready(Ok(BatchSummary {
            applied,
            ..BatchSummary::default()
        })))
    }
    fn uninstall(&self, path: String) -> LocalFuture<Result<(), ServiceError>> {
        let mut backend = self.0.borrow_mut();
        backend.installed.retain(|tool| tool.path != path);
        backend.removals.push(path);
        Box::pin(ready(Ok(())))
    }
}

pub(super) fn open(
    cx: &mut TestAppContext,
) -> (Entity<Shell>, &mut VisualTestContext, Rc<RefCell<Backend>>) {
    open_with(cx, Backend::default())
}

fn open_with(
    cx: &mut TestAppContext,
    backend: Backend,
) -> (Entity<Shell>, &mut VisualTestContext, Rc<RefCell<Backend>>) {
    let backend = Rc::new(RefCell::new(backend));
    let feeds = ProgressFeeds::default();
    let manager = ProtonManagerHost {
        runner: Rc::new(ProtonManagerEffects::new(
            Fake(backend.clone()),
            feeds.clone(),
        )),
        feeds,
    };
    let host = ShellHost {
        prefs: LayoutPrefs {
            sidebar_collapsed: false,
            inspector_width: 320,
            console_drawer_height: 280,
        },
        limits: LayoutLimits {
            inspector_width: (240, 640),
            console_drawer_height: (120, 800),
        },
        persist: Rc::new(|_| {}),
        open_classic: Rc::new(|_, _, _| panic!("Proton Manager is ported")),
        detail: "test".into(),
        library: None,
        hero: None,
        launch: None,
        proton_manager: Some(manager),
        community: None,
        discover: None,
        host_tools: None,
        settings: None,
        install: None,
        onboarding: None,
        instance_unguarded: false,
        nags: None,
        controller_mode: false,
        pad_layout: crosshook_widgets::icons::PadLayout::Xbox,
    };
    cx.update(|cx| {
        gpui_component::init(cx);
        Theme::set_global(Theme::default(), cx);
        crosshook_widgets::focus::bind_keys(cx);
        crosshook_widgets::overlay::bind_keys(cx);
        crosshook_widgets::r#virtual::bind_keys(cx);
        crate::shell::actions::bind_keys(cx);
    });
    let (view, cx) = cx.add_window_view(|window, cx| Shell::new(host, window, cx));
    cx.simulate_resize(size(px(1440.), px(900.)));
    cx.run_until_parked();
    assert!(
        view.read_with(cx, |shell, _| shell.proton_manager().is_none()),
        "the page is built on its first visit, not at startup"
    );
    view.update_in(cx, |shell, window, cx| {
        shell.navigate(Route::ProtonManager, window, cx);
    });
    cx.run_until_parked();
    (view, cx, backend)
}

pub(super) fn screen(
    view: &Entity<Shell>,
    cx: &mut VisualTestContext,
) -> Entity<ProtonManagerScreen> {
    view.read_with(cx, |shell, _| {
        shell.proton_manager().cloned().expect("page")
    })
}

pub(super) fn focus(view: &Entity<Shell>, cx: &mut VisualTestContext, id: impl Into<FocusId>) {
    let id = id.into();
    let done = view.update_in(cx, |shell, window, cx| shell.focus_control(&id, window, cx));
    assert!(done, "could not focus {id}");
    cx.run_until_parked();
}

pub(super) fn progress(phase: InstallPhase, done: u64) -> InstallProgress {
    InstallProgress {
        phase,
        bytes_done: done,
        bytes_total: Some(100),
        message: None,
    }
}

#[gpui::test]
fn mounts_all_providers_and_virtualizes_hundreds_of_rows(cx: &mut TestAppContext) {
    let (view, cx, backend) = open(cx);
    assert_eq!(
        backend.borrow().catalog_loads,
        [
            ("ge-proton".to_owned(), false),
            ("proton-cachyos".to_owned(), false)
        ]
    );
    let page = screen(&view, cx);
    let (count, built) = page.read_with(cx, |s, _| {
        (s.vm.available().len(), s.available.visible_range())
    });
    assert_eq!(count, 600);
    assert!(
        built.len() < 40,
        "only the visible window is built: {built:?}"
    );
    // The route's default focus is drawn.
    focus(&view, cx, header::ALL_PROVIDERS_ID);
}

#[gpui::test]
fn a_provider_chip_reloads_just_that_catalog(cx: &mut TestAppContext) {
    let (view, cx, backend) = open(cx);
    focus(&view, cx, header::provider_id("proton-cachyos"));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(
        backend.borrow().catalog_loads.last(),
        Some(&("proton-cachyos".to_owned(), false))
    );
    let selected =
        screen(&view, cx).read_with(cx, |s, _| s.vm.selected_provider().map(str::to_owned));
    assert_eq!(selected.as_deref(), Some("proton-cachyos"));
}

#[gpui::test]
fn enter_on_the_list_installs_the_cursor_row_and_progress_drives_the_card(cx: &mut TestAppContext) {
    let (view, cx, backend) = open(cx);
    focus(&view, cx, available::LIST_ID);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let (key, root) = backend.borrow().installs[0].clone();
    assert_eq!(
        key.version, "proton-cachyos-299",
        "newest first, tag descending on ties"
    );
    assert_eq!(root, "/home/u/.steam/root/compatibilitytools.d");

    let feed = backend.borrow().feeds[0].clone();
    feed.send(progress(InstallPhase::Downloading, 40)).unwrap();
    cx.run_until_parked();
    let page = screen(&view, cx);
    let label = page.read_with(cx, |s, _| {
        s.vm.active_installs()[0]
            .progress
            .as_ref()
            .unwrap()
            .phase_label()
    });
    assert_eq!(label, "Downloading 40%");

    // Cancel goes to the service once; the card waits for the Cancelled phase.
    focus(&view, cx, status::op_button_id("op-1", "cancel"));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(backend.borrow().cancels, ["op-1"]);
    feed.send(progress(InstallPhase::Cancelled, 40)).unwrap();
    cx.run_until_parked();
    let phase = page.read_with(cx, |s, _| s.vm.active_installs()[0].phase());
    assert_eq!(phase, InstallPhase::Cancelled);
    assert_eq!(
        page.read_with(cx, |s, _| s.progress.len()),
        0,
        "the subscription ends with the install"
    );
    focus(&view, cx, status::op_button_id("op-1", "dismiss"));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(page.read_with(cx, |s, _| s.vm.active_installs().is_empty()));
}

#[gpui::test]
fn a_finished_install_rescans_the_installed_tools(cx: &mut TestAppContext) {
    let (view, cx, backend) = open(cx);
    focus(&view, cx, available::LIST_ID);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    backend.borrow_mut().installed = vec![InstalledTool {
        name: "GE-Proton-new".into(),
        path: "/x/GE-Proton-new".into(),
        display: String::new(),
        is_official: false,
    }];
    let feed = backend.borrow().feeds[0].clone();
    feed.send(progress(InstallPhase::Done, 100)).unwrap();
    cx.run_until_parked();
    let installed = screen(&view, cx).read_with(cx, |s, _| s.vm.installs().len());
    assert_eq!(installed, 1);
}

#[gpui::test]
fn cancel_of_a_finished_install_reads_as_nothing_to_cancel(cx: &mut TestAppContext) {
    let (view, cx, backend) = open(cx);
    backend.borrow_mut().cancel_answer = Some(ServiceError::new(
        ServiceErrorKind::NotFound,
        "install operation was not found",
    ));
    focus(&view, cx, available::LIST_ID);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    focus(&view, cx, status::op_button_id("op-1", "cancel"));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let banners = screen(&view, cx).read_with(cx, |s, _| s.vm.banners().to_vec());
    assert_eq!(banners, [Banner::NothingToCancel]);
}

#[gpui::test]
fn an_offline_refusal_is_shown_and_nothing_runs(cx: &mut TestAppContext) {
    let (view, cx, backend) = open(cx);
    backend.borrow_mut().refuse_install = Some(ServiceError::new(
        ServiceErrorKind::Unavailable,
        "offline mode is enabled",
    ));
    focus(&view, cx, available::LIST_ID);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let page = screen(&view, cx);
    let (banners, cards) = page.read_with(cx, |s, _| {
        (s.vm.banners().to_vec(), s.vm.active_installs().len())
    });
    assert_eq!(
        banners,
        [Banner::InstallOffline("offline mode is enabled".into())]
    );
    assert_eq!(cards, 0);
}

const TOOL: &str = "/home/u/.steam/root/compatibilitytools.d/GE-Proton9-1";

fn with_tool() -> Backend {
    Backend {
        installed: vec![InstalledTool {
            name: "GE-Proton9-1".into(),
            path: TOOL.into(),
            display: "~/.steam/root/compatibilitytools.d/GE-Proton9-1".into(),
            is_official: false,
        }],
        ..Backend::default()
    }
}

fn depth(view: &Entity<Shell>, cx: &mut VisualTestContext) -> usize {
    view.read_with(cx, |shell, cx| shell.overlays().depth(cx))
}

#[gpui::test]
fn uninstall_shows_the_plan_and_cancel_removes_nothing(cx: &mut TestAppContext) {
    let (view, cx, backend) = open_with(cx, with_tool());
    focus(&view, cx, installed::uninstall_id(0));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(backend.borrow().plans, [TOOL], "the plan comes first");
    assert_eq!(depth(&view, cx), 1, "the confirm is open");
    // The dialog opens on Cancel: Enter (A on a controller) answers no.
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(depth(&view, cx), 0);
    assert!(backend.borrow().removals.is_empty());
    let pending = screen(&view, cx).read_with(cx, |s, _| s.vm.pending_uninstall().is_none());
    assert!(pending);
}

#[gpui::test]
fn an_armed_confirm_uninstalls_and_the_list_refreshes(cx: &mut TestAppContext) {
    let (view, cx, backend) = open_with(cx, with_tool());
    focus(&view, cx, installed::uninstall_id(0));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    // Before it arms, Confirm does nothing.
    cx.simulate_keystrokes("tab enter");
    cx.run_until_parked();
    assert!(backend.borrow().removals.is_empty(), "not armed yet");
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(backend.borrow().removals, [TOOL]);
    let (installed, banners) =
        screen(&view, cx).read_with(cx, |s, _| (s.vm.installs().len(), s.vm.banners().to_vec()));
    assert_eq!(installed, 0, "the installed list was rescanned");
    assert_eq!(
        banners,
        [Banner::Uninstalled {
            name: "GE-Proton9-1".into(),
            conflicting: vec!["620".into()],
        }]
    );
}

fn stale(name: &str, confidence: f64) -> Suggestion {
    Suggestion {
        profile_name: name.into(),
        field: ProtonField::SteamProton,
        old_name: "GE-Proton9-4".into(),
        new_name: "GE-Proton9-7".into(),
        old_path: "~/old/proton".into(),
        new_path: "~/new/proton".into(),
        confidence,
        crosses_major_version: false,
    }
}

fn open_review(
    cx: &mut TestAppContext,
) -> (Entity<Shell>, &mut VisualTestContext, Rc<RefCell<Backend>>) {
    let backend = Backend {
        stale: vec![
            stale("alpha", 0.95),
            stale("beta", 0.95),
            stale("gamma", 0.5),
        ],
        ..Backend::default()
    };
    let (view, cx, backend) = open_with(cx, backend);
    focus(&view, cx, header::MIGRATION_ID);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    (view, cx, backend)
}

fn modal_id(view: &Entity<Shell>, cx: &mut VisualTestContext, suffix: &str) -> String {
    let page = screen(view, cx);
    let id = page.read_with(cx, |s, _| s.migration_modal.expect("modal open"));
    format!("overlay.{}.{suffix}", id.get())
}

#[gpui::test]
fn the_review_scans_and_applies_the_selected_rows_as_one_batch(cx: &mut TestAppContext) {
    let (view, cx, backend) = open_review(cx);
    assert_eq!(backend.borrow().scans, 1);
    assert_eq!(depth(&view, cx), 1, "the review is a modal");
    let history = view.read_with(cx, |shell, _| shell.history().back_len());
    let apply = modal_id(&view, cx, migration_review::APPLY_SELECTED);
    focus(&view, cx, apply);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let migrated: Vec<Vec<String>> = backend
        .borrow()
        .migrated
        .iter()
        .map(|batch| batch.iter().map(|r| r.profile_name.clone()).collect())
        .collect();
    assert_eq!(migrated, [["alpha", "beta"]], "safe rows only, one batch");
    assert_eq!(backend.borrow().scans, 2, "the list refreshes");
    let notice = screen(&view, cx).read_with(cx, |s, _| s.vm.migration().notice().cloned());
    assert!(matches!(notice, Some(ReviewNotice::Batch(s)) if s.applied == 2));
    assert_eq!(
        view.read_with(cx, |shell, _| shell.history().back_len()),
        history,
        "the modal adds no history entry"
    );
}

#[gpui::test]
fn a_row_applies_alone_and_escape_closes_the_review(cx: &mut TestAppContext) {
    let (view, cx, backend) = open_review(cx);
    // gamma needs manual review (index 2 in scan order), in the group Classic
    // collapses: its row takes no focus until the group is opened.
    let apply = modal_id(&view, cx, &migration_review::row_suffix(2, "apply"));
    let hidden = FocusId::from(apply.clone());
    let reached = view.update_in(cx, |shell, window, cx| {
        shell.focus_control(&hidden, window, cx)
    });
    assert!(!reached, "a collapsed row is no focus stop");
    let header = FocusId::from(modal_id(&view, cx, migration_review::MANUAL_REVIEW));
    focus(&view, cx, header.clone());
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let focused = view.read_with(cx, |shell, _| shell.focus().zones().focused().cloned());
    assert_eq!(focused, Some(header), "the header keeps focus");
    focus(&view, cx, apply);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(backend.borrow().migrated.len(), 1);
    assert_eq!(backend.borrow().migrated[0][0].profile_name, "gamma");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert_eq!(depth(&view, cx), 0);
    let open = screen(&view, cx).read_with(cx, |s, _| s.vm.migration().is_open());
    assert!(!open);
}

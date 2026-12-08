use std::cell::{Cell, RefCell};
use std::time::Duration;

use crosshook_view_model::launch::{
    DependencyState, DependencyStatus, InstallCompletion, RepairPrompt, RepairProton,
    RepairProtonSource, RepairStatus, RestoreState,
};
use crosshook_view_model::prefix_deps::{ObservedDependency, Recovery, Snapshot};
use crosshook_view_model::ServiceError;
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::overlay::DismissOverlayBack;
use crosshook_widgets::theme::Theme;
use futures_util::stream::{self, StreamExt as _};
use gpui::{
    div, px, size, AppContext as _, Entity, IntoElement, ParentElement as _, Render, Styled as _,
    TestAppContext, VisualTestContext, Window,
};
use tokio::sync::mpsc;

use super::*;
use crate::bridge::{DepGatePort, LocalFuture, PrefixActivityFeed};
use crate::platform::clipboard::MemoryClipboard;

mod a11y;
mod errors;
mod layout;
mod repair_confirm;

pub(super) const PACKAGE: &str = "vcrun2022";
pub(super) const PREFIX: &str = "/fixture/pfx";
pub(super) const PROFILE: &str = "Fixture";

#[derive(Default)]
pub(super) struct Fake {
    pub(super) snapshot: RefCell<Snapshot>,
    pub(super) activity: RefCell<Option<mpsc::UnboundedSender<()>>>,
    pub(super) install: RefCell<Option<mpsc::UnboundedSender<InstallUpdate>>>,
    pub(super) repairs: Cell<u32>,
    pub(super) reads: Cell<u32>,
    /// The next check's result; a check without one is a test bug.
    pub(super) check: RefCell<Option<Result<Vec<ObservedDependency>, ServiceError>>>,
}

impl DepGatePort for Fake {
    fn repair_status(
        &self,
        _: String,
        _: String,
    ) -> LocalFuture<Result<RepairStatus, ServiceError>> {
        unreachable!("the panel reads snapshots")
    }

    fn dependency_status(
        &self,
        _: String,
        _: String,
    ) -> LocalFuture<Result<Vec<DependencyStatus>, ServiceError>> {
        unreachable!("the panel reads snapshots")
    }

    fn start_install(
        &self,
        profile: String,
        prefix: String,
        packages: Vec<String>,
    ) -> LocalFuture<Result<InstallFeed, ServiceError>> {
        assert_eq!((profile.as_str(), prefix.as_str()), (PROFILE, PREFIX));
        assert_eq!(packages, [PACKAGE]);
        let (tx, rx) = mpsc::unbounded_channel();
        self.install.replace(Some(tx));
        Box::pin(async move {
            Ok(InstallFeed::new(
                "job-1".into(),
                stream::unfold(rx, |mut rx| async move {
                    rx.recv().await.map(|item| (item, rx))
                })
                .boxed_local(),
            ))
        })
    }

    fn repair(
        &self,
        profile: String,
        prefix: String,
    ) -> LocalFuture<Result<RepairStatus, ServiceError>> {
        assert_eq!(profile, PROFILE, "the repair names the requesting profile");
        assert_eq!(prefix, PREFIX);
        self.repairs.set(self.repairs.get() + 1);
        self.snapshot.borrow_mut().repair = Some(RepairStatus::default());
        self.snapshot.borrow_mut().recovery = None;
        Box::pin(async { Ok(RepairStatus::default()) })
    }
}

impl PrefixDepsPort for Fake {
    fn snapshot(&self, _: GateScope) -> LocalFuture<Snapshot> {
        self.reads.set(self.reads.get() + 1);
        let value = self.snapshot.borrow().clone();
        Box::pin(async { value })
    }

    fn activity(&self, _: String) -> LocalFuture<Result<PrefixActivityFeed, ServiceError>> {
        let (tx, rx) = mpsc::unbounded_channel();
        self.activity.replace(Some(tx));
        Box::pin(async move {
            Ok(PrefixActivityFeed::new(
                stream::unfold(rx, |mut rx| async move {
                    rx.recv().await.map(|item| (item, rx))
                })
                .boxed_local(),
            ))
        })
    }

    fn check(&self, _: GateScope) -> LocalFuture<Result<Vec<ObservedDependency>, ServiceError>> {
        let result = self.check.borrow_mut().take().expect("a scripted check");
        Box::pin(async move { result })
    }
}

pub(super) struct Harness {
    pub(super) overlay: Overlays,
    pub(super) panel: Entity<PrefixDepsPanel>,
    pub(super) focus: FocusLayer,
}

impl Render for Harness {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.focus.begin_frame(window, cx);
        let panel = PrefixDepsPanel::build(&self.panel, &mut self.focus, window, cx);
        let layers = self.overlay.render(&mut self.focus, window, cx);
        let root = div().size_full().children(panel).children(layers);
        let root = self.focus.install(root, |h: &mut Self| &mut h.focus, cx);
        self.overlay.install(root, cx)
    }
}

pub(super) fn open(cx: &mut TestAppContext) -> (Entity<Harness>, Rc<Fake>, &mut VisualTestContext) {
    cx.update(|cx| {
        Theme::set_global(
            Theme::new(crosshook_widgets::theme::ThemeOptions {
                reduced_motion: true,
                ..Default::default()
            }),
            cx,
        );
        crosshook_widgets::focus::bind_keys(cx);
        crosshook_widgets::overlay::bind_keys(cx);
    });
    let fake = Rc::new(Fake::default());
    *fake.snapshot.borrow_mut() = Snapshot {
        repair: Some(RepairStatus::default()),
        tool: Some("Winetricks".into()),
        tool_known: true,
        packages: vec![ObservedDependency {
            status: DependencyStatus {
                package_name: PACKAGE.into(),
                state: DependencyState::Missing,
            },
            checked_at: None,
        }],
        packages_known: true,
        loaded: true,
        ..Snapshot::default()
    };
    let port = fake.clone();
    let (host, cx) = cx.add_window_view(|window, cx| {
        let overlay = Overlays::new(cx);
        overlay.attach(window, cx, |host: &mut Harness| &mut host.focus);
        let panel = cx.new(|cx| {
            let mut panel =
                PrefixDepsPanel::new(port, overlay.clone(), Rc::new(MemoryClipboard::default()));
            panel.set_scope(
                GateScope {
                    profile_name: PROFILE.into(),
                    prefix_path: PREFIX.into(),
                    required_packages: vec![PACKAGE.into()],
                    ..GateScope::default()
                },
                cx,
            );
            panel
        });
        cx.observe(&panel, |_, _, cx| cx.notify()).detach();
        Harness {
            overlay,
            panel,
            focus: FocusLayer::new("hero", cx),
        }
    });
    cx.simulate_resize(size(px(900.), px(650.)));
    cx.run_until_parked();
    (host, fake, cx)
}

pub(super) fn activate(host: &Entity<Harness>, cx: &mut VisualTestContext, id: &'static str) {
    host.update_in(cx, |view, window, cx| {
        assert!(view.focus.focus(&id.into(), window, cx), "focus {id}");
    });
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
}

pub(super) fn accept(cx: &mut VisualTestContext) {
    cx.executor().advance_clock(Duration::from_millis(400));
    cx.run_until_parked();
    cx.simulate_keystrokes("tab enter");
    cx.run_until_parked();
}

#[gpui::test]
fn install_confirmation_can_be_cancelled_and_completion_refreshes(cx: &mut TestAppContext) {
    let (host, fake, cx) = open(cx);
    activate(&host, cx, "prefix-deps.install-all");
    assert_eq!(host.read_with(cx, |view, cx| view.overlay.depth(cx)), 1);
    host.update_in(cx, |_, window, cx| {
        window.dispatch_action(Box::new(DismissOverlayBack), cx);
    });
    cx.run_until_parked();
    assert_eq!(host.read_with(cx, |view, cx| view.overlay.depth(cx)), 0);
    assert!(fake.install.borrow().is_none());

    activate(&host, cx, "prefix-deps.install-all");
    accept(cx);
    let tx = fake
        .install
        .borrow()
        .clone()
        .expect("confirmed install started");
    for _ in 0..300 {
        tx.send(InstallUpdate::Log(LogUpdate::Lines(vec![
            "install output".into()
        ])))
        .unwrap();
    }
    fake.snapshot.borrow_mut().packages[0].status.state = DependencyState::Installed;
    let reads = fake.reads.get();
    tx.send(InstallUpdate::Completed(InstallCompletion {
        job_id: "job-1".into(),
        profile_name: PROFILE.into(),
        prefix_path: PREFIX.into(),
        install_succeeded: true,
        restore_state: RestoreState::Succeeded,
        restore_error: None,
    }))
    .unwrap();
    cx.run_until_parked();

    assert!(fake.reads.get() > reads);
    host.read_with(cx, |view, cx| {
        let panel = view.panel.read(cx);
        assert_eq!(
            panel.model.packages().next(),
            Some((PACKAGE, DependencyState::Installed))
        );
        assert!(panel.model.active().is_none());
        assert!(panel
            .log
            .as_ref()
            .is_some_and(|log| log.shown_text().contains("install output")));
    });
}

#[gpui::test]
fn pending_repair_checks_the_job_result_and_busy_updates_are_event_driven(cx: &mut TestAppContext) {
    let (host, fake, cx) = open(cx);
    let activity = fake
        .activity
        .borrow()
        .clone()
        .expect("prefix activity subscribed");
    fake.snapshot.borrow_mut().repair = Some(RepairStatus {
        required: true,
        state: Some(RestoreState::Pending),
        in_progress: true,
        last_error: None,
        repair_proton: None,
    });
    activity.send(()).unwrap();
    cx.run_until_parked();
    assert!(host.read_with(cx, |view, cx| view.panel.read(cx).model.busy()));

    fake.snapshot
        .borrow_mut()
        .repair
        .as_mut()
        .unwrap()
        .in_progress = false;
    fake.snapshot.borrow_mut().recovery =
        Some(Recovery::Failed(Some("previous attempt failed".into())));
    activity.send(()).unwrap();
    cx.run_until_parked();
    assert_eq!(
        host.read_with(cx, |view, cx| view.panel.read(cx).model.repair_prompt()),
        Some(RepairPrompt::Restore)
    );
    activate(&host, cx, "prefix-deps.repair");
    assert_eq!(fake.repairs.get(), 0);
    accept(cx);
    assert_eq!(fake.repairs.get(), 1);
    host.read_with(cx, |view, cx| {
        let model = &view.panel.read(cx).model;
        assert!(model.repair_prompt().is_none());
        assert!(model.snapshot().recovery.is_none());
        assert!(model.repair_cleared());
    });
}

// YAN-2843: the confirm names the Proton build the repair runs with; YAN-3203:
// it says plainly that setting the prefix up with it upgrades the prefix.
#[test]
fn repair_confirm_names_the_requesting_profiles_proton_build() {
    let status = RepairStatus {
        required: true,
        state: Some(RestoreState::Failed),
        repair_proton: Some(RepairProton {
            source: RepairProtonSource::RequestingProfile,
            build_name: Some("GE-Proton11-16".into()),
            sets_up_prefix: true,
        }),
        ..RepairStatus::default()
    };

    let spec = super::repair_confirm("Restore", Some(&status));
    let details = spec.details.expect("the build is named");
    assert!(details.contains("GE-Proton11-16"), "{details}");
    assert!(
        details.contains("which upgrades the prefix to it"),
        "{details}"
    );
    assert_eq!(super::repair_confirm("Restore", None).details, None);
}

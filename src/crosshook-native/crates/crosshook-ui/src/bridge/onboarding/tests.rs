use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::task::{Context, Poll, Waker};

use crosshook_view_model::onboarding::{
    OnboardingEffect as Effect, OnboardingIntent as Intent, OnboardingWizard, ReadinessSnapshot,
    SnapshotSource,
};
use crosshook_view_model::{ServiceError, ServiceErrorKind, ViewModel};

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

fn snapshot(failures: usize, checked_at: Option<&str>) -> ReadinessSnapshot {
    ReadinessSnapshot {
        critical_failures: failures,
        all_passed: failures == 0,
        checked_at: checked_at.map(str::to_owned),
        ..ReadinessSnapshot::default()
    }
}

fn unreadable() -> ServiceError {
    ServiceError::new(ServiceErrorKind::Io, "unreadable")
}

#[derive(Default)]
struct Fake {
    cached: RefCell<Option<Result<Option<ReadinessSnapshot>, ServiceError>>>,
    probe: RefCell<Option<Result<ReadinessSnapshot, ServiceError>>>,
    dismiss: RefCell<Option<Result<(), ServiceError>>>,
    probes: Cell<usize>,
    dismisses: Cell<usize>,
    bundled: RefCell<Option<Result<Vec<BundledPreset>, ServiceError>>>,
}

impl OnboardingPort for Rc<Fake> {
    fn cached_snapshot(&self) -> LocalFuture<Result<Option<ReadinessSnapshot>, ServiceError>> {
        let result = self.cached.borrow_mut().take().unwrap_or(Ok(None));
        Box::pin(async move { result })
    }
    fn check_readiness(&self) -> LocalFuture<Result<ReadinessSnapshot, ServiceError>> {
        self.probes.set(self.probes.get() + 1);
        let result = self
            .probe
            .borrow_mut()
            .take()
            .unwrap_or_else(|| Ok(snapshot(0, Some("10:00:00"))));
        Box::pin(async move { result })
    }
    fn dismiss_onboarding(&self) -> LocalFuture<Result<(), ServiceError>> {
        self.dismisses.set(self.dismisses.get() + 1);
        let result = self.dismiss.borrow_mut().take().unwrap_or(Ok(()));
        Box::pin(async move { result })
    }
    fn bundled_presets(&self) -> LocalFuture<Result<Vec<BundledPreset>, ServiceError>> {
        let result = self.bundled.borrow_mut().take().unwrap_or(Ok(Vec::new()));
        Box::pin(async move { result })
    }
}

fn runner() -> (Rc<Fake>, OnboardingEffects<Rc<Fake>>) {
    let fake = Rc::new(Fake::default());
    let runner = OnboardingEffects::new(fake.clone());
    (fake, runner)
}

/// The effects `Open` asks for, with the probe's request id.
fn open_effects(wizard: &mut OnboardingWizard) -> Vec<Effect> {
    wizard.reduce(Intent::Open { seed: None })
}

#[test]
fn the_cached_snapshot_is_answered_with_what_the_port_read_and_the_openings_request() {
    let (fake, runner) = runner();
    let mut wizard = OnboardingWizard::default();
    let load = open_effects(&mut wizard)
        .into_iter()
        .find(|effect| matches!(effect, Effect::LoadCachedSnapshot { .. }))
        .expect("opening loads the cache");
    let Effect::LoadCachedSnapshot { request } = load.clone() else {
        unreachable!("matched above")
    };
    *fake.cached.borrow_mut() = Some(Ok(Some(snapshot(2, Some("saved")))));
    assert_eq!(
        ready(runner.run(load.clone())),
        Some(Intent::CachedLoaded {
            request,
            result: Ok(Some(snapshot(2, Some("saved")))),
        })
    );
    assert_eq!(
        ready(runner.run(load.clone())),
        Some(Intent::CachedLoaded {
            request,
            result: Ok(None),
        })
    );
    *fake.cached.borrow_mut() = Some(Err(unreadable()));
    assert_eq!(
        ready(runner.run(load)),
        Some(Intent::CachedLoaded {
            request,
            result: Err(unreadable()),
        })
    );
}

#[test]
fn a_probe_echoes_its_request_and_keeps_the_port_stamp() {
    let (fake, runner) = runner();
    *fake.probe.borrow_mut() = Some(Ok(snapshot(1, Some("10:00:00"))));
    let mut wizard = OnboardingWizard::default();
    let request = open_effects(&mut wizard)
        .into_iter()
        .find_map(|effect| match effect {
            Effect::CheckReadiness { request } => Some(request),
            _ => None,
        })
        .expect("opening starts a probe");
    assert_eq!(
        ready(runner.run(Effect::CheckReadiness { request })),
        Some(Intent::ChecksFinished {
            request,
            result: Ok(snapshot(1, Some("10:00:00"))),
        })
    );
    assert_eq!(fake.probes.get(), 1);
}

#[test]
fn a_failed_probe_is_answered_with_the_error() {
    let (fake, runner) = runner();
    *fake.probe.borrow_mut() = Some(Err(unreadable()));
    let mut wizard = OnboardingWizard::default();
    let effects = open_effects(&mut wizard);
    let request = match effects.last() {
        Some(Effect::CheckReadiness { request }) => *request,
        other => panic!("the probe comes last, got {other:?}"),
    };
    let Some(Intent::ChecksFinished {
        request: echoed,
        result,
        ..
    }) = ready(runner.run(Effect::CheckReadiness { request }))
    else {
        panic!("probe answer");
    };
    assert_eq!(echoed, request);
    assert_eq!(result, Err(unreadable()));
}

#[test]
fn dismissing_reports_success_and_failure() {
    let (fake, runner) = runner();
    assert_eq!(
        ready(runner.run(Effect::DismissOnboarding)),
        Some(Intent::Dismissed(Ok(())))
    );
    *fake.dismiss.borrow_mut() = Some(Err(unreadable()));
    assert_eq!(
        ready(runner.run(Effect::DismissOnboarding)),
        Some(Intent::Dismissed(Err(unreadable())))
    );
    assert_eq!(fake.dismisses.get(), 2);
}

/// Opening runs the cached read and the probe; their answers fed back leave
/// the wizard showing the live snapshot with the port's label.
#[test]
fn the_runner_drives_the_wizard_from_open_to_a_live_snapshot() {
    let (fake, runner) = runner();
    *fake.cached.borrow_mut() = Some(Ok(Some(snapshot(3, Some("saved at 09:00")))));
    *fake.probe.borrow_mut() = Some(Ok(snapshot(0, Some("10:00:00"))));
    let mut wizard = OnboardingWizard::default();

    let effects = open_effects(&mut wizard);
    assert_eq!(effects.len(), 2);
    let answers: Vec<_> = effects
        .into_iter()
        .map(|effect| ready(runner.run(effect)).expect("both effects are answered"))
        .collect();

    wizard.reduce(answers[0].clone());
    let view = wizard.readiness();
    assert_eq!(view.source, Some(SnapshotSource::Cached));
    assert_eq!(view.last_checked, Some("saved at 09:00"));
    assert!(view.is_running);

    wizard.reduce(answers[1].clone());
    let view = wizard.readiness();
    assert_eq!(view.source, Some(SnapshotSource::Live));
    assert_eq!(view.last_checked, Some("10:00:00"));
    assert!(!view.is_running);
}

fn preset(id: &str) -> BundledPreset {
    BundledPreset {
        preset_id: id.into(),
        display_name: id.into(),
        vendor: "nvidia".into(),
        mode: "performance".into(),
        enabled_option_ids: vec!["nvapi".into()],
    }
}

#[test]
fn the_bundled_catalog_answers_as_a_launch_intent() {
    let (fake, runner) = runner();
    *fake.bundled.borrow_mut() = Some(Ok(vec![preset("nvidia_perf")]));
    assert_eq!(
        ready(runner.run(Effect::LoadBundledPresets)),
        Some(Intent::Launch(LaunchDraftIntent::BundledLoaded(Ok(vec![
            preset("nvidia_perf")
        ]))))
    );
    *fake.bundled.borrow_mut() = Some(Err(unreadable()));
    assert_eq!(
        ready(runner.run(Effect::LoadBundledPresets)),
        Some(Intent::Launch(LaunchDraftIntent::BundledLoaded(Err(
            unreadable()
        ))))
    );
}

/// The screen handles these two; reaching the runner is a wiring mistake.
#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "handled by the screen")]
fn screen_effects_reaching_the_runner_trip_the_debug_assertion() {
    let (_, runner) = runner();
    drop(runner.run(Effect::Close { created: None }));
}

#[cfg(not(debug_assertions))]
#[test]
fn screen_effects_have_no_answer() {
    let (_, runner) = runner();
    assert_eq!(ready(runner.run(Effect::Close { created: None })), None);
    assert_eq!(
        ready(runner.run(Effect::SaveDraft { name: "n".into() })),
        None
    );
}

/// The production port against the real services on the fixture stores.
#[cfg(feature = "test-support")]
mod fixture {
    use std::time::{Duration, Instant};

    use crate::bridge::fixture::fixture_app;
    use crate::bridge::StartupSnapshot;

    use super::*;

    /// Polls a port future while the fixture app's runtime does the work.
    #[allow(clippy::disallowed_methods)] // test driver waits for the app runtime, never a UI thread
    fn wait<T>(mut future: LocalFuture<T>) -> T {
        let mut cx = Context::from_waker(Waker::noop());
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Poll::Ready(value) = future.as_mut().poll(&mut cx) {
                return value;
            }
            assert!(Instant::now() < deadline, "port future did not finish");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn startup(fixture: &crate::bridge::fixture::FixtureApp) -> StartupSnapshot {
        StartupSnapshot::from(&fixture.app().startup_report())
    }

    #[test]
    fn dismissing_flips_the_startup_prompt_off() {
        let fixture = fixture_app().expect("fixture app");
        let port = AppOnboarding::for_fixture(&fixture);

        let before = startup(&fixture).onboarding;
        assert!(before.show, "a fresh fixture has not dismissed onboarding");
        assert!(before.has_profiles);
        assert!(!before.should_open(), "profiles exist, so no wizard");

        wait(port.dismiss_onboarding()).expect("dismiss");
        let after = startup(&fixture).onboarding;
        assert!(!after.show);
        assert!(!after.should_open());
    }

    #[test]
    fn a_fresh_fixture_has_no_cached_snapshot() {
        let fixture = fixture_app().expect("fixture app");
        let port = AppOnboarding::for_fixture(&fixture);
        assert_eq!(wait(port.cached_snapshot()).expect("read"), None);
    }

    #[test]
    fn the_production_port_lists_the_seeded_bundled_presets() {
        let fixture = fixture_app().expect("fixture app");
        let port = AppOnboarding::for_fixture(&fixture);
        let presets = wait(port.bundled_presets()).expect("list");
        assert!(!presets.is_empty(), "migrations seed the bundled presets");
        assert!(presets.iter().all(|p| !p.preset_id.trim().is_empty()));
    }
}

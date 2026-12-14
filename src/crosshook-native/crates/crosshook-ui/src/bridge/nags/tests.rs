//! Nag effects: the pure mappings (probe result, catalog text, background
//! protection), the app-event mapping, and the production port against the
//! real services on the fixture stores (the probe and the dismissal writes).

use std::cell::RefCell;
use std::future::ready;
use std::rc::Rc;
use std::task::{Context, Poll, Waker};

use crosshook_app::bootstrap::JobState;
use crosshook_app::services::background::BackgroundProtectionState;
use crosshook_core::onboarding::{
    HostToolCheckResult, HostToolInstallCommand, ReadinessCheckResult, SteamDeckCaveats,
    UmuInstallGuidance,
};
use crosshook_core::profile::health::{HealthIssue, HealthIssueSeverity};
use crosshook_view_model::nags::{
    Effect, Intent, NagId, NagInputs, PlatformLive, MAX_GUIDANCE_LINE,
};
use crosshook_view_model::settings::runtime_services::BackgroundProtection;
use crosshook_view_model::{ServiceError, ServiceErrorKind};

use super::{
    background_protection, nag_intent, plain_command, platform_facts, readiness, NagsEffects,
    NagsPort,
};
use crate::bridge::events::UiEvent;
use crate::bridge::startup_report::StartupJob;
use crate::bridge::{EffectRunner, LocalFuture};

fn unavailable() -> ServiceError {
    ServiceError::new(ServiceErrorKind::Unavailable, "settings.toml is read-only")
}

/// What a scripted write answers: the failure when `fail` is set, else Ok.
fn written(fail: bool) -> Result<(), ServiceError> {
    if fail {
        Err(unavailable())
    } else {
        Ok(())
    }
}

/// What the fake port answers, and the calls it saw.
#[derive(Default)]
struct Script {
    calls: Vec<&'static str>,
    dismissed: Vec<NagId>,
    fail: bool,
    live: PlatformLive,
    inputs: NagInputs,
}

/// A port answering from a script at once.
struct FakePort(Rc<RefCell<Script>>);

impl NagsPort for FakePort {
    fn load(&self) -> LocalFuture<Result<NagInputs, ServiceError>> {
        let mut script = self.0.borrow_mut();
        script.calls.push("load");
        let result = if script.fail {
            Err(unavailable())
        } else {
            Ok(script.inputs.clone())
        };
        Box::pin(ready(result))
    }

    fn platform(&self) -> LocalFuture<PlatformLive> {
        let mut script = self.0.borrow_mut();
        script.calls.push("platform");
        Box::pin(ready(script.live))
    }

    fn dismiss(&self, id: NagId) -> LocalFuture<Result<(), ServiceError>> {
        let mut script = self.0.borrow_mut();
        script.calls.push("dismiss");
        script.dismissed.push(id);
        Box::pin(ready(written(script.fail)))
    }

    fn reset(&self) -> LocalFuture<Result<(), ServiceError>> {
        let mut script = self.0.borrow_mut();
        script.calls.push("reset");
        Box::pin(ready(written(script.fail)))
    }
}

fn calls(script: &Rc<RefCell<Script>>) -> Vec<&'static str> {
    script.borrow().calls.clone()
}

/// Runs one effect and returns its answer; the fake port answers at once.
fn answer(runner: &NagsEffects, effect: Effect) -> Intent {
    let mut future = runner.run(effect);
    let mut cx = Context::from_waker(Waker::noop());
    match future.as_mut().poll(&mut cx) {
        Poll::Ready(Some(intent)) => intent,
        Poll::Ready(None) => panic!("the effect was not answered"),
        Poll::Pending => panic!("the fake port answers at once"),
    }
}

#[test]
fn every_effect_is_answered_even_when_the_port_fails() {
    let script = Rc::new(RefCell::new(Script {
        fail: true,
        ..Script::default()
    }));
    let runner = NagsEffects::new(Rc::new(FakePort(script.clone())));
    assert_eq!(
        answer(&runner, Effect::Load(7)),
        Intent::Loaded(7, Err(unavailable())),
        "a failed probe reports why instead of leaving the request open"
    );
    assert_eq!(
        answer(&runner, Effect::RefreshPlatform(2)),
        Intent::PlatformLoaded(2, PlatformLive::default())
    );
    assert_eq!(
        answer(&runner, Effect::Dismiss(NagId::UmuInstall)),
        Intent::Dismissed(NagId::UmuInstall, Err(unavailable())),
        "a failed write comes back, so the nag reappears"
    );
    assert_eq!(
        answer(&runner, Effect::ResetDismissals),
        Intent::DismissalsReset(Err(unavailable()))
    );
    assert_eq!(calls(&script), ["load", "platform", "dismiss", "reset"]);
    let _ = runner.port();

    let script = Rc::new(RefCell::new(Script::default()));
    let runner = NagsEffects::new(Rc::new(FakePort(script.clone())));
    assert_eq!(
        answer(
            &runner,
            Effect::Dismiss(NagId::Tool("winetricks".to_owned()))
        ),
        Intent::Dismissed(NagId::Tool("winetricks".to_owned()), Ok(()))
    );
    assert_eq!(
        answer(&runner, Effect::ResetDismissals),
        Intent::DismissalsReset(Ok(()))
    );
    assert_eq!(
        script.borrow().dismissed,
        [NagId::Tool("winetricks".to_owned())],
        "the runner hands the port the nag it was asked to dismiss"
    );
}

#[test]
fn nag_intent_maps_only_the_relevant_events() {
    assert_eq!(nag_intent(&UiEvent::Resync), Some(Intent::Reload));
    assert_eq!(
        nag_intent(&UiEvent::BackgroundProtectionChanged),
        Some(Intent::RefreshPlatform)
    );
    assert_eq!(
        nag_intent(&UiEvent::StartupJobFinished(StartupJob::BackgroundPortal)),
        Some(Intent::RefreshPlatform),
        "the portal job's result changes the background state"
    );
    for event in [
        UiEvent::GameArtChanged,
        UiEvent::ProfilesChanged {
            names: Vec::new(),
            favorite_only: false,
        },
        UiEvent::StartupJobFinished(StartupJob::Health),
        UiEvent::StartupJobFinished(StartupJob::UmuRefresh),
    ] {
        assert_eq!(nag_intent(&event), None, "{event:?}");
    }
}

fn issue(field: &str, severity: HealthIssueSeverity) -> HealthIssue {
    HealthIssue {
        field: field.to_owned(),
        path: String::new(),
        message: String::new(),
        remediation: String::new(),
        severity,
    }
}

fn tool(
    id: &str,
    available: bool,
    docs_url: &str,
    guidance: Option<(&str, &str)>,
) -> HostToolCheckResult {
    HostToolCheckResult {
        tool_id: id.to_owned(),
        display_name: id.to_owned(),
        is_available: available,
        is_required: false,
        category: "test".to_owned(),
        docs_url: docs_url.to_owned(),
        tool_version: None,
        resolved_path: None,
        install_guidance: guidance.map(|(command, alternatives)| HostToolInstallCommand {
            distro_family: "Arch".to_owned(),
            command: command.to_owned(),
            alternatives: alternatives.to_owned(),
        }),
    }
}

/// A probe result as a hostile or sloppy catalog could produce one.
fn hostile_result() -> ReadinessCheckResult {
    ReadinessCheckResult {
        checks: vec![
            issue("steam_installed", HealthIssueSeverity::Info),
            issue("umu_run_available", HealthIssueSeverity::Warning),
            issue("proton_available", HealthIssueSeverity::Error),
        ],
        all_passed: false,
        critical_failures: 1,
        warnings: 1,
        umu_install_guidance: Some(UmuInstallGuidance {
            install_command: "sudo pacman -S umu-launcher\nreboot".to_owned(),
            docs_url: "http://example.test/umu".to_owned(),
            description: "Improved\u{2028}runtime bootstrapping".to_owned(),
        }),
        steam_deck_caveats: Some(SteamDeckCaveats {
            description: "Deck".to_owned(),
            items: vec!["one".to_owned(), "two".to_owned()],
            docs_url: "HTTPS://GitHub.com/ValveSoftware/gamescope/issues".to_owned(),
        }),
        tool_checks: vec![
            tool(
                "gamescope",
                true,
                "https://github.com/ValveSoftware/gamescope",
                None,
            ),
            tool(
                "winetricks",
                false,
                "javascript:alert(1)",
                Some(("sudo pacman -S winetricks\nreboot", "   ")),
            ),
            tool(
                "mangohud",
                false,
                "https://github.com/flightlessmango/MangoHud",
                Some(("flatpak install mangohud", "Or build it from source.")),
            ),
        ],
        detected_distro_family: "Arch".to_owned(),
    }
}

#[test]
fn untrusted_catalog_text_is_sanitized() {
    let readiness = readiness(&hostile_result(), "2026-12-02 10:00".to_owned());
    assert_eq!(readiness.checked_at.as_deref(), Some("2026-12-02 10:00"));
    assert!(readiness.steam_client, "an Info row means found");
    assert!(!readiness.umu_available, "a Warning row means missing");

    let umu = readiness.umu.expect("umu guidance");
    assert_eq!(umu.docs_url, None, "http is not https");
    assert_eq!(
        umu.install_command, None,
        "a newline would run a second command when pasted"
    );
    assert_eq!(
        umu.description, "Improved runtime bootstrapping",
        "a line separator becomes a space"
    );

    let deck = readiness.deck_caveats.expect("caveats");
    assert_eq!(
        deck.docs_url.as_deref(),
        Some("HTTPS://GitHub.com/ValveSoftware/gamescope/issues"),
        "https in any case is kept"
    );
    assert_eq!(deck.items, ["one", "two"]);

    let ids: Vec<&str> = readiness
        .tools
        .iter()
        .map(|tool| tool.tool_id.as_str())
        .collect();
    assert_eq!(
        ids,
        ["winetricks", "mangohud"],
        "only the missing tools, in catalog order"
    );
    let first = readiness.tools[0]
        .guidance
        .as_ref()
        .expect("winetricks guidance");
    assert_eq!(first.docs_url, None, "javascript: is not https");
    assert_eq!(first.install_command, None, "a newline is dropped");
    assert_eq!(
        first.description, "Install winetricks on the host.",
        "blank alternatives are ignored"
    );
    let second = readiness.tools[1]
        .guidance
        .as_ref()
        .expect("mangohud guidance");
    assert_eq!(
        second.install_command.as_deref(),
        Some("flatpak install mangohud")
    );
    assert_eq!(
        second.docs_url.as_deref(),
        Some("https://github.com/flightlessmango/MangoHud")
    );
    assert_eq!(
        second.description, "Or build it from source.",
        "the catalog's own text"
    );
}

#[test]
fn a_command_with_surrounding_newlines_is_still_offered() {
    // A multi-line catalog string ends in a newline: trimmed, not dropped,
    // through the whole probe mapping (as before YAN-2814).
    let mut result = hostile_result();
    result
        .umu_install_guidance
        .as_mut()
        .expect("umu")
        .install_command = "\tsudo pacman -S umu-launcher\n".to_owned();
    result.tool_checks[2]
        .install_guidance
        .as_mut()
        .expect("mangohud guidance")
        .command = "flatpak install mangohud\r\n".to_owned();
    let readiness = readiness(&result, "now".to_owned());
    assert_eq!(
        readiness.umu.expect("umu").install_command.as_deref(),
        Some("sudo pacman -S umu-launcher")
    );
    assert_eq!(
        readiness.tools[1]
            .guidance
            .as_ref()
            .expect("guidance")
            .install_command
            .as_deref(),
        Some("flatpak install mangohud")
    );
}

#[test]
fn links_go_through_the_wizards_shared_check() {
    // The link check lives in `onboarding::app` (its table is in
    // `onboarding/app_tests.rs`); the nag bridge maps through it (YAN-2814),
    // so a link the wizard drops is never offered on a banner either.
    let mut result = hostile_result();
    result.tool_checks[2].docs_url = "https://example.test:70000/docs".to_owned();
    result
        .steam_deck_caveats
        .as_mut()
        .expect("caveats")
        .docs_url = "https://[evil.example]/docs".to_owned();
    let readiness = readiness(&result, "now".to_owned());
    let mangohud = readiness.tools[1].guidance.as_ref().expect("guidance");
    assert_eq!(mangohud.docs_url, None, "out-of-range port");
    assert_eq!(
        readiness.deck_caveats.expect("caveats").docs_url,
        None,
        "a bracketed name is not an IPv6 literal"
    );
}

#[test]
fn commands_must_be_single_printable_lines() {
    assert_eq!(
        plain_command("  sudo pacman -S winetricks "),
        Some("sudo pacman -S winetricks".to_owned()),
        "trimmed like the banner shows it"
    );
    for dropped in [
        "",
        "   ",
        "\n",
        "a\nb",
        "a\u{2028}b",
        "a\u{200B}b",
        "a\u{202E}b",
        "a\u{FEFF}b",
        // Invisible format characters and private-use glyphs the widgets
        // sanitizer flattens: a command carrying one would read differently
        // from what it runs, so the Copy button must never offer it.
        "a\u{2060}b",
        "a\u{061C}b",
        "a\u{00AD}b",
        "a\u{E000}b",
        "a\u{3164}b",
        // The banner collapses whitespace runs: a command whose inner
        // spacing it would change is not offered.
        "printf '%s' 'a  b'",
        "a\tb",
    ] {
        assert_eq!(plain_command(dropped), None, "{dropped:?}");
    }
}

#[test]
fn a_command_longer_than_one_banner_line_is_not_offered() {
    let fits = "x".repeat(MAX_GUIDANCE_LINE);
    assert_eq!(plain_command(&fits), Some(fits.clone()));
    // The banner would cut it with an ellipsis, so the clipboard would carry
    // text the user never saw: not offered at all (no Copy button).
    let overlong = format!("{fits}y");
    assert_eq!(plain_command(&overlong), None);
    // Characters, not bytes: a two-byte character still fits.
    let wide = "é".repeat(MAX_GUIDANCE_LINE);
    assert_eq!(plain_command(&wide), Some(wide));
}

#[test]
fn an_offered_command_is_exactly_what_the_banner_shows() {
    use crosshook_widgets::text::one_line;
    for raw in [
        "sudo pacman -S umu-launcher",
        "  apt install umu  ",
        "flatpak install flathub org.openwinecomponents.umu.umu-launcher",
        "printf '%s' 'a  b'",
        "a\u{0301}\u{0301}\u{0301}\u{0301}\u{0301}\u{0301}b",
    ] {
        if let Some(copied) = plain_command(raw) {
            assert_eq!(one_line(raw, MAX_GUIDANCE_LINE), copied, "{raw:?}");
            assert!(copied.chars().count() <= MAX_GUIDANCE_LINE);
        }
    }
}

#[test]
fn a_pending_holder_after_a_dead_portal_job_is_unavailable() {
    use BackgroundProtection as Shown;
    use BackgroundProtectionState::{Available, Degraded, NotApplicable, Pending, Unavailable};

    let skipped = JobState::Skipped {
        reason: "fixture".to_owned(),
    };
    let failed = JobState::Failed {
        message: "portal".to_owned(),
    };
    assert_eq!(
        background_protection(Pending, &skipped),
        Shown::Unavailable,
        "a request that never ran cannot complete"
    );
    assert_eq!(background_protection(Pending, &failed), Shown::Unavailable);
    for running in [JobState::Pending, JobState::Running] {
        assert_eq!(
            background_protection(Pending, &running),
            Shown::Pending,
            "still in flight"
        );
    }
    assert_eq!(
        background_protection(Pending, &JobState::Complete { data: Available }),
        Shown::Pending,
        "the holder decides once the job completed"
    );
    assert_eq!(
        background_protection(Available, &skipped),
        Shown::Granted,
        "a resolved holder ignores the job state"
    );
    assert_eq!(background_protection(Degraded, &failed), Shown::Denied);
    assert_eq!(
        background_protection(Unavailable, &skipped),
        Shown::Unavailable
    );
    assert_eq!(
        background_protection(NotApplicable, &skipped),
        Shown::NotApplicable,
        "native: the portal does not apply"
    );

    let facts = platform_facts(true, false, true, false, Pending, &skipped);
    assert_eq!(
        (
            facts.flatpak,
            facts.steam_deck,
            facts.gamescope,
            facts.unshare_net,
            facts.background,
        ),
        (true, false, true, false, Shown::Unavailable)
    );
}

/// The production port against the real services on the fixture stores.
#[cfg(feature = "test-support")]
mod fixture_port {
    use std::collections::{BTreeSet, HashSet};
    use std::time::{Duration, Instant};

    use crosshook_core::settings::AppSettingsData;

    use super::super::AppNags;
    use super::*;
    use crate::testing::{fixture_app, FixtureApp};

    /// Polls a port future while the fixture app's runtime does the work.
    #[allow(clippy::disallowed_methods)] // test driver waits for the app runtime, never a UI thread
    fn wait<T>(future: LocalFuture<T>) -> T {
        let mut future = future;
        let mut cx = Context::from_waker(Waker::noop());
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            if let Poll::Ready(value) = future.as_mut().poll(&mut cx) {
                return value;
            }
            assert!(Instant::now() < deadline, "port future did not finish");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// The settings the fixture's store holds, read through its service on
    /// the fixture's runtime (the service uses the blocking pool).
    fn settings_of(fixture: &FixtureApp) -> AppSettingsData {
        let service = fixture.app().services().settings.clone();
        let spawned = fixture
            .app()
            .spawn(async move { service.load().await.expect("settings").data });
        wait(Box::pin(
            async move { spawned.await.expect("runtime alive") },
        ))
    }

    /// The persisted readiness-nag dismissal rows (SQLite).
    fn rows(fixture: &FixtureApp) -> HashSet<String> {
        fixture
            .app()
            .stores()
            .metadata
            .get_dismissed_readiness_nags()
            .expect("rows")
    }

    #[test]
    fn load_reports_the_live_platform_and_an_empty_dismissal_set() {
        let fixture = fixture_app().expect("fixture app");
        let port = AppNags::for_fixture(&fixture);
        let inputs = wait(port.load()).expect("probe");

        assert!(
            !inputs.platform.flatpak,
            "the fixture host runs outside Flatpak"
        );
        assert_eq!(
            inputs.platform.background,
            BackgroundProtection::NotApplicable,
            "a native host has no portal to ask"
        );
        assert_eq!(
            inputs.platform.gamescope,
            crosshook_core::launch::is_inside_gamescope_session(),
            "the session flag is read live"
        );
        assert!(
            inputs.readiness.checked_at.is_some(),
            "stamped with a display label"
        );
        assert!(
            inputs.persisted_dismissals.is_empty(),
            "a fresh fixture dismissed nothing"
        );

        // Only the missing tools, in catalog order, with the same facts a
        // direct probe reports.
        let app = fixture.app().clone();
        let direct = wait(Box::pin(async move {
            app.services()
                .onboarding
                .check_generalized_readiness()
                .await
                .expect("direct probe")
        }));
        let expected = readiness(&direct, inputs.readiness.checked_at.clone().unwrap());
        assert_eq!(inputs.readiness, expected);
    }

    #[test]
    fn a_dismissal_is_written_for_classic_and_the_reset_clears_it() {
        let fixture = fixture_app().expect("fixture app");
        let port = AppNags::for_fixture(&fixture);

        wait(port.dismiss(NagId::UmuInstall)).expect("dismiss umu");
        let settings = settings_of(&fixture);
        assert!(
            settings.install_nag_dismissed_at.is_some(),
            "settings.toml keeps the legacy timestamp"
        );
        assert!(settings.steam_deck_caveats_dismissed_at.is_none());
        assert!(
            rows(&fixture).contains("umu_run"),
            "and it is mirrored to the SQLite rows Classic reads"
        );

        wait(port.dismiss(NagId::SteamDeckCaveats)).expect("dismiss deck");
        assert!(settings_of(&fixture)
            .steam_deck_caveats_dismissed_at
            .is_some());
        wait(port.dismiss(NagId::Tool("winetricks".to_owned()))).expect("dismiss tool");
        let every: HashSet<String> = [
            "umu_run".to_owned(),
            "steam_deck_caveats".to_owned(),
            "winetricks".to_owned(),
        ]
        .into();
        assert_eq!(rows(&fixture), every);

        // A session-only nag writes nothing.
        wait(port.dismiss(NagId::GamescopeSession)).expect("session-only");
        assert_eq!(rows(&fixture), every);

        // A probe reports them as persisted, so Reset has something to do.
        let inputs = wait(port.load()).expect("probe");
        assert_eq!(
            inputs.persisted_dismissals,
            BTreeSet::from([
                "steam_deck_caveats".to_owned(),
                "umu_run".to_owned(),
                "winetricks".to_owned(),
            ])
        );

        wait(port.reset()).expect("reset");
        let settings = settings_of(&fixture);
        assert!(settings.install_nag_dismissed_at.is_none());
        assert!(settings.steam_deck_caveats_dismissed_at.is_none());
        assert!(rows(&fixture).is_empty());
    }

    /// The board's subscription end to end: events published on the fixture
    /// bus reach the port through the real `app_events` stream.
    #[gpui::test]
    fn the_fixture_bus_drives_reload_then_a_platform_refresh(cx: &mut gpui::TestAppContext) {
        use crosshook_app::AppEvent;
        use crosshook_widgets::overlay::Overlays;
        use gpui::{div, AppContext as _, Context, Entity, IntoElement, Render, Window};

        use crate::screens::nag_board::{NagBoard, NagBoardHost};
        use crate::testing::{self, fixture_session};

        /// A root that only keeps the board alive.
        struct Root {
            _board: Entity<NagBoard>,
        }

        impl Render for Root {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                div()
            }
        }

        let fixture = fixture_app().expect("fixture app");
        let session = fixture_session(&fixture);
        let script = Rc::new(RefCell::new(Script::default()));
        let (sim, _root) = testing::open(cx, {
            let script = script.clone();
            move |_, cx| {
                let overlays = Overlays::new(cx);
                let board = cx.new(|cx| {
                    NagBoard::new(
                        NagBoardHost {
                            port: Rc::new(FakePort(script)),
                            events: Some(session),
                            links: None,
                        },
                        overlays,
                        cx,
                    )
                });
                cx.new(|_| Root { _board: board })
            }
        })
        .expect("open the board");
        sim.render(cx);
        assert_eq!(calls(&script), ["load"], "the mount probes once");

        fixture.app().events().publish(AppEvent::GameArtChanged);
        sim.render(cx);
        assert_eq!(
            calls(&script),
            ["load"],
            "an unrelated event changes nothing"
        );

        fixture
            .app()
            .events()
            .publish(AppEvent::Resync { missed: 1 });
        sim.render(cx);
        fixture
            .app()
            .events()
            .publish(AppEvent::BackgroundProtectionChanged);
        sim.render(cx);
        assert_eq!(
            calls(&script),
            ["load", "load", "platform"],
            "a resync re-probes, then the protection change refreshes the live facts"
        );
    }
}

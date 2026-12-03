//! The drawn Gamescope tab: the session warning from the nag board's
//! platform facts, the capability banner and the body with Classic's copy.

use std::cell::RefCell;
use std::rc::Rc;

use crosshook_view_model::launch::options::gamescope::SESSION_WARNING;
use crosshook_view_model::launch::options::{
    CapabilityStatus, GamescopeFlag, LaunchSubTab, ResolutionTarget,
};
use crosshook_view_model::launch::LaunchMethod;
use crosshook_view_model::nags::{NagInputs, PlatformFacts, PlatformLive};
use crosshook_widgets::overlay::Overlays;
use gpui::accesskit::Role;
use gpui::{AppContext as _, Entity, TestAppContext};

use super::super::gamescope_form::GamescopeSection;
use super::super::gamescope_tab::GamescopeTab;
use super::super::LaunchSubTabs;
use super::drawn;
use super::gamescope::{available, draft, fake_with_gamescope, open, FPS, WIDTH};
use super::{host, profile, tabs_with};
use crate::platform::clipboard::Clipboard as _;
use crate::screens::nag_board::fake::{FakePort, Script};
use crate::screens::nag_board::{NagBoard, NagBoardHost};

/// Shows the Gamescope tab of `alpha` in a window.
fn drawn_tab(
    tabs: &Entity<LaunchSubTabs>,
    cx: &mut TestAppContext,
) -> (crate::testing::Simulator, Entity<GamescopeTab>) {
    let sim = drawn::open_tabs(tabs, cx);
    tabs.update(cx, |t, cx| {
        t.sync_profile(profile("alpha", LaunchMethod::ProtonRun, ""), cx);
        t.select(LaunchSubTab::Gamescope, cx);
    });
    cx.run_until_parked();
    sim.render(cx);
    let tab = tabs.read_with(cx, |t, _| t.gamescope().clone());
    (sim, tab)
}

fn leak(text: String) -> &'static str {
    Box::leak(text.into_boxed_str())
}

/// A nag board whose probe reports the gamescope session as `inside`.
fn board_reporting(
    inside: bool,
    cx: &mut TestAppContext,
) -> (Entity<NagBoard>, Rc<RefCell<Script>>) {
    let script = Rc::new(RefCell::new(Script {
        inputs: NagInputs {
            platform: PlatformFacts {
                gamescope: inside,
                ..PlatformFacts::default()
            },
            ..NagInputs::default()
        },
        live: PlatformLive {
            gamescope: inside,
            ..PlatformLive::default()
        },
        ..Script::default()
    }));
    let port = Rc::new(FakePort(script.clone()));
    let board = cx.update(|cx| {
        let overlays = Overlays::new(cx);
        cx.new(|cx| {
            NagBoard::new(
                NagBoardHost {
                    port: port.clone(),
                    events: None,
                    links: None,
                },
                overlays,
                cx,
            )
        })
    });
    (board, script)
}

#[gpui::test]
fn the_session_warning_follows_the_platform_facts(cx: &mut TestAppContext) {
    let fake = fake_with_gamescope();
    let (board, script) = board_reporting(true, cx);
    cx.run_until_parked();
    let host = super::super::LaunchOptionsHost {
        nags: Some(board.clone()),
        ..host(&fake)
    };
    let tabs = cx.update(|cx| cx.new(|cx| LaunchSubTabs::new(host, cx)));
    let (sim, tab) = drawn_tab(&tabs, cx);
    let warning = leak(format!("banner:{SESSION_WARNING}"));
    assert!(tab.read_with(cx, |tab, _| tab.inside_session()));
    assert_eq!(
        tab.read_with(cx, |tab, _| tab.session_warning()),
        Some(SESSION_WARNING)
    );
    assert!(sim.drawn(cx, warning).is_some());
    let banner = sim.find(cx, "launch.options.gamescope.session");
    assert_eq!(banner.role(), Some(gpui::Role::Alert));
    // Only the probe the board made on mount: the panel never probes.
    assert_eq!(script.borrow().calls, ["load"]);

    // Off: no warning while inside the session.
    tab.update(cx, |tab, cx| tab.set_enabled(false, cx));
    sim.render(cx);
    assert!(sim.drawn(cx, warning).is_none());
    tab.update(cx, |tab, cx| tab.set_enabled(true, cx));

    // The facts change (re-read by the board's owner): the warning goes.
    script.borrow_mut().live.gamescope = false;
    board.update(cx, NagBoard::refresh_platform);
    cx.run_until_parked();
    sim.render(cx);
    assert!(!tab.read_with(cx, |tab, _| tab.inside_session()));
    assert!(sim.drawn(cx, warning).is_none());
}

#[gpui::test]
fn without_a_board_there_is_no_session_warning(cx: &mut TestAppContext) {
    let fake = fake_with_gamescope();
    let (_tabs, tab) = open(&fake, cx);
    assert!(!tab.read_with(cx, |tab, _| tab.inside_session()));
    assert_eq!(tab.read_with(cx, |tab, _| tab.session_warning()), None);
}

#[gpui::test]
fn an_unavailable_capability_warns_and_disables_the_body(cx: &mut TestAppContext) {
    let fake = fake_with_gamescope();
    fake.0.borrow_mut().capabilities = vec![CapabilityStatus {
        id: "gamescope".into(),
        unavailable: true,
        rationale: Some("Gamescope is not installed.".into()),
        missing_tool_ids: vec!["gamescope".into()],
        install_command: Some("sudo pacman -S gamescope".into()),
        docs_url: Some("https://github.com/ValveSoftware/gamescope".into()),
    }];
    let tabs = tabs_with(&fake, cx);
    let (sim, tab) = drawn_tab(&tabs, cx);
    let banner = sim.find(cx, "launch.options.gamescope.capability");
    assert_eq!(banner.role(), Some(gpui::Role::Alert));
    assert!(sim
        .drawn(cx, "banner:Gamescope is not installed.")
        .is_some());
    assert!(sim
        .drawn(cx, "launch.options.gamescope.body.disabled")
        .is_some());
    let nodes = drawn::nodes(&sim, cx);
    assert!(
        drawn::has(&nodes, Role::Button, "Copy install command"),
        "{nodes:?}"
    );
    assert!(!drawn::has(&nodes, Role::Button, "Open docs"));

    tab.update(cx, |tab, cx| tab.set_flag(GamescopeFlag::Hdr, true, cx));
    assert!(!draft(&tab, cx).hdr_enabled, "the body takes no edits");
    tab.update(cx, |tab, cx| tab.set_text(FPS, "60".into(), cx));
    assert_eq!(draft(&tab, cx).frame_rate_limit, None);
    tab.update(cx, GamescopeTab::copy_install_command);
    let clipboard = fake.0.borrow().clipboard.clone();
    assert_eq!(
        cx.update(|cx| clipboard.read_text(cx)).as_deref(),
        Some("sudo pacman -S gamescope")
    );
}

#[gpui::test]
fn the_body_draws_its_controls_with_classic_copy(cx: &mut TestAppContext) {
    let fake = fake_with_gamescope();
    fake.0.borrow_mut().capabilities = vec![available(Some("Gamescope is ready."))];
    let tabs = tabs_with(&fake, cx);
    let (sim, tab) = drawn_tab(&tabs, cx);
    tab.update(cx, |tab, cx| {
        tab.set_flag(GamescopeFlag::Fullscreen, true, cx);
        tab.choose_resolution(ResolutionTarget::Internal, "1280x720", cx);
    });
    sim.render(cx);
    // The settings follow "enabled" (on); "Advanced" starts collapsed, since
    // neither allow nested nor extra arguments is set.
    assert!(sim
        .drawn(cx, "collapsible-open:launch.options.gamescope.settings")
        .is_some());
    assert!(sim
        .drawn(cx, "collapsible:launch.options.gamescope.advanced")
        .is_some());
    assert!(sim
        .drawn(cx, "collapsible-open:launch.options.gamescope.advanced")
        .is_none());
    assert!(sim
        .drawn(cx, "field-help:launch.options.gamescope.extra_args")
        .is_none());
    tab.update(cx, |tab, cx| {
        tab.set_section(GamescopeSection::Advanced, true, cx);
    });
    sim.render(cx);
    assert!(sim.drawn(cx, "section:Gamescope Configuration").is_some());
    assert!(sim.drawn(cx, "banner:Gamescope is ready.").is_some());
    assert!(sim
        .drawn(cx, "launch.options.gamescope.body.enabled")
        .is_some());
    for selector in [
        "checkbox-checked:launch.options.gamescope.enabled",
        "checkbox-checked:launch.options.gamescope.fullscreen",
        "field-help:launch.options.gamescope.internal",
        "field-help:launch.options.gamescope.output",
        "field-help:launch.options.gamescope.fsr_sharpness",
        "field-help:launch.options.gamescope.extra_args",
    ] {
        assert!(sim.drawn(cx, selector).is_some(), "{selector}");
    }
    assert!(sim
        .drawn(cx, "checkbox-checked:launch.options.gamescope.borderless")
        .is_none());
    // The collapsible titles are their headers' names (asserted below).
    for text in [
        "Resolution",
        "Performance",
        "Display Flags",
        "HDR",
        "Launch gamescope even when already inside a gamescope session (e.g. Steam Deck Game Mode).",
    ] {
        assert!(sim.drawn(cx, text).is_some(), "{text}");
    }
    let nodes = drawn::nodes(&sim, cx);
    for name in ["Gamescope Settings", "Advanced"] {
        assert!(drawn::has(&nodes, Role::Button, name), "{name}: {nodes:?}");
    }
    for name in [
        "Enable gamescope compositor wrapper",
        "Fullscreen",
        "Borderless",
        "Grab cursor",
        "Force grab cursor",
        "Enable HDR",
        "Allow nested sessions",
    ] {
        assert!(
            drawn::has(&nodes, Role::CheckBox, name),
            "{name}: {nodes:?}"
        );
    }
    for name in [
        "Internal Resolution width",
        "Output Resolution height",
        "Frame Rate Limit",
        "FSR Sharpness",
        "Extra arguments",
    ] {
        assert!(
            drawn::has(&nodes, Role::TextInput, name),
            "{name}: {nodes:?}"
        );
    }

    tab.update(cx, |tab, cx| tab.set_text(FPS, "6.5".into(), cx));
    sim.render(cx);
    assert!(sim
        .drawn(cx, "field-error:launch.options.gamescope.frame_rate_limit")
        .is_some());
    tab.update(cx, |tab, cx| tab.set_text(WIDTH, "x".into(), cx));
    sim.render(cx);
    assert!(sim
        .drawn(cx, "field-error:launch.options.gamescope.internal")
        .is_some());
}

#[gpui::test]
fn the_settings_fold_away_while_gamescope_is_off(cx: &mut TestAppContext) {
    let fake = fake_with_gamescope();
    fake.0.borrow_mut().capabilities = vec![available(None)];
    let tabs = tabs_with(&fake, cx);
    let (sim, tab) = drawn_tab(&tabs, cx);
    tab.update(cx, |tab, cx| tab.set_enabled(false, cx));
    sim.render(cx);
    assert!(sim
        .drawn(cx, "collapsible:launch.options.gamescope.settings")
        .is_some());
    assert!(sim
        .drawn(cx, "collapsible-open:launch.options.gamescope.settings")
        .is_none());
    assert!(sim
        .drawn(cx, "launch.options.gamescope.body.disabled")
        .is_none());

    // Opening it by hand shows the inert body; turning gamescope on follows "enabled" again.
    tab.update(cx, |tab, cx| {
        tab.set_section(GamescopeSection::Settings, true, cx);
    });
    sim.render(cx);
    assert!(sim
        .drawn(cx, "launch.options.gamescope.body.disabled")
        .is_some());
    tab.update(cx, |tab, cx| tab.set_enabled(true, cx));
    sim.render(cx);
    assert!(sim
        .drawn(cx, "launch.options.gamescope.body.enabled")
        .is_some());
}

//! Keyboard reach over the Gamescope, MangoHud and Optimizations bodies: a
//! Tab walk reaches every control, collapsed sections hide theirs until
//! Enter (the controller's A) opens them, and the Optimizations detail tabs
//! switch with Right (the D-pad).

use crosshook_view_model::launch::options::gamescope::GamescopeNumber;
use crosshook_view_model::launch::options::{
    GamescopeFilter, GamescopeFlag, GamescopeText, LaunchSubTab, MangoHudStat, OptimizationSection,
};
use crosshook_view_model::launch::LaunchMethod;
use crosshook_widgets::focus::FocusId;
use gpui::{AppContext as _, Entity, TestAppContext};

use super::super::LaunchSubTabs;
use super::drawn::{self, Harness};
use super::gamescope::fake_with_gamescope;
use super::mangohud::fake_with_mangohud;
use super::optimizations::fake_with_catalog;
use super::{profile, tabs_with, Fake};
use crate::testing::Simulator;

/// Tall enough that every body draws whole.
const VIEWPORT: (f32, f32) = (960., 3200.);

/// Draws `alpha`'s `tab`.
fn open(
    fake: &Fake,
    tab: LaunchSubTab,
    cx: &mut TestAppContext,
) -> (Simulator, Entity<Harness>, Entity<LaunchSubTabs>) {
    let tabs = tabs_with(fake, cx);
    let (sim, harness) = drawn::open_tabs_at(&tabs, VIEWPORT, cx);
    tabs.update(cx, |t, cx| {
        t.sync_profile(profile("alpha", LaunchMethod::ProtonRun, ""), cx);
        t.select(tab, cx);
    });
    cx.run_until_parked();
    sim.render(cx);
    sim.render(cx);
    (sim, harness, tabs)
}

fn focused(harness: &Entity<Harness>, cx: &mut TestAppContext) -> Option<String> {
    harness.read_with(cx, |h, _| {
        h.focus.zones().focused().map(|id| id.as_str().to_owned())
    })
}

fn focus(sim: &Simulator, harness: &Entity<Harness>, id: &str, cx: &mut TestAppContext) {
    let id = FocusId::from(id.to_owned());
    cx.update_window(sim.window(), |_, window, cx| {
        harness.update(cx, |h, cx| {
            assert!(h.focus.focus(&id, window, cx), "focus {id:?}");
        });
    })
    .expect("window");
    sim.render(cx);
    assert_eq!(focused(harness, cx).as_deref(), Some(id.as_str()));
}

/// Presses `key` `steps` times from `start`, returning every control that held focus.
fn walk(
    sim: &Simulator,
    harness: &Entity<Harness>,
    start: &str,
    key: &str,
    steps: usize,
    cx: &mut TestAppContext,
) -> Vec<String> {
    focus(sim, harness, start, cx);
    let mut reached = vec![start.to_owned()];
    for _ in 0..steps {
        sim.tap_key(cx, key);
        reached.extend(focused(harness, cx));
    }
    reached
}

fn assert_reached(reached: &[String], expected: &[String]) {
    for control in expected {
        assert!(
            reached.contains(control),
            "{control} not reached: {reached:?}"
        );
    }
}

fn assert_skipped(reached: &[String], hidden: &[String]) {
    for control in hidden {
        assert!(
            !reached.contains(control),
            "{control} reached while collapsed"
        );
    }
}

/// Enter on the collapsed `header` opens it, keeps focus there, and the next
/// Tabs reach `inside`.
fn enter_opens(
    sim: &Simulator,
    harness: &Entity<Harness>,
    header: &str,
    inside: &[String],
    cx: &mut TestAppContext,
) {
    focus(sim, harness, header, cx);
    sim.tap_key(cx, "enter");
    sim.render(cx);
    assert_eq!(focused(harness, cx).as_deref(), Some(header));
    let opened = walk(sim, harness, header, "tab", inside.len() + 2, cx);
    assert_reached(&opened, inside);
}

fn gs(suffix: &str) -> String {
    format!("launch.options.gamescope.{suffix}")
}

#[gpui::test]
fn the_gamescope_body_is_reached_by_keyboard(cx: &mut TestAppContext) {
    let fake = fake_with_gamescope();
    let (sim, harness, tabs) = open(&fake, LaunchSubTab::Gamescope, cx);
    // The sharpness takes focus only under FSR.
    let gamescope = tabs.read_with(cx, |t, _| t.gamescope().clone());
    gamescope.update(cx, |tab, cx| {
        tab.choose_filter(Some(GamescopeFilter::Fsr), cx);
    });
    sim.render(cx);
    sim.render(cx);

    let reached = walk(&sim, &harness, &gs("enabled"), "tab", 40, cx);
    let mut expected: Vec<String> = [
        "settings",
        "internal.preset",
        "output.preset",
        "upscale_filter",
        "advanced",
    ]
    .into_iter()
    .map(gs)
    .collect();
    expected.extend(
        GamescopeNumber::ALL
            .into_iter()
            .map(|n| gs(GamescopeText::Number(n).id())),
    );
    expected.extend(
        [
            GamescopeFlag::Fullscreen,
            GamescopeFlag::Borderless,
            GamescopeFlag::GrabCursor,
            GamescopeFlag::ForceGrabCursor,
            GamescopeFlag::Hdr,
        ]
        .map(|flag| gs(flag.id())),
    );
    assert_reached(&reached, &expected);
    // "Advanced" starts collapsed (nothing in it is set): its controls are no Tab stops.
    let advanced = [
        gs(GamescopeFlag::AllowNested.id()),
        gs(GamescopeText::ExtraArgs.id()),
    ];
    assert_skipped(&reached, &advanced);
    enter_opens(&sim, &harness, &gs("advanced"), &advanced, cx);
}

fn mh(suffix: &str) -> String {
    format!("launch.options.mangohud.{suffix}")
}

#[gpui::test]
fn the_mangohud_body_is_reached_by_keyboard(cx: &mut TestAppContext) {
    let fake = fake_with_mangohud();
    let (sim, harness, _tabs) = open(&fake, LaunchSubTab::MangoHud, cx);
    let reached = walk(&sim, &harness, &mh("enabled"), "tab", 16, cx);
    assert_reached(&reached, &["preset", "position", "fps", "stats"].map(mh));
    // "Displayed Stats" starts collapsed (no stat shown).
    let stats: Vec<String> = MangoHudStat::ALL
        .into_iter()
        .map(|stat| mh(&format!("stat.{}", stat.id())))
        .collect();
    assert_skipped(&reached, &stats);
    enter_opens(&sim, &harness, &mh("stats"), &stats, cx);
}

fn opt(suffix: &str) -> String {
    format!("launch.options.opt.{suffix}")
}

#[gpui::test]
fn the_optimizations_body_is_reached_by_keyboard_and_the_d_pad(cx: &mut TestAppContext) {
    let fake = fake_with_catalog();
    // The production keymap's strip keys (`testing::initialize` leaves them out).
    cx.update(crosshook_widgets::form::bind_keys);
    let (sim, harness, tabs) = open(&fake, LaunchSubTab::Optimizations, cx);
    let reached = walk(&sim, &harness, &opt("preset"), "tab", 20, cx);
    let recommended: Vec<String> = [
        "manual",
        "manual_save",
        "level.0",
        "option.hud",
        "option.hud.info",
        "option.nohud",
        "option.nohud.info",
        "option.cursor",
        "option.cursor.info",
    ]
    .into_iter()
    .map(opt)
    .collect();
    assert_reached(&reached, &recommended);
    // The detail tabs are one roving stop, and the advanced option is not drawn yet.
    assert_skipped(&reached, &[opt("level.1"), opt("option.hdr")]);

    // Right on the strip (the D-pad) selects Advanced; Tab then reaches its option.
    focus(&sim, &harness, &opt("level.0"), cx);
    sim.tap_key(cx, "right");
    sim.render(cx);
    assert_eq!(focused(&harness, cx), Some(opt("level.1")));
    let tab = tabs.read_with(cx, |t, _| t.optimizations().clone());
    assert_eq!(
        tab.read_with(cx, |tab, _| tab.section()),
        OptimizationSection::Advanced
    );
    let advanced = walk(&sim, &harness, &opt("level.1"), "tab", 4, cx);
    assert_reached(&advanced, &[opt("option.hdr"), opt("option.hdr.info")]);
}

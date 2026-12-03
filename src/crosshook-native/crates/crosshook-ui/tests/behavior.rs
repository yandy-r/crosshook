// Test driver: fixture files, child processes and snapshot I/O on test threads,
// never a UI thread.
#![allow(clippy::disallowed_methods)]

mod support;

use std::rc::Rc;

use crosshook_ui::shell::{
    LayoutLimits, LayoutPrefs, Route as ShellRoute, Shell as NativeShell, ShellHost,
};
use crosshook_ui::testing::{fixture_app, open, Simulator};
use gpui::{AppContext as _, ElementId, Entity, TestAppContext};
use support::{ExampleData, Route, Shell};

const INPUT: &str = "settings.limit.input";
const ERROR: &str = "settings.limit.error";

fn example(cx: &mut TestAppContext, route: Route) -> (Simulator, Entity<Shell>) {
    let fixture = fixture_app().unwrap();
    let data = ExampleData::load(&fixture).unwrap();
    open(cx, support::build(data, route)).unwrap()
}

fn native_shell(cx: &mut TestAppContext) -> (Simulator, Entity<NativeShell>) {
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
        open_classic: Rc::new(|_, _, _| panic!("unexpected Classic handoff")),
        detail: "fixture".into(),
        library: None,
        hero: None,
        launch: None,
        settings: None,
        proton_manager: None,
        community: None,
        health: None,
        discover: None,
        host_tools: None,
        install: None,
        onboarding: None,
        instance_unguarded: false,
        nags: None,
        controller_mode: false,
        collections: None,
        pad_layout: crosshook_widgets::icons::PadLayout::Xbox,
    };
    open(cx, |window, cx| {
        cx.new(|cx| NativeShell::new(host, window, cx))
    })
    .unwrap()
}

fn focused(sim: Simulator, cx: &mut TestAppContext) -> ElementId {
    sim.focus_path(cx).unwrap().pop().unwrap()
}

#[gpui::test]
fn fixture_reconciles_profiles_into_temporary_stores(_: &mut TestAppContext) {
    let first = fixture_app().unwrap();
    let second = fixture_app().unwrap();
    assert_ne!(first.root(), second.root());
    let stores = first.app().stores();
    assert_eq!(
        stores.profiles.list().unwrap(),
        ["bench-game-0000", "bench-game-0001"]
    );
    assert!(stores.settings.load().unwrap().offline_mode);
    assert!(stores
        .metadata
        .lookup_profile_id("bench-game-0000")
        .unwrap()
        .is_some());

    let path = first.root().to_owned();
    let profile = stores.profiles.load("bench-game-0000").unwrap();
    assert!(std::path::Path::new(&profile.game.executable_path).starts_with(&path));
    drop(first);
    assert!(!path.exists());
    assert!(second.root().exists());
}

#[gpui::test]
fn shell_switches_routes_by_click(cx: &mut TestAppContext) {
    let (sim, shell) = native_shell(cx);
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.route()),
        ShellRoute::Library
    );
    sim.click(cx, "nav.install");
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.route()).info().id,
        "install"
    );
    sim.click(cx, "nav.library");
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.route()),
        ShellRoute::Library
    );
}

#[gpui::test]
fn shell_switches_routes_by_keyboard(cx: &mut TestAppContext) {
    let (sim, shell) = native_shell(cx);
    sim.click(cx, "nav.install");
    sim.tap_key(cx, "alt-left");
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.route()),
        ShellRoute::Library
    );
    sim.tap_key(cx, "alt-right");
    assert_eq!(
        shell.read_with(cx, |shell, _| shell.route()).info().id,
        "install"
    );
}

#[gpui::test]
fn shell_exposes_navigation_and_profile_names(cx: &mut TestAppContext) {
    let (sim, _) = example(cx, Route::Library);
    let settings = sim.find(cx, "nav.settings");
    assert_eq!(settings.label(), Some("Settings"));
    assert_eq!(settings.role(), Some(gpui::Role::Button));
    let profile = sim.find(cx, ("profile", 0usize));
    assert_eq!(profile.label(), Some("Bench Game 0000"));
    assert_eq!(profile.role(), Some(gpui::Role::ListItem));
}

#[gpui::test]
fn f6_moves_from_sidebar_to_content_and_back(cx: &mut TestAppContext) {
    let (sim, _) = example(cx, Route::Library);
    sim.tap_key(cx, "tab");
    assert_eq!(focused(sim, cx), "nav.library".into());
    sim.tap_key(cx, "f6");
    assert_eq!(focused(sim, cx), "library.open-dialog".into());
    sim.tap_key(cx, "shift-f6");
    assert_eq!(focused(sim, cx), "nav.library".into());
}

#[gpui::test]
fn settings_field_reports_validation_error(cx: &mut TestAppContext) {
    let (sim, _) = example(cx, Route::Settings);
    assert!(sim.try_find(cx, ERROR).is_none());
    sim.click(cx, INPUT);
    sim.tap_key(cx, "secondary-a");
    sim.typewrite(cx, INPUT, "0");
    assert_eq!(sim.find(cx, INPUT).value(), Some("0"));
    sim.click(cx, "settings.validate");
    assert_eq!(sim.find(cx, ERROR).role(), Some(gpui::Role::Alert));
    assert_eq!(sim.find(cx, INPUT).label(), Some("Recent files limit"));
}

#[gpui::test]
fn settings_clears_validation_error_after_edit(cx: &mut TestAppContext) {
    let (sim, _) = example(cx, Route::Settings);
    sim.click(cx, INPUT);
    sim.tap_key(cx, "secondary-a");
    sim.tap_key(cx, "backspace");
    sim.click(cx, "settings.validate");
    assert!(sim.try_find(cx, ERROR).is_some());
    sim.typewrite(cx, INPUT, "25");
    assert_eq!(sim.find(cx, INPUT).value(), Some("25"));
    assert!(sim.try_find(cx, ERROR).is_none());
}

#[gpui::test]
fn a_modal_traps_tab_and_zone_traversal(cx: &mut TestAppContext) {
    let (sim, _) = example(cx, Route::Library);
    sim.click(cx, "library.open-dialog");
    let cancel = focused(sim, cx);
    assert_eq!(sim.find(cx, cancel.clone()).label(), Some("Cancel"));
    sim.tap_key(cx, "tab");
    let confirm = focused(sim, cx);
    assert_ne!(confirm, cancel);
    assert_eq!(sim.find(cx, confirm.clone()).label(), Some("Confirm"));
    sim.tap_key(cx, "f6");
    assert_eq!(focused(sim, cx), confirm);
    sim.tap_key(cx, "tab");
    assert_eq!(focused(sim, cx), cancel);
}

#[gpui::test]
fn escape_closes_modal_and_restores_opener(cx: &mut TestAppContext) {
    let (sim, _) = example(cx, Route::Library);
    sim.tap_key(cx, "tab");
    sim.tap_key(cx, "f6");
    let opener = focused(sim, cx);
    sim.tap_key(cx, "enter");
    assert_ne!(focused(sim, cx), opener);
    sim.tap_key(cx, "escape");
    assert_eq!(focused(sim, cx), opener);
}

#[gpui::test]
fn log_view_appends_without_replacing_existing_lines(cx: &mut TestAppContext) {
    let (sim, shell) = example(cx, Route::Logs);
    sim.click(cx, "launch-log.copy");
    let original = cx.read_from_clipboard().unwrap().text().unwrap();
    assert_eq!(original.lines().count(), 8);
    shell.update(cx, |shell, cx| {
        shell.append_log("READY");
        cx.notify();
    });
    sim.render(cx);
    sim.click(cx, "launch-log.copy");
    let updated = cx.read_from_clipboard().unwrap().text().unwrap();
    assert_eq!(updated, format!("{original}\nREADY"));
}

#[gpui::test]
fn advanced_settings_only_clears_gameid_cache_after_confirmation(cx: &mut TestAppContext) {
    use std::time::{Duration, Instant};

    use crosshook_core::metadata::UmuGameIdCacheRow;
    use crosshook_ui::input::gamepad::GamepadIntent;
    use crosshook_ui::testing::{fixture_session, fixture_shell_host, open_at};
    use crosshook_view_model::settings::SettingsSection;
    use crosshook_widgets::focus::Dir;
    use gpui::VisualTestContext;

    const CLEAR: &str = "settings.advanced.umu-clear";
    let fixture = fixture_app().unwrap();
    let cache = &fixture.app().stores().metadata;
    let seed_cache = || {
        cache
            .put_umu_gameid_cache_entry(
                &UmuGameIdCacheRow::found(
                    "steam",
                    "10",
                    "umu-10",
                    None,
                    "2026-01-01T00:00:00Z",
                    None,
                )
                .unwrap(),
            )
            .unwrap();
    };
    seed_cache();

    let session = fixture_session(&fixture);
    let host = fixture_shell_host(&session, None);
    let (sim, shell) = open_at(cx, (1440., 1000.), |window, cx| {
        cx.new(|cx| NativeShell::new(host, window, cx))
    })
    .unwrap();
    shell.update_in(
        &mut VisualTestContext::from_window(sim.window(), cx),
        |shell, window, cx| {
            shell.navigate_to_settings_section(SettingsSection::Advanced, window, cx);
        },
    );
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        sim.render(cx);
        if sim
            .try_find(cx, CLEAR)
            .is_some_and(|button| button.focused().is_some())
        {
            break;
        }
        assert!(Instant::now() < deadline, "cache status never loaded");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(sim.find(cx, CLEAR).label(), Some("Clear GAMEID cache"));
    assert_eq!(
        sim.find(cx, "settings.advanced.background").label(),
        Some("Background protection: Not applicable")
    );

    // The destructive dialog starts on Cancel and Escape leaves the cache intact.
    sim.click(cx, CLEAR);
    let cancel = focused(sim, cx);
    assert_eq!(sim.find(cx, cancel).label(), Some("Cancel"));
    sim.tap_key(cx, "escape");
    assert_eq!(cache.umu_gameid_cache_counts().unwrap().hits, 1);

    sim.click(cx, CLEAR);
    cx.executor()
        .advance_clock(crosshook_widgets::overlay::CONFIRM_ARM_DELAY);
    sim.render(cx);
    cx.update_window(sim.window(), |_, window, _| window.activate_window())
        .unwrap();
    sim.render(cx);
    let gamepad = |cx: &mut TestAppContext, intent| {
        cx.update_window(sim.window(), |_, window, cx| {
            NativeShell::handle_gamepad(intent, window, cx);
        })
        .unwrap();
        sim.render(cx);
    };
    gamepad(cx, GamepadIntent::Move(Dir::Right));
    let confirm = focused(sim, cx);
    assert_eq!(sim.find(cx, confirm.clone()).label(), Some("Clear cache"));
    gamepad(cx, GamepadIntent::Confirm);
    assert!(
        sim.try_find(cx, confirm).is_none(),
        "confirm did not dismiss the modal"
    );
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        sim.render(cx);
        if cache.umu_gameid_cache_counts().unwrap().hits == 0
            && sim.find(cx, CLEAR).focused().is_none()
        {
            break;
        }
        assert!(Instant::now() < deadline, "confirmed clear did not finish");
        std::thread::sleep(Duration::from_millis(5));
    }

    // A lookup can add rows while the retained Settings screen is hidden.
    // Returning to the same Advanced section must enable clearing again.
    sim.click(cx, "nav.library");
    seed_cache();
    cx.dispatch_action(sim.window(), crosshook_ui::shell::actions::OpenSettings);
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        sim.render(cx);
        if sim.find(cx, CLEAR).focused().is_some() {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "returning to Advanced left the cache disabled"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

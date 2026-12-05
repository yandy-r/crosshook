//! Live lists (YAN-3041): the Proton Manager provider and install-root
//! selects over the fetched catalogs, the protontricks detection line,
//! and the recent-files list with Refresh (Classic
//! `ProtonManagerDefaultsSection`, `PrefixDependenciesSection`,
//! `RecentFilesSection`).

use crosshook_view_model::settings::live_lists::{
    LiveData, ToolDetection, PROVIDER_UNAVAILABLE_NOTE, ROOT_UNAVAILABLE_NOTE,
};
use crosshook_view_model::settings::{
    PageEffect, RecentFiles, SettingsPatch, SettingsSection, SettingsSnapshot,
};
use gpui::{TestAppContext, VisualTestContext};
use gpui_kit::test::TestWindowExt;

use super::tests::press;
use super::tests_sections::{drawn, open_page, open_page_with, patches, pick_select};

fn painted(cx: &mut VisualTestContext, text: &str) -> bool {
    cx.update(TestWindowExt::render_frame);
    // Debug selectors are `'static`; leaking one string per assertion is fine in a test.
    let selector: &'static str = Box::leak(text.to_owned().into_boxed_str());
    cx.debug_bounds(selector).is_some()
}

#[gpui::test]
fn the_provider_select_lists_the_live_catalog_and_saves_the_pick(cx: &mut TestAppContext) {
    let (view, cx, log) = open_page(cx, SettingsSection::ProtonDefaults);
    // Saved "ge-proton" is selected; Down picks the next provider.
    pick_select(&view, cx, "settings.proton.provider");
    assert_eq!(
        patches(&log, SettingsSection::ProtonDefaults),
        [SettingsPatch {
            proton_provider: Some("proton-cachyos".into()),
            ..Default::default()
        }]
    );
}

#[gpui::test]
fn the_install_root_select_saves_a_writable_root(cx: &mut TestAppContext) {
    let (view, cx, log) = open_page(cx, SettingsSection::ProtonDefaults);
    // Auto is selected; Down moves to the only writable root.
    pick_select(&view, cx, "settings.proton.install-root");
    assert_eq!(
        patches(&log, SettingsSection::ProtonDefaults),
        [SettingsPatch {
            proton_install_root: Some("/home/u/.steam/root/compatibilitytools.d".into()),
            ..Default::default()
        }]
    );
}

#[gpui::test]
fn failed_lists_fall_back_to_the_saved_values_and_disable_the_selects(cx: &mut TestAppContext) {
    let (view, cx, log, _) = open_page_with(cx, SettingsSection::ProtonDefaults, |log| {
        log.snapshot = SettingsSnapshot {
            proton_provider: "ge-proton".into(),
            proton_install_root: "/mnt/tools".into(),
            ..Default::default()
        };
        log.live = Some(LiveData::default());
    });
    assert!(painted(cx, PROVIDER_UNAVAILABLE_NOTE));
    assert!(painted(cx, ROOT_UNAVAILABLE_NOTE));
    // Disabled selects are not focusable (Classic's `disabled`), so
    // nothing can be picked or saved.
    assert!(!drawn(&view, cx, "settings.proton.provider"));
    assert!(!drawn(&view, cx, "settings.proton.install-root"));
    assert!(patches(&log, SettingsSection::ProtonDefaults).is_empty());
}

#[gpui::test]
fn the_detection_line_names_the_found_binary_and_its_source(cx: &mut TestAppContext) {
    let (_view, cx, _log) = open_page(cx, SettingsSection::PrefixDeps);
    cx.update(TestWindowExt::render_frame);
    let line = cx.update(|window, _| window.find("settings.prefix-deps.detection"));
    assert_eq!(
        line.label(),
        Some("Binary found: protontricks (source: path)")
    );
}

#[gpui::test]
fn the_detection_line_reports_a_missing_binary(cx: &mut TestAppContext) {
    let (_view, cx, _log, _) = open_page_with(cx, SettingsSection::PrefixDeps, |log| {
        log.live = Some(LiveData {
            protontricks: Some(ToolDetection::NotFound),
            ..LiveData::default()
        });
    });
    cx.update(TestWindowExt::render_frame);
    let line = cx.update(|window, _| window.find("settings.prefix-deps.detection"));
    assert_eq!(
        line.label(),
        Some("No winetricks or protontricks binary found")
    );
}

#[gpui::test]
fn a_failed_detection_draws_no_line(cx: &mut TestAppContext) {
    let (_view, cx, _log, _) = open_page_with(cx, SettingsSection::PrefixDeps, |log| {
        log.live = Some(LiveData::default());
    });
    assert!(!painted(cx, "No winetricks or protontricks binary found"));
    assert!(!painted(cx, "Binary found: protontricks (source: path)"));
}

#[gpui::test]
fn recent_lists_show_meta_paths_and_empty_help_and_refresh_reloads(cx: &mut TestAppContext) {
    let long = format!("/games/{}/game.exe", "x".repeat(120));
    let (view, cx, log, _) = open_page_with(cx, SettingsSection::Appearance, |log| {
        log.snapshot = SettingsSnapshot {
            recent_files_limit: 1,
            recent_files: RecentFiles {
                game_paths: vec![long.clone(), "/games/b.exe".into()],
                trainer_paths: vec!["/trainers/t.exe".into()],
                dll_paths: Vec::new(),
            },
            ..Default::default()
        };
    });
    assert!(painted(cx, "Recent paths showing 1 of 2"));
    assert!(painted(cx, "Recent paths (1)"));
    assert!(painted(cx, "No entries yet"));
    assert!(painted(
        cx,
        &crosshook_view_model::settings::live_lists::truncate_path(&long)
    ));
    assert!(!painted(cx, "/games/b.exe"), "hidden past the limit");
    let item = cx.update(|window, _| window.find("settings.recent.Games.0"));
    assert_eq!(
        item.label(),
        Some(long.as_str()),
        "full path stays readable"
    );
    assert!(painted(cx, "/trainers/t.exe"));
    assert!(painted(
        cx,
        "CrossHook will remember recently used dlls here once they are saved or loaded."
    ));

    // Refresh reloads only the recent lists (and the live lists).
    log.borrow_mut().snapshot.recent_files.dll_paths = vec!["/dlls/x.dll".into()];
    log.borrow_mut().effects.clear();
    press(&view, cx, "settings.appearance.refresh-recent");
    assert_eq!(
        log.borrow().effects,
        [
            PageEffect::LoadRecentFiles,
            PageEffect::LoadLiveData { seq: 2 }
        ]
    );
    assert!(painted(cx, "/dlls/x.dll"));
}

#[gpui::test]
fn entering_the_proton_section_refetches_the_live_lists(cx: &mut TestAppContext) {
    let (view, cx, log) = open_page(cx, SettingsSection::General);
    log.borrow_mut().effects.clear();
    press(
        &view,
        cx,
        super::nav_focus_id(SettingsSection::ProtonDefaults),
    );
    assert!(log
        .borrow()
        .effects
        .iter()
        .any(|e| matches!(e, PageEffect::LoadLiveData { .. })));
}

#[gpui::test]
fn a_saved_provider_missing_from_the_catalog_shows_auto(cx: &mut TestAppContext) {
    let (_view, cx, _log, _) = open_page_with(cx, SettingsSection::ProtonDefaults, |log| {
        log.snapshot = SettingsSnapshot {
            proton_provider: "retired-provider".into(),
            ..Default::default()
        };
    });
    cx.update(TestWindowExt::render_frame);
    let select = cx.update(|window, _| window.find("settings.proton.provider"));
    assert_eq!(select.value(), Some("Auto (first available)"));
}

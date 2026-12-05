//! The startup auto-load end to end (YAN-3103): the settings name the last-used profile, the
//! real startup report resolves it, and the production Library selects it. A last-used profile
//! the store no longer holds selects nothing: the report already leaves it out
//! (`resolve_auto_load_profile`); the Library's own guard for a profile deleted after the report
//! was read is covered by `screens::library::tests::auto_load`.

use super::rig::{open, open_fixture, Options, Rig, DEFAULT, PROFILES};
use crosshook_ui::testing::FixtureApp;
use crosshook_view_model::library::LibraryIntent;
use gpui::TestAppContext;

const NO_FIRST_RUN: Options = Options {
    no_first_run: true,
    ..DEFAULT
};

/// Turns on "auto-load last profile" with `last_used` as the last-used profile.
fn auto_load(last_used: &'static str) -> impl FnOnce(&FixtureApp) {
    move |fixture| {
        let settings = &fixture.app().stores().settings;
        let mut data = settings.load().unwrap();
        data.auto_load_last_profile = true;
        data.last_used_profile = last_used.to_owned();
        settings.save(&data).unwrap();
    }
}

#[gpui::test]
fn the_last_used_profile_is_selected_on_start(cx: &mut TestAppContext) {
    let rig = open(cx, NO_FIRST_RUN, auto_load(PROFILES[1]));
    rig.settle(cx, "the profile is selected", |rig, cx| {
        rig.selected(cx).as_deref() == Some(PROFILES[1])
    });
    rig.idle(cx);
    assert_eq!(rig.selected(cx).as_deref(), Some(PROFILES[1]));
}

#[gpui::test]
fn a_deleted_last_used_profile_selects_nothing(cx: &mut TestAppContext) {
    let rig = open(cx, NO_FIRST_RUN, auto_load("deleted-game"));
    rig.settle(cx, "the library loads", Rig::library_loaded);
    rig.idle(cx);
    assert_eq!(rig.selected(cx), None);
    assert_eq!(rig.visible(cx), PROFILES);
}

#[gpui::test]
fn the_next_start_auto_loads_the_last_profile_selected_in_native(cx: &mut TestAppContext) {
    let rig = open(cx, NO_FIRST_RUN, auto_load(""));
    rig.settle(cx, "the library loads", Rig::library_loaded);
    let library = rig
        .shell
        .read_with(cx, |shell, _| shell.library().unwrap().clone());
    library.update(cx, |screen, cx| {
        for name in PROFILES {
            screen.send(LibraryIntent::Select(Some(name.to_owned())), cx);
        }
    });
    rig.settle(cx, "the last pick is saved", |rig, _| {
        rig.fixture
            .app()
            .stores()
            .settings
            .load()
            .unwrap()
            .last_used_profile
            == PROFILES[1]
    });
    rig.idle(cx);

    let next = open_fixture(cx, NO_FIRST_RUN, rig.fixture.reopen_settings().unwrap());
    next.settle(cx, "the native pick is auto-loaded", |next, cx| {
        next.selected(cx).as_deref() == Some(PROFILES[1])
    });
}

#[gpui::test]
fn selection_works_even_when_settings_cannot_be_written(cx: &mut TestAppContext) {
    let rig = open(cx, NO_FIRST_RUN, |_| {});
    rig.settle(cx, "the library loads", Rig::library_loaded);
    let path = rig.fixture.app().stores().settings.settings_path();
    std::fs::remove_file(&path).unwrap();
    // A dangling settings symlink reads as missing, but SettingsStore refuses to replace it.
    std::os::unix::fs::symlink(path.with_file_name("missing-settings.toml"), &path).unwrap();
    let library = rig
        .shell
        .read_with(cx, |shell, _| shell.library().unwrap().clone());
    library.update(cx, |screen, cx| {
        screen.send(LibraryIntent::Select(Some(PROFILES[1].to_owned())), cx);
    });
    rig.idle(cx);
    assert_eq!(rig.selected(cx).as_deref(), Some(PROFILES[1]));
}

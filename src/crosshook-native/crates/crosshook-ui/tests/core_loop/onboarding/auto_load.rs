//! The startup auto-load end to end (YAN-3103): the settings name the last-used profile, the
//! real startup report resolves it, and the production Library selects it. A last-used profile
//! the store no longer holds selects nothing: the report already leaves it out
//! (`resolve_auto_load_profile`); the Library's own guard for a profile deleted after the report
//! was read is covered by `screens::library::tests::auto_load`.

use super::rig::{open, Options, Rig, DEFAULT, PROFILES};
use crosshook_ui::testing::FixtureApp;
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

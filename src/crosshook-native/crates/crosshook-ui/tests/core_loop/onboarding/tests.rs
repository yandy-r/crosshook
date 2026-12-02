//! Entry points: first run, Library Add game through a real save, and Settings > General.

use super::rig::{no_profiles, open, Options, Rig, DEFAULT, PROFILES};
use crosshook_ui::shell::Route;
use gpui::TestAppContext;

#[gpui::test]
fn a_fresh_install_opens_the_wizard_once_and_skip_is_final(cx: &mut TestAppContext) {
    let rig = open(cx, DEFAULT, no_profiles);
    rig.settle(cx, "the wizard opens", Rig::wizard_open);
    assert_eq!(rig.depth(cx), 1, "one modal");
    assert!(!rig.completed(), "opening does not dismiss onboarding");
    // Escape on the first stage with nothing typed skips setup; wait for the editor to have
    // drawn its form (the modal lands on its first field) so the draft counts as untouched.
    rig.form_drawn(cx);
    rig.sim.tap_key(cx, "escape");
    rig.settle(cx, "skip closes the wizard", |rig, cx| !rig.wizard_open(cx));
    assert!(rig.completed(), "Skip wrote onboarding_completed");
    assert!(rig.profiles().is_empty(), "nothing was saved");
    rig.idle(cx);
    assert!(!rig.wizard_open(cx), "nothing re-opens it");
    assert_eq!((rig.reads.get(), rig.answered.get()), (1, 1), "read once");
}

#[gpui::test]
fn existing_profiles_or_a_finished_setup_keep_the_wizard_closed(cx: &mut TestAppContext) {
    // The fixture ships two profiles.
    let rig = open(cx, DEFAULT, |_| {});
    rig.settle(cx, "the answer arrives", |rig, cx| {
        rig.answered.get() == 1 && rig.library_loaded(cx)
    });
    rig.idle(cx);
    assert!(!rig.wizard_open(cx));
    assert_eq!(rig.depth(cx), 0);
    drop(rig);

    let rig = open(cx, DEFAULT, |fixture| {
        no_profiles(fixture);
        let settings = &fixture.app().stores().settings;
        let mut data = settings.load().unwrap();
        data.onboarding_completed = true;
        settings.save(&data).unwrap();
    });
    rig.settle(cx, "the answer arrives", |rig, cx| {
        rig.answered.get() == 1 && rig.library_loaded(cx)
    });
    rig.idle(cx);
    assert!(!rig.wizard_open(cx), "a dismissed onboarding stays closed");
    assert_eq!((rig.reads.get(), rig.answered.get()), (1, 1));
}

#[gpui::test]
fn library_add_game_creates_a_profile_and_selects_it(cx: &mut TestAppContext) {
    let rig = open(
        cx,
        Options {
            no_first_run: true,
            // Tall enough to draw every field of a stage without scrolling the modal.
            viewport: (1280., 2400.),
            ..DEFAULT
        },
        |_| {},
    );
    rig.settle(cx, "the library loads", Rig::library_loaded);
    assert_eq!(rig.visible(cx), PROFILES);
    assert!(!rig.wizard_open(cx));

    // Skip leaves the Library as it was.
    rig.sim.click(cx, "library.add-game");
    rig.settle(cx, "the wizard opens", Rig::wizard_open);
    rig.form_drawn(cx);
    rig.sim.tap_key(cx, "escape");
    rig.settle(cx, "skip closes the wizard", |rig, cx| !rig.wizard_open(cx));
    rig.idle(cx);
    assert_eq!(rig.selected(cx), None, "a skip selects nothing");
    assert_eq!(rig.profiles(), PROFILES);

    // A saved profile lands in the Library, selected.
    rig.sim.click(cx, "library.add-game");
    rig.settle(cx, "the wizard opens again", Rig::wizard_open);
    rig.create_profile(cx, "Added Game");
    assert!(rig.profiles().contains(&"Added Game".to_owned()));
    assert!(rig.completed(), "a saved profile dismisses onboarding too");
    rig.settle(cx, "the Library shows and selects it", |rig, cx| {
        rig.visible(cx).contains(&"Added Game".to_owned())
            && rig.selected(cx).as_deref() == Some("Added Game")
    });
}

#[gpui::test]
fn settings_general_runs_the_setup_wizard_and_lands_on_the_library(cx: &mut TestAppContext) {
    let rig = open(
        cx,
        Options {
            no_first_run: true,
            // Tall enough to draw the whole General section.
            viewport: (1280., 2400.),
            ..DEFAULT
        },
        |_| {},
    );
    rig.settle(cx, "the library loads", Rig::library_loaded);
    rig.sim.click(cx, "nav.settings");
    rig.settle(cx, "the General section shows its button", |rig, cx| {
        rig.sim
            .try_find(cx, "settings.general.setup-wizard")
            .is_some()
    });
    assert_eq!(
        rig.sim.find(cx, "settings.general.setup-wizard").label(),
        Some("Run setup wizard")
    );
    rig.sim.click(cx, "settings.general.setup-wizard");
    rig.settle(cx, "the wizard opens", Rig::wizard_open);
    assert_eq!(rig.depth(cx), 1);
    assert_eq!(rig.route(cx), Route::Settings, "it opens over Settings");

    // A saved profile takes the user to the Library, selected.
    rig.create_profile(cx, "From Settings");
    rig.settle(cx, "the Library shows and selects it", |rig, cx| {
        rig.route(cx) == Route::Library && rig.selected(cx).as_deref() == Some("From Settings")
    });
    assert!(rig.visible(cx).contains(&"From Settings".to_owned()));
}

#[gpui::test]
fn the_empty_library_offers_add_game(cx: &mut TestAppContext) {
    let rig = open(
        cx,
        Options {
            no_first_run: true,
            ..DEFAULT
        },
        no_profiles,
    );
    rig.settle(cx, "the empty library shows", |rig, cx| {
        rig.library_loaded(cx) && rig.sim.try_find(cx, "library.empty.add-game").is_some()
    });
    assert_eq!(rig.depth(cx), 0, "Add game does not open by itself");
    rig.sim.click(cx, "library.empty.add-game");
    rig.settle(cx, "the wizard opens", Rig::wizard_open);
    assert!(!rig.completed(), "opening the wizard changes nothing");
}

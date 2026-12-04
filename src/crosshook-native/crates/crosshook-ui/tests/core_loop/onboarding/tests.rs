//! Entry points: first run, Library Add game through a real save, Settings > General and the
//! command palette.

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

/// The command palette's "Run setup wizard" (YAN-2815) opens the same wizard in create mode; run
/// again over the open wizard, it says setup is already running instead of opening a second one.
#[gpui::test]
fn the_palette_runs_the_setup_wizard_and_says_when_it_is_already_running(cx: &mut TestAppContext) {
    let rig = open(
        cx,
        Options {
            no_first_run: true,
            ..DEFAULT
        },
        |_| {},
    );
    rig.settle(cx, "the library loads", Rig::library_loaded);
    rig.sim.click(cx, "nav.health");
    rig.settle(cx, "Health shows", |rig, cx| rig.route(cx) == Route::Health);

    let run_from_palette = |cx: &mut TestAppContext| {
        rig.sim.tap_key(cx, "ctrl-k");
        rig.settle(cx, "the palette lists the command", |rig, cx| {
            rig.widget(cx, "Run setup wizard").is_some()
        });
        rig.sim.type_text(cx, "setup wizard");
        rig.idle(cx);
        rig.sim.tap_key(cx, "enter");
    };
    run_from_palette(cx);
    rig.settle(cx, "the wizard opens", Rig::wizard_open);
    rig.form_drawn(cx);
    assert!(rig.wizard_drawn(cx), "the wizard is the modal on screen");
    assert_eq!(rig.depth(cx), 1, "the palette closed; only the wizard");
    assert_eq!(
        rig.route(cx),
        Route::Health,
        "it opens over the current page"
    );
    assert!(!rig.completed(), "opening the wizard changes nothing");

    run_from_palette(cx);
    rig.settle(cx, "the already-running toast shows", |rig, cx| {
        rig.toast_shown(cx)
    });
    assert_eq!(
        rig.announced(cx).as_deref(),
        Some(crosshook_ui::shell::SETUP_ALREADY_RUNNING)
    );
    assert!(rig.wizard_open(cx), "the wizard stays open");
    assert_eq!(rig.depth(cx), 1, "no second wizard, and the palette closed");
}

/// Over another dialog the palette's "Run setup wizard" waits like navigation does (a saved wizard
/// lands on the Library): the dialog stays on top and no wizard opens under or over it.
#[gpui::test]
fn the_palette_does_not_open_the_setup_wizard_over_another_dialog(cx: &mut TestAppContext) {
    let rig = open(
        cx,
        Options {
            no_first_run: true,
            ..DEFAULT
        },
        |_| {},
    );
    rig.settle(cx, "the library loads", Rig::library_loaded);
    let closed = rig.show_notice(cx, "Crash notice");
    rig.idle(cx);
    assert_eq!(rig.depth(cx), 1, "the notice is open");

    rig.sim.tap_key(cx, "ctrl-k");
    rig.settle(cx, "the palette lists the command", |rig, cx| {
        rig.widget(cx, "Run setup wizard").is_some()
    });
    rig.sim.type_text(cx, "setup wizard");
    rig.idle(cx);
    rig.sim.tap_key(cx, "enter");
    rig.settle(cx, "the close-the-dialog toast shows", |rig, cx| {
        rig.toast_shown(cx)
    });
    assert_eq!(
        rig.announced(cx).as_deref(),
        Some("Close the open dialog before navigating")
    );
    rig.idle(cx);
    assert!(!rig.wizard_open(cx), "no wizard opened");
    assert!(rig.notice_drawn(cx, "Crash notice"), "the notice stays");
    assert_eq!((rig.depth(cx), closed.get()), (1, 0));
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

/// Runtime and Review link to Host Tools (YAN-2817): the link closes the wizard, shows Host Tools
/// and leaves `onboarding_completed` unchanged.
#[gpui::test]
fn the_runtime_and_review_stages_link_to_host_tools_without_finishing_setup(
    cx: &mut TestAppContext,
) {
    use crosshook_ui::screens::onboarding::OPEN_HOST_TOOLS_LABEL;
    use crosshook_view_model::profile::editor::ProfileField;

    let rig = open(
        cx,
        Options {
            no_first_run: true,
            viewport: (1280., 2400.),
            host_tools: true,
            ..DEFAULT
        },
        |_| {},
    );
    rig.settle(cx, "the library loads", Rig::library_loaded);

    // Runtime stage.
    rig.sim.click(cx, "library.add-game");
    rig.settle(cx, "the wizard opens", Rig::wizard_open);
    rig.form_drawn(cx);
    assert!(
        rig.widget(cx, OPEN_HOST_TOOLS_LABEL).is_none(),
        "not on the first stage"
    );
    rig.type_field(cx, ProfileField::ProfileName, "Handoff");
    rig.type_field(cx, ProfileField::GameName, "Handoff");
    rig.type_field(cx, ProfileField::ExecutablePath, "/games/handoff/game.exe");
    rig.click_label(cx, "Next");
    rig.settle(cx, "the runtime stage links to Host Tools", |rig, cx| {
        rig.widget(cx, OPEN_HOST_TOOLS_LABEL).is_some()
    });
    rig.click_label(cx, OPEN_HOST_TOOLS_LABEL);
    rig.settle(cx, "the wizard closes onto Host Tools", |rig, cx| {
        !rig.wizard_open(cx) && rig.route(cx) == Route::HostTools
    });
    assert_eq!(rig.depth(cx), 0);
    assert!(!rig.completed(), "onboarding is not dismissed");
    assert_eq!(rig.profiles(), PROFILES, "nothing was saved");

    // Review stage.
    rig.sim.click(cx, "nav.library");
    rig.settle(cx, "the library shows", |rig, cx| {
        rig.route(cx) == Route::Library
    });
    rig.sim.click(cx, "library.add-game");
    rig.settle(cx, "the wizard opens again", Rig::wizard_open);
    rig.form_drawn(cx);
    rig.type_field(cx, ProfileField::ProfileName, "Handoff Review");
    rig.type_field(cx, ProfileField::GameName, "Handoff Review");
    rig.type_field(cx, ProfileField::ExecutablePath, "/games/handoff/game.exe");
    for _ in 0..5 {
        if rig.widget(cx, "Save Profile").is_some() {
            break;
        }
        rig.click_label(cx, "Next");
        rig.idle(cx);
    }
    rig.settle(cx, "the review stage links to Host Tools", |rig, cx| {
        rig.widget(cx, "Save Profile").is_some() && rig.widget(cx, OPEN_HOST_TOOLS_LABEL).is_some()
    });
    rig.click_label(cx, OPEN_HOST_TOOLS_LABEL);
    rig.settle(cx, "the wizard closes onto Host Tools again", |rig, cx| {
        !rig.wizard_open(cx) && rig.route(cx) == Route::HostTools
    });
    assert!(!rig.completed(), "onboarding is still not dismissed");
    assert_eq!(rig.profiles(), PROFILES);
}

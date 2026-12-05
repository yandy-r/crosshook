//! Hero Detail in the core loop (M2-09): opening a card, Back, cycling the
//! tabs, the Trainer tab's inline edit and injection tail, and the Profiles
//! tab, over the real profile and health services.
//!
//! Classic sources: `GameDetail.tsx`, `HeroDetailHeader.tsx`,
//! `HeroDetailTabs.tsx` (`hero-detail-model.ts`), `HeroDetailTrainerTab.tsx`
//! (`useHeroTrainerAutosave.ts`, `InjectionLogTail.tsx`),
//! `HeroDetailProfilesTab.tsx`, and the Playwright "hero detail" smoke tests.

use crate::support::*;
use crosshook_ui::shell::Route as ShellRoute;
use crosshook_view_model::hero::HeroTab;
use crosshook_view_model::library::SessionKind;
use gpui::TestAppContext;

const TRAINER: &str = "/trainers/edited/trainer.exe";

#[gpui::test]
fn enter_opens_hero_detail_on_the_stored_profile_and_back_returns_to_the_grid(
    cx: &mut TestAppContext,
) {
    let h = open(cx);
    h.open_hero(cx, PROFILE);
    h.shell.read_with(cx, |shell, cx| {
        let vm = shell.hero().unwrap().read(cx).view_model();
        assert_eq!(vm.game(), Some(PROFILE));
        assert_eq!(vm.active_profile(), Some(PROFILE));
        assert_eq!(vm.tab(), Some(HeroTab::Overview));
        let profile = vm.profile().expect("the stored profile").ready().unwrap();
        assert_eq!(profile.game_name, "Bench Game 0000");
        assert_eq!(
            profile.method,
            Some(crosshook_view_model::launch::LaunchMethod::ProtonRun)
        );
        assert!(
            vm.health().and_then(|load| load.ready()).is_some(),
            "health loaded"
        );
    });
    // The shown tab has focus on entry.
    assert_eq!(h.layer_focus(cx).as_deref(), Some("hero.tab.0"));
    assert!(
        h.sim.try_find(cx, "library.grid").is_none(),
        "the grid is not drawn under Hero Detail"
    );

    // Back returns to the grid with the card still selected and focused.
    h.sim.click(cx, "hero.back");
    h.settle(cx, |_, cx| !h.hero_open(cx));
    h.settle_window(cx, |h, cx| {
        h.layer_focus(cx).as_deref() == Some("library.grid")
    });
    h.shell.read_with(cx, |shell, cx| {
        assert_eq!(library(shell, cx).selected_name(), Some(PROFILE));
    });

    // Escape on the page also leaves it.
    h.open_hero(cx, PROFILE);
    h.sim.tap_key(cx, "escape");
    h.settle(cx, |_, cx| !h.hero_open(cx));
}

#[gpui::test]
fn ctrl_pgdn_and_pgup_cycle_every_tab_with_focus_on_the_strip(cx: &mut TestAppContext) {
    let h = open(cx);
    h.open_hero(cx, PROFILE);
    let tabs = [
        HeroTab::Overview,
        HeroTab::Profiles,
        HeroTab::LaunchOptions,
        HeroTab::Trainer,
        HeroTab::History,
        HeroTab::Compatibility,
    ];
    assert_eq!(
        h.shell.read_with(cx, |shell, cx| shell
            .hero()
            .unwrap()
            .read(cx)
            .view_model()
            .visible_tabs()),
        tabs,
        "Classic shows all six tabs for every method"
    );
    for (index, tab) in tabs.iter().enumerate().skip(1) {
        h.sim.tap_key(cx, "ctrl-pagedown");
        assert_eq!(h.tab(cx), Some(*tab), "Ctrl+PgDn reaches tab {index}");
        assert_eq!(
            h.layer_focus(cx),
            Some(format!("hero.tab.{index}")),
            "focus follows the selection"
        );
    }
    // The strip wraps at both ends.
    h.sim.tap_key(cx, "ctrl-pagedown");
    assert_eq!(h.tab(cx), Some(HeroTab::Overview));
    h.sim.tap_key(cx, "ctrl-pageup");
    assert_eq!(h.tab(cx), Some(HeroTab::Compatibility));
    h.sim.tap_key(cx, "ctrl-pageup");
    assert_eq!(h.tab(cx), Some(HeroTab::History));
    // Clicking a tab selects it too.
    h.sim.click(cx, "hero.tab.1");
    assert_eq!(h.tab(cx), Some(HeroTab::Profiles));
}

#[gpui::test]
fn trainer_tab_inline_edit_autosaves_byte_identical_to_classic(cx: &mut TestAppContext) {
    let h = open(cx);
    let twin = h.twin();
    classic_trainer_save(twin.app(), PROFILE, |profile| {
        profile.trainer.path = TRAINER.to_owned();
    });

    h.open_hero(cx, PROFILE);
    h.sim.click(cx, "hero.tab.3");
    // The tab loads the stored trainer draft through the app.
    h.settle(cx, |shell, cx| {
        let hero = shell.hero().unwrap();
        let trainer = hero.read(cx).trainer();
        trainer.read(cx).draft().is_some() && !trainer.read(cx).has_unsaved()
    });
    let stored = format!(
        "{}/data/crosshook/trainers/{PROFILE}/trainer.exe",
        h.root().display()
    );
    assert_eq!(h.field(cx, "Trainer Path").value(), Some(stored.as_str()));

    h.sim.click(cx, "hero.trainer.path");
    h.replace_focused_text(cx, TRAINER);
    h.shell.read_with(cx, |shell, cx| {
        assert!(
            shell
                .hero()
                .unwrap()
                .read(cx)
                .trainer()
                .read(cx)
                .has_unsaved(),
            "the edit waits for the debounce"
        );
    });
    h.trainer_written(cx, PROFILE, TRAINER);

    assert_eq!(
        uproot(&toml(&h.dir(), PROFILE), h.root()),
        uproot(&toml(&profiles_dir(&twin), PROFILE), twin.root()),
        "the trainer edit saves the TOML byte for byte as Classic's autosave"
    );
}

#[gpui::test]
fn trainer_tail_shows_only_trainer_session_injection_rows(cx: &mut TestAppContext) {
    let h = open(cx);
    h.open_hero(cx, PROFILE);
    // A game launch from the header, then a trainer launch from the options tab.
    h.sim.click(cx, "hero.launch");
    h.settle(cx, |_, _| {
        h.fake.calls().contains(&format!("start {PROFILE} Game"))
    });
    h.sim.click(cx, "hero.tab.2");
    h.sim.click(cx, "launch.trainer");
    h.settle(cx, |_, _| {
        h.fake.calls().contains(&format!("start {PROFILE} Trainer"))
    });
    h.sim.click(cx, "hero.tab.3");

    // The game session's rows and other profiles' rows never reach the tail.
    h.fake
        .send(0, injection(SessionKind::Game, PROFILE, "game row"));
    h.fake.send(
        1,
        injection(SessionKind::Trainer, "Other Quest", "wrong profile"),
    );
    h.fake
        .send(1, injection(SessionKind::Game, PROFILE, "wrong kind"));
    h.fake
        .send(1, injection(SessionKind::Trainer, PROFILE, "trainer row"));
    h.settle(cx, |shell, cx| {
        let hero = shell.hero().unwrap();
        hero.read(cx).trainer().read(cx).tail_len() == 1
    });
    h.shell.read_with(cx, |shell, cx| {
        let trainer = shell.hero().unwrap().read(cx).trainer();
        let tab = trainer.read(cx);
        tab.log().flush();
        let text = tab.log().shown_text();
        assert!(text.contains("trainer row"), "{text}");
        assert!(
            !text.contains("game row") && !text.contains("wrong"),
            "{text}"
        );
    });
    // Game output still reaches the console, never the tail.
    h.fake.send(0, line("stdout from the game"));
    h.settle(cx, |_, cx| {
        h.console_lines(cx, "session-1") == ["stdout from the game"]
    });
    assert_eq!(
        h.shell.read_with(cx, |shell, cx| {
            shell.hero().unwrap().read(cx).trainer().read(cx).tail_len()
        }),
        1
    );
}

/// Classic: smoke.spec.ts › profiles card switch stays in Library and hero Launch registers
/// output.
#[gpui::test]
fn profiles_tab_lists_the_games_profiles_and_switches_the_active_profile(cx: &mut TestAppContext) {
    let h = open(cx);
    // A second profile of the same game, as Classic's `HeroProfileCardList` shows.
    let copy = classic_duplicate(h.app(), PROFILE);
    h.open_hero(cx, PROFILE);
    h.sim.click(cx, "hero.tab.1");
    // The Library reloads through `profiles-changed`; the tab lists its cards.
    h.settle(cx, |shell, cx| {
        library(shell, cx).same_game_profiles(PROFILE).len() == 2
    });
    assert_eq!(
        h.sim.find(cx, "hero.profile.0").label(),
        Some("bench-game-0000 - Bench Game 0000")
    );
    assert_eq!(h.sim.find(cx, "hero.profile.0").selected(), Some(true));
    assert_eq!(h.sim.find(cx, "hero.profile.1").selected(), Some(false));

    // Selecting a card switches the active profile; the summary reloads.
    h.sim.click(cx, "hero.profile.1");
    h.settle(cx, |shell, cx| {
        hero_loaded(shell, cx)
            && shell.hero().unwrap().read(cx).view_model().active_profile() == Some(copy.as_str())
            && h.app().stores().settings.load().unwrap().last_used_profile == copy
    });
    assert_eq!(h.sim.find(cx, "hero.profile.1").selected(), Some(true));
    assert_eq!(h.sim.find(cx, "hero.profile.0").selected(), Some(false));
    // The switch stays inside the Library (Classic: the Library nav tab keeps aria-current).
    assert_eq!(
        h.shell.read_with(cx, |shell, _| shell.route()),
        ShellRoute::Library,
        "switching the profile card does not leave the Library"
    );
    // The header's Launch targets the active profile and shows the Launch
    // options tab, where the flow's output is drawn (Classic: "hero Launch
    // registers output").
    h.sim.click(cx, "hero.launch");
    h.settle(cx, |_, _| {
        h.fake.calls().contains(&format!("start {copy} Game"))
    });
    assert_eq!(h.tab(cx), Some(HeroTab::LaunchOptions));
    assert_eq!(
        h.shell.read_with(cx, |shell, _| shell.route()),
        ShellRoute::Library,
        "Launch keeps the route"
    );
    // The launch registers output: the session's lines reach the console.
    h.fake.send(0, line("Proton: starting the copy"));
    h.fake.send(0, line("Hello from the copy"));
    h.settle(cx, |_, cx| {
        h.console_lines(cx, "session-1") == ["Proton: starting the copy", "Hello from the copy"]
    });
}

/// YAN-2782 (YAN-887's "Hero mounting"): the Profiles tab embeds the profile
/// editor with its actions bar for the active profile, so the core loop's
/// edit step runs in the shell. This pinned the gap until YAN-2782 landed.
#[gpui::test]
fn the_hero_profiles_tab_embeds_the_editor_and_its_autosave_matches_classic(
    cx: &mut TestAppContext,
) {
    let h = open(cx);
    let twin = h.twin();
    // Classic: the same two edits, each saved as the editor autosaves it (the
    // writer fills the launcher's display name from the game name on the
    // first save that finds it empty, so the order matters).
    classic_save(twin.app(), PROFILE, |profile| {
        profile.game.executable_path = "/games/bench/game.exe".to_owned();
        profile.runtime.working_directory = "/games/bench".to_owned();
    });
    classic_save(twin.app(), PROFILE, |profile| {
        profile.game.name = "Edited in Hero".to_owned();
    });

    // Classic's "Edit profile" opens this tab.
    h.open_hero(cx, PROFILE);
    h.sim.click(cx, "hero.edit");
    assert_eq!(h.tab(cx), Some(HeroTab::Profiles));
    // Classic: smoke.spec.ts › Edit profile opens the profiles tab inside Library hero detail,
    // whose breadcrumb reads "Library" then the game. The native header names the route
    // ("Library"); the game is the page heading the shell announces on opening (a documented
    // difference: no per-game breadcrumb segment).
    h.shell.read_with(cx, |shell, cx| {
        assert_eq!(shell.route(), ShellRoute::Library);
        assert_eq!(shell.route().info().nav_label, "Library");
        assert_eq!(
            shell.polite_announcement(cx).as_deref(),
            Some("Bench Game 0000")
        );
    });
    for id in [
        "profile-editor.section.0",
        "profile-editor.save",
        "profile-workspace.rename",
        "profile-workspace.duplicate",
        "profile-workspace.delete",
    ] {
        assert!(
            h.sim.try_find(cx, id).is_some(),
            "{id} is drawn in the Profiles tab"
        );
    }

    // The fixture profile has no executable, which blocks every save (Classic
    // `validateProfileForSave`); the editor derives the working directory.
    // Hero Detail is one scroll container; the Identity section sits below the fold.
    h.scroll_hero_page(cx);
    h.replace_field(
        cx,
        "profile-editor.game.executable_path",
        "/games/bench/game.exe",
    );
    h.profile_written(cx, PROFILE, "/games/bench/game.exe");
    h.replace_field(cx, "profile-editor.game.name", "Edited in Hero");
    h.profile_written(cx, PROFILE, "Edited in Hero");
    assert_eq!(
        uproot(&toml(&h.dir(), PROFILE), h.root()),
        uproot(&toml(&profiles_dir(&twin), PROFILE), twin.root()),
        "the Hero Detail edit saves the TOML byte for byte as Classic's editor"
    );

    // The editor follows the active profile: a second profile of the game.
    let copy = classic_duplicate(h.app(), PROFILE);
    h.settle(cx, |shell, cx| {
        library(shell, cx).same_game_profiles(PROFILE).len() == 2
    });
    h.sim.click(cx, "hero.profile.1");
    h.settle(cx, |shell, cx| {
        shell.hero().unwrap().read(cx).view_model().active_profile() == Some(copy.as_str())
    });
    // The actions bar now acts on the copy.
    h.sim.click(cx, "profile-workspace.rename");
    h.settle(cx, |shell, cx| shell.overlays().depth(cx) == 1);
    assert_eq!(h.field(cx, "New Name").value(), Some(copy.as_str()));
    h.click_widget(cx, "Cancel");
    h.settle(cx, |shell, cx| shell.overlays().depth(cx) == 0);

    let renamed = "Renamed in Hero";
    h.sim.click(cx, "profile-workspace.rename");
    h.settle(cx, |shell, cx| shell.overlays().depth(cx) == 1);
    h.replace_focused_text(cx, renamed);
    h.sim.tap_key(cx, "enter");
    h.settle(cx, |shell, cx| {
        shell.hero().unwrap().read(cx).view_model().active_profile() == Some(renamed)
    });
    assert_eq!(
        h.app().stores().settings.load().unwrap().last_used_profile,
        renamed
    );
}

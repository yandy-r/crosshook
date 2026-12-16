//! The Library core loop (M2-09): the favorite heart and the filter chips,
//! search, and rename, duplicate and delete from the card context menu, all
//! through the production shell and the real `ProfileWriter`.

use crate::support::*;
use crosshook_ui::shell::Shell;
use crosshook_view_model::hero::HeroTab;
use gpui::{App, TestAppContext};

const RENAMED: &str = "Renamed Game";

#[gpui::test]
fn the_favorite_key_saves_through_the_writer_and_the_favorites_chip_filters(
    cx: &mut TestAppContext,
) {
    let h = open(cx);
    let twin = h.twin();
    assert_eq!(h.names(cx), [PROFILE, OTHER]);
    assert_eq!(favorites(h.app()), Vec::<String>::new());

    // F on the focused card flips it at once; the save runs behind it.
    h.focus_grid(cx);
    h.select(cx, PROFILE);
    h.sim.tap_key(cx, "f");
    h.settle(cx, |_, _| favorites(h.app()) == [PROFILE]);
    h.shell.read_with(cx, |shell, cx| {
        assert!(
            library(shell, cx)
                .profile(PROFILE)
                .is_some_and(|card| card.is_favorite),
            "the card shows the saved flag"
        );
    });
    // `profile_set_favorite` leaves the same metadata row.
    set_favorite(twin.app(), PROFILE, true);
    assert_eq!(favorites(twin.app()), favorites(h.app()));

    // The inspector rail's button reflects it.
    assert_eq!(
        h.sim.find(cx, "library.inspector.favorite").label(),
        Some("Remove favorite")
    );

    // The Favorites chip shows favorites only and is toggled; All restores.
    h.sim.click(cx, "library.filter.favorites");
    assert_eq!(h.names(cx), [PROFILE]);
    assert_eq!(
        h.sim.find(cx, "library.filter.favorites").checked(),
        Some(true),
        "aria-toggled"
    );
    h.sim.click(cx, "library.filter.all");
    assert_eq!(h.names(cx), [PROFILE, OTHER]);
    assert_eq!(h.sim.find(cx, "library.filter.all").checked(), Some(true));

    // Unfavorite from the inspector rail: the same flag, cleared.
    h.sim.click(cx, "library.inspector.favorite");
    h.settle(cx, |_, _| favorites(h.app()).is_empty());
    h.sim.click(cx, "library.filter.favorites");
    assert!(h.names(cx).is_empty(), "no favorites left to show");
    h.sim.click(cx, "library.filter.all");
    assert_eq!(h.names(cx), [PROFILE, OTHER]);
}

#[gpui::test]
fn search_filters_in_memory_on_every_keystroke(cx: &mut TestAppContext) {
    let h = open(cx);
    h.sim.click(cx, "library.search");
    h.replace_focused_text(cx, "0001");
    assert_eq!(h.names(cx), [OTHER]);
    // Trim and lowercase, on the profile name or the game name.
    h.replace_focused_text(cx, "  bench game");
    assert_eq!(h.names(cx), [PROFILE, OTHER]);
    h.replace_focused_text(cx, "zzz");
    assert!(h.names(cx).is_empty(), "the no-matches state");
    h.replace_focused_text(cx, "");
    assert_eq!(h.names(cx), [PROFILE, OTHER]);

    // Recent and Name are chips; the sort chips are toggled.
    h.sim.click(cx, "library.sort.name");
    assert_eq!(h.sim.find(cx, "library.sort.name").checked(), Some(true));
    assert_eq!(h.sim.find(cx, "library.sort.recent").checked(), Some(false));
    assert_eq!(h.names(cx), [PROFILE, OTHER]);
}

#[gpui::test]
fn context_menu_rename_matches_classic_and_refreshes_the_library(cx: &mut TestAppContext) {
    let h = open(cx);
    let twin = h.twin();
    // Classic: a favorite profile renamed through `profile_rename`.
    set_favorite(twin.app(), PROFILE, true);
    set_favorite(h.app(), PROFILE, true);
    classic_rename(twin.app(), PROFILE, RENAMED);

    h.context_menu(cx, PROFILE, "Rename");
    h.settle(cx, |shell, cx| shell.overlays().depth(cx) == 1);
    // The dialog focuses its name field, which holds the profile's name.
    assert_eq!(
        h.overlay_widgets(cx, "Rename").len(),
        1,
        "the confirm button"
    );
    let field = h.field(cx, "New Name");
    assert_eq!(field.value(), Some(PROFILE));
    assert!(field.focused().unwrap(), "the name field has focus");

    h.replace_focused_text(cx, RENAMED);
    h.sim.tap_key(cx, "enter");
    h.settle(cx, |shell, cx| shell.overlays().depth(cx) == 0);
    // The grid follows the write through `profiles-changed`, while the Undo
    // toast comes from the rename reply: wait for both without advancing the
    // toast's dismiss clock.
    h.settle_window(cx, |h, cx| {
        h.names(cx) == [RENAMED, OTHER] && h.labelled(cx, "Undo")
    });
    assert_eq!(
        listing(&h.dir()),
        ["Renamed Game.toml", "bench-game-0001.toml"]
    );
    assert_eq!(listing(&h.dir()), listing(&profiles_dir(&twin)));
    assert_eq!(
        uproot(&toml(&h.dir(), RENAMED), h.root()),
        uproot(&toml(&profiles_dir(&twin), RENAMED), twin.root()),
        "the renamed TOML equals Classic's"
    );
    // Favorites follow the rename.
    assert_eq!(favorites(h.app()), [RENAMED]);
    assert_eq!(favorites(twin.app()), favorites(h.app()));
    // The rename toast offers Undo; focus is back on the grid.
    assert!(h.labelled(cx, "Undo"), "the rename toast has Undo");
    h.settle_window(cx, |h, cx| {
        h.layer_focus(cx).as_deref() == Some("library.grid")
    });

    // Undo restores the original name.
    h.click_widget(cx, "Undo");
    h.settle(cx, |shell, cx| visible_names(shell, cx) == [PROFILE, OTHER]);
    assert_eq!(favorites(h.app()), [PROFILE]);
    assert!(!h.dir().join("Renamed Game.toml").exists());
}

#[gpui::test]
fn context_menu_duplicate_and_delete_match_classic(cx: &mut TestAppContext) {
    let h = open(cx);
    let twin = h.twin();
    let copy = classic_duplicate(twin.app(), PROFILE);
    assert_eq!(copy, "bench-game-0000 (Copy)");

    h.context_menu(cx, PROFILE, "Duplicate");
    // The grid follows `profiles-changed`, while the toast comes from the
    // duplicate reply: wait for both without advancing the toast's dismiss clock.
    h.settle_window(cx, |h, cx| h.names(cx).contains(&copy) && h.toast_shown(cx));
    let mut native = h.names(cx);
    native.sort();
    let mut classic = vec![PROFILE.to_owned(), OTHER.to_owned(), copy.clone()];
    classic.sort();
    assert_eq!(native, classic);
    assert_eq!(listing(&h.dir()), listing(&profiles_dir(&twin)));
    assert_eq!(
        uproot(&toml(&h.dir(), &copy), h.root()),
        uproot(&toml(&profiles_dir(&twin), &copy), twin.root()),
        "the copy equals Classic's byte for byte"
    );
    assert!(h.toast_shown(cx), "the duplicate toast");

    // Delete asks first: Cancel keeps the copy.
    h.context_menu(cx, &copy, "Delete");
    h.settle(cx, |shell, cx| shell.overlays().depth(cx) == 1);
    assert!(
        !h.overlay_widgets(cx, "Cancel").is_empty(),
        "the confirm dialog"
    );
    h.click_widget(cx, "Cancel");
    h.settle(cx, |shell, cx| shell.overlays().depth(cx) == 0);
    assert!(h.dir().join(format!("{copy}.toml")).exists());

    // Delete: the destructive confirm arms after a short delay.
    h.context_menu(cx, &copy, "Delete");
    h.settle(cx, |shell, cx| shell.overlays().depth(cx) == 1);
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    h.sim.tap_key(cx, "tab");
    h.sim.tap_key(cx, "enter");
    h.settle(cx, |shell, cx| {
        shell.overlays().depth(cx) == 0 && visible_names(shell, cx) == [PROFILE, OTHER]
    });
    assert!(!h.dir().join(format!("{copy}.toml")).exists());

    // Classic deletes the same file and leaves the same directory.
    classic_delete(twin.app(), &copy);
    assert_eq!(listing(&h.dir()), listing(&profiles_dir(&twin)));
}

#[gpui::test]
fn deleting_the_last_selected_profile_clears_the_startup_setting(cx: &mut TestAppContext) {
    let h = open(cx);
    classic_delete(h.app(), OTHER);
    h.settle(cx, |shell, cx| visible_names(shell, cx) == [PROFILE]);

    h.context_menu(cx, PROFILE, "Delete");
    let settings = &h.app().stores().settings;
    h.settle(cx, |shell, cx| {
        shell.overlays().depth(cx) == 1 && settings.load().unwrap().last_used_profile == PROFILE
    });
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    h.sim.tap_key(cx, "tab");
    h.sim.tap_key(cx, "enter");
    h.settle(cx, |shell, cx| visible_names(shell, cx).is_empty());
    assert!(settings.load().unwrap().last_used_profile.is_empty());
}

/// YAN-2791 (decided in #865): the card's Launch button and context menu
/// select the profile and open Hero Detail on the Launch options tab;
/// nothing starts until Launch Game is pressed.
#[gpui::test]
fn the_card_menu_launch_opens_the_launch_options_tab_without_starting(cx: &mut TestAppContext) {
    let h = open(cx);
    h.focus_grid(cx);
    h.select(cx, PROFILE);
    h.sim.tap_key(cx, "shift-f10");
    h.click_widget(cx, "Launch");
    h.settle(cx, |shell, cx| {
        shell
            .hero()
            .is_some_and(|hero| hero.read(cx).view_model().game() == Some(PROFILE))
            && h_tab(shell, cx) == Some(HeroTab::LaunchOptions)
    });
    h.settle(cx, hero_loaded);
    // The tab loads its launch target; nothing is validated or started.
    assert!(
        !h.fake
            .calls()
            .iter()
            .any(|call| { call.starts_with("validate ") || call.starts_with("start ") }),
        "nothing starts until Launch Game is pressed: {:?}",
        h.fake.calls()
    );
    assert!(
        h.fake
            .calls()
            .iter()
            .any(|call| call.starts_with("target ")),
        "the tab loaded its launch target: {:?}",
        h.fake.calls()
    );
    // The tab's Launch Game button starts it, as on any other entry.
    h.sim.click(cx, "launch.game");
    h.settle(cx, |_, _| {
        starts_with(&h.fake.calls(), &format!("start {PROFILE}"))
    });
}

fn h_tab(shell: &Shell, cx: &App) -> Option<HeroTab> {
    shell.hero().unwrap().read(cx).view_model().tab()
}

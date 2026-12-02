//! The page's tabs and their history: the three tabs in order, a selection as
//! a history push, capture on departure and restore on Back/Forward across
//! routes, the Update tab mounting once, and restore never pushing.

use super::tests_support::*;
use crosshook_view_model::install::InstallTab;
use crosshook_widgets::focus::FocusId;
use gpui::TestAppContext;

use crate::shell::Route;

#[gpui::test]
fn the_page_opens_on_install_with_three_tabs_in_order(cx: &mut TestAppContext) {
    let o = open(
        cx,
        InstallFake::default(),
        UpdateFake::default(),
        ReviewFake::default(),
    );
    assert_eq!(o.tab(), InstallTab::Install);
    assert_eq!(
        InstallTab::ALL.map(InstallTab::label),
        ["Install", "Update", "Run executable"]
    );
    // The default tab's first field is drawn; the Update flow has not mounted.
    let drawn = o.shell.update_in(o.cx, |shell, window, cx| {
        shell.focus_control(&FocusId::from("install.game.profile_name"), window, cx)
    });
    assert!(drawn, "the Install tab's profile name is drawn");
    assert!(!o.update.calls().iter().any(|call| call == "list"));
}

#[gpui::test]
fn a_tab_selection_is_a_history_push_and_back_returns_to_the_previous_tab(cx: &mut TestAppContext) {
    let update = UpdateFake::default();
    update.0.borrow_mut().list = vec!["alpha".to_owned()];
    let mut o = open(
        cx,
        InstallFake::default(),
        update.clone(),
        ReviewFake::default(),
    );
    let entries_before = o
        .shell
        .read_with(o.cx, |shell, _| shell.history().back_len());

    o.select_tab(InstallTab::Update);
    assert_eq!(o.tab(), InstallTab::Update);
    assert_eq!(
        o.shell
            .read_with(o.cx, |shell, _| shell.history().back_len()),
        entries_before + 1,
        "a tab selection pushes one entry"
    );
    assert_eq!(
        o.update.calls(),
        ["list", "proton"],
        "the Update tab mounts its profile list and Proton discovery once"
    );

    // Re-selecting the shown tab is the same location: no entry.
    let back_len = o
        .shell
        .read_with(o.cx, |shell, _| shell.history().back_len());
    o.select_tab(InstallTab::Update);
    assert_eq!(o.tab(), InstallTab::Update);
    assert_eq!(
        o.shell
            .read_with(o.cx, |shell, _| shell.history().back_len()),
        back_len
    );

    o.select_tab(InstallTab::RunExecutable);
    assert_eq!(o.tab(), InstallTab::RunExecutable);
    assert_eq!(
        o.shell
            .read_with(o.cx, |shell, _| shell.history().back_len()),
        back_len + 1
    );
    update.0.borrow_mut().list.push("installed-game".to_owned());

    // Back and Forward by keyboard move between the tabs. Each return to
    // Update refreshes its retained list without another Proton discovery.
    o.key("alt-left");
    assert_eq!(o.tab(), InstallTab::Update);
    assert_eq!(
        o.screen
            .read_with(o.cx, |screen, _| screen.update_model().profiles().to_vec()),
        ["alpha".to_owned(), "installed-game".to_owned()]
    );
    o.key("alt-left");
    assert_eq!(o.tab(), InstallTab::Install);
    o.key("alt-right");
    assert_eq!(o.tab(), InstallTab::Update);
    // The Update flow kept its state but refreshed on both history returns.
    assert_eq!(
        o.update
            .calls()
            .iter()
            .filter(|call| *call == "list")
            .count(),
        3
    );
    assert_eq!(
        o.update
            .calls()
            .iter()
            .filter(|call| *call == "proton")
            .count(),
        1
    );
}

#[gpui::test]
fn leaving_and_returning_restores_the_tab_without_pushing(cx: &mut TestAppContext) {
    let mut o = open(
        cx,
        InstallFake::default(),
        UpdateFake::default(),
        ReviewFake::default(),
    );
    o.select_tab(InstallTab::RunExecutable);
    let back_len = o
        .shell
        .read_with(o.cx, |shell, _| shell.history().back_len());

    o.shell.update_in(o.cx, |shell, window, cx| {
        shell.navigate(Route::Health, window, cx);
    });
    o.cx.run_until_parked();
    assert_eq!(
        o.shell.read_with(o.cx, |shell, _| shell.route()),
        Route::Health
    );
    // Back to the page restores the tab it was left on.
    o.key("alt-left");
    assert_eq!(
        o.shell.read_with(o.cx, |shell, _| shell.route()),
        Route::Install
    );
    assert_eq!(o.tab(), InstallTab::RunExecutable);
    assert_eq!(
        o.shell
            .read_with(o.cx, |shell, _| shell.history().back_len()),
        back_len,
        "restoring does not push another entry"
    );
    // Forward leaves again.
    o.key("alt-right");
    assert_eq!(
        o.shell.read_with(o.cx, |shell, _| shell.route()),
        Route::Health
    );
    // A fresh sidebar navigation opens the page on its initial tab.
    o.shell.update_in(o.cx, |shell, window, cx| {
        shell.navigate(Route::Install, window, cx);
    });
    o.cx.run_until_parked();
    assert_eq!(o.tab(), InstallTab::Install);
}

#[gpui::test]
fn the_strip_selects_by_keyboard_and_the_arrows_push_each_step(cx: &mut TestAppContext) {
    let mut o = open(
        cx,
        InstallFake::default(),
        UpdateFake::default(),
        ReviewFake::default(),
    );
    let entries_before = o
        .shell
        .read_with(o.cx, |shell, _| shell.history().back_len());
    let focused = o.shell.update_in(o.cx, |shell, window, cx| {
        shell.focus_control(&FocusId::from("install.tabs.0"), window, cx)
    });
    assert!(focused, "the strip's first tab is drawn");
    o.cx.run_until_parked();
    assert_eq!(
        o.shell.read_with(o.cx, |shell, _| shell
            .focus()
            .zones()
            .focused()
            .map(|id| id.as_str().to_owned())),
        Some("install.tabs.0".to_owned()),
        "focus is on the selected tab"
    );
    o.key("right");
    assert_eq!(o.tab(), InstallTab::Update);
    o.key("right");
    assert_eq!(o.tab(), InstallTab::RunExecutable);
    o.key("left");
    assert_eq!(o.tab(), InstallTab::Update);
    // Each arrow selection is one history entry (the strip handles the bare
    // arrows; the shell's Back is Alt+Left).
    assert_eq!(
        o.shell
            .read_with(o.cx, |shell, _| shell.history().back_len()),
        entries_before + 3,
        "one entry per selection"
    );
    o.key("alt-left");
    assert_eq!(
        o.tab(),
        InstallTab::RunExecutable,
        "history Back returns to the previous tab"
    );
    o.key("alt-right");
    assert_eq!(o.tab(), InstallTab::Update);
}

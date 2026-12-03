//! The Steam Options tab over the fake port: the debounced preview of the
//! other tabs' current records, and Copy.

use std::time::Duration;

use crosshook_view_model::launch::options::steam_options::GENERATING;
use crosshook_view_model::launch::options::CopyLabel;
use crosshook_view_model::launch::LaunchMethod;
use crosshook_widgets::form::KeyValueRow;
use gpui::TestAppContext;

use super::super::steam_options_tab::PREVIEW_DEBOUNCE;
use super::super::LaunchSubTabs;
use super::command_args::fake_with_catalog;
use super::{edit_rows, profile, record, tabs_with};
use crate::platform::clipboard::Clipboard as _;

fn preview(tabs: &gpui::Entity<LaunchSubTabs>, cx: &mut TestAppContext) -> String {
    tabs.read_with(cx, |t, cx| {
        t.steam_options().read(cx).state().preview_text().to_owned()
    })
}

fn settle(cx: &mut TestAppContext) {
    cx.executor().advance_clock(PREVIEW_DEBOUNCE);
    cx.run_until_parked();
}

#[gpui::test]
fn the_preview_follows_the_other_tabs_after_the_debounce(cx: &mut TestAppContext) {
    let fake = fake_with_catalog();
    fake.0
        .borrow_mut()
        .records
        .insert("alpha".into(), record(&[("DXVK_HUD", "1")]));
    let tabs = tabs_with(&fake, cx);
    tabs.update(cx, |t, cx| {
        t.sync_profile(profile("alpha", LaunchMethod::SteamApplaunch, ""), cx);
    });
    cx.run_until_parked();
    assert_eq!(preview(&tabs, cx), GENERATING);
    settle(cx);
    assert_eq!(preview(&tabs, cx), "DXVK_HUD=1 %command%");
    // A typed (unsaved) environment edit and an argument toggle both show.
    edit_rows(&tabs, vec![KeyValueRow::new("DXVK_HUD", "2")], None, cx);
    let args_tab = tabs.read_with(cx, |t, _| t.command_args().clone());
    args_tab.update(cx, |tab, cx| tab.toggle("dx12", true, cx));
    cx.run_until_parked();
    assert_eq!(preview(&tabs, cx), GENERATING);
    settle(cx);
    assert_eq!(preview(&tabs, cx), "DXVK_HUD=2 %command% -dx12");
    // Each burst of changes asks once more after its debounce.
    let asked = fake.0.borrow().previews.len();
    tabs.update(cx, |t, cx| {
        t.sync_profile(profile("alpha", LaunchMethod::SteamApplaunch, ""), cx);
    });
    settle(cx);
    assert_eq!(
        fake.0.borrow().previews.len(),
        asked,
        "same inputs, no new preview"
    );
}

#[gpui::test]
fn copy_writes_the_line_and_the_label_resets_after_two_seconds(cx: &mut TestAppContext) {
    let fake = fake_with_catalog();
    let tabs = tabs_with(&fake, cx);
    tabs.update(cx, |t, cx| {
        t.sync_profile(profile("alpha", LaunchMethod::SteamApplaunch, ""), cx);
    });
    cx.run_until_parked();
    settle(cx);
    let steam = tabs.read_with(cx, |t, _| t.steam_options().clone());
    steam.update(cx, super::super::steam_options_tab::SteamOptionsTab::copy);
    let clipboard = fake.0.borrow().clipboard.clone();
    assert_eq!(
        cx.update(|cx| clipboard.read_text(cx)).as_deref(),
        Some("%command%")
    );
    assert_eq!(
        steam.read_with(cx, |tab, _| tab.state().copy_label()),
        CopyLabel::Copied
    );
    cx.executor().advance_clock(Duration::from_millis(2_000));
    cx.run_until_parked();
    assert_eq!(
        steam.read_with(cx, |tab, _| tab.state().copy_label()),
        CopyLabel::Copy
    );
}

#[gpui::test]
fn a_waiting_switch_previews_the_new_profile_without_the_old_records(cx: &mut TestAppContext) {
    let fake = fake_with_catalog();
    fake.0
        .borrow_mut()
        .records
        .insert("beta".into(), record(&[("BETA", "1")]));
    let tabs = tabs_with(&fake, cx);
    tabs.update(cx, |t, cx| {
        t.sync_profile(profile("alpha", LaunchMethod::SteamApplaunch, ""), cx);
    });
    cx.run_until_parked();
    settle(cx);
    fake.0.borrow_mut().hold = true;
    edit_rows(&tabs, vec![KeyValueRow::new("", "")], None, cx);
    edit_rows(&tabs, vec![KeyValueRow::new("ALPHA", "1")], Some(0), cx);
    tabs.update(cx, |t, cx| {
        t.sync_profile(profile("beta", LaunchMethod::SteamApplaunch, ""), cx);
    });
    cx.run_until_parked();
    settle(cx);
    let asked = fake.0.borrow().previews.last().cloned().expect("a preview");
    assert_eq!(asked.name, "beta");
    assert_eq!(asked.env_vars, None, "Alpha's draft is not lent to Beta");
    assert_eq!(preview(&tabs, cx), "BETA=1 %command%");
}

#[gpui::test]
fn the_preview_follows_an_unsaved_gamescope_edit(cx: &mut TestAppContext) {
    let fake = fake_with_catalog();
    let tabs = tabs_with(&fake, cx);
    tabs.update(cx, |t, cx| {
        t.sync_profile(profile("alpha", LaunchMethod::SteamApplaunch, ""), cx);
    });
    cx.run_until_parked();
    settle(cx);
    let gamescope = tabs.read_with(cx, |t, _| t.gamescope().clone());
    gamescope.update(cx, |tab, cx| tab.set_enabled(true, cx));
    cx.run_until_parked();
    settle(cx);
    let last = fake.0.borrow().previews.last().cloned().expect("a preview");
    assert_eq!(last.gamescope.map(|record| record.enabled), Some(true));
}

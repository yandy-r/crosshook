//! The Command Arguments tab over the fake port: toggles, the conflict guard,
//! custom tokens, the merged chip and the drawn catalog.

use std::time::Duration;

use crosshook_view_model::launch::options::{ArgSection, CommandArgEntry, CommandArgs};
use crosshook_view_model::launch::LaunchMethod;
use crosshook_view_model::profile::autosave::AutosaveTone;
use gpui::TestAppContext;

use super::super::command_args_tab::CommandArgsTab;
use super::super::{chip, LaunchSubTabs};
use super::{profile, tabs_with, Fake};

pub(super) fn entry(id: &str, advanced: bool, conflicts: &[&str]) -> CommandArgEntry {
    CommandArgEntry {
        id: id.into(),
        tokens: vec![format!("-{id}")],
        label: format!("Arg {id}"),
        description: format!("Does {id}"),
        help_text: format!("Helps {id}"),
        category: "graphics".into(),
        advanced,
        community: false,
        applicable_methods: vec!["proton_run".into(), "steam_applaunch".into()],
        conflicts_with: conflicts.iter().map(|c| (*c).to_owned()).collect(),
    }
}

pub(super) fn fake_with_catalog() -> Fake {
    let fake = Fake::default();
    fake.0.borrow_mut().catalog = vec![
        entry("dx11", false, &["dx12"]),
        entry("dx12", false, &[]),
        entry("vk", true, &[]),
    ];
    fake
}

fn args(ids: &[&str], custom: &[&str]) -> CommandArgs {
    CommandArgs {
        enabled_argument_ids: ids.iter().map(|id| (*id).to_owned()).collect(),
        custom_args: custom.iter().map(|arg| (*arg).to_owned()).collect(),
    }
}

fn open(fake: &Fake, cx: &mut TestAppContext) -> gpui::Entity<LaunchSubTabs> {
    let tabs = tabs_with(fake, cx);
    tabs.update(cx, |t, cx| {
        t.sync_profile(profile("alpha", LaunchMethod::ProtonRun, ""), cx);
    });
    cx.run_until_parked();
    tabs
}

fn flush(tabs: &gpui::Entity<LaunchSubTabs>, cx: &mut TestAppContext) {
    tabs.update(cx, LaunchSubTabs::flush);
    cx.run_until_parked();
}

#[gpui::test]
fn a_toggle_saves_the_normalized_record_and_a_conflict_is_refused(cx: &mut TestAppContext) {
    let fake = fake_with_catalog();
    let tabs = open(&fake, cx);
    let args_tab = tabs.read_with(cx, |t, _| t.command_args().clone());
    args_tab.update(cx, |tab, cx| tab.toggle("dx11", true, cx));
    flush(&tabs, cx);
    assert_eq!(
        fake.0.borrow().arg_saves,
        [("alpha".to_owned(), args(&["dx11"], &[]))]
    );
    // Enabling a conflicting argument is refused with Classic's chip copy.
    args_tab.update(cx, |tab, cx| tab.toggle("dx12", true, cx));
    let status = args_tab.read_with(cx, |tab, _| tab.autosave_status());
    assert_eq!(status.tone, AutosaveTone::Warning);
    assert_eq!(status.label, "Conflicting argument blocked");
    assert_eq!(
        status.detail.as_deref(),
        Some("Disable Arg dx11 before enabling Arg dx12.")
    );
    flush(&tabs, cx);
    assert_eq!(fake.0.borrow().arg_saves.len(), 1);
    // Disabling saves; the chip names the section that was written.
    args_tab.update(cx, |tab, cx| tab.toggle("dx11", false, cx));
    flush(&tabs, cx);
    assert_eq!(
        fake.0.borrow().arg_saves.last().map(|(_, a)| a.clone()),
        Some(args(&[], &[]))
    );
    let merged = tabs.read_with(cx, |t, cx| {
        chip::read(t.environment(), t.command_args(), cx)
    });
    assert_eq!(merged.status.label, "Saved automatically");
    assert_eq!(
        merged.status.detail.as_deref(),
        Some("Only launch.command_arguments was written to disk.")
    );
}

#[gpui::test]
fn custom_tokens_save_in_order_and_an_invalid_token_saves_nothing(cx: &mut TestAppContext) {
    let fake = fake_with_catalog();
    fake.0
        .borrow_mut()
        .args
        .insert("alpha".into(), args(&[], &["-a", "-b"]));
    let tabs = open(&fake, cx);
    let args_tab = tabs.read_with(cx, |t, _| t.command_args().clone());
    let rows = args_tab.read_with(cx, |tab, _| tab.tokens().rows().to_vec());
    args_tab.update(cx, |tab, cx| tab.move_token(rows[1].id, true, cx));
    flush(&tabs, cx);
    assert_eq!(
        fake.0.borrow().arg_saves.last().map(|(_, a)| a.clone()),
        Some(args(&[], &["-b", "-a"]))
    );
    let saves = fake.0.borrow().arg_saves.len();
    args_tab.update(cx, |tab, cx| {
        tab.add_token(cx);
        let new = tab.tokens().rows().last().map(|row| row.id).unwrap();
        tab.set_token(new, "   ".into(), cx);
    });
    flush(&tabs, cx);
    assert_eq!(
        fake.0.borrow().arg_saves.len(),
        saves,
        "an invalid token saves nothing"
    );
    args_tab.update(cx, |tab, cx| {
        let new = tab.tokens().rows().last().map(|row| row.id).unwrap();
        tab.set_token(new, "--nolauncher".into(), cx);
    });
    flush(&tabs, cx);
    assert_eq!(
        fake.0.borrow().arg_saves.last().map(|(_, a)| a.clone()),
        Some(args(&[], &["-b", "-a", "--nolauncher"]))
    );
    args_tab.update(cx, |tab, cx| {
        let first = tab.tokens().rows()[0].id;
        tab.remove_token(first, cx);
    });
    flush(&tabs, cx);
    assert_eq!(
        fake.0.borrow().arg_saves.last().map(|(_, a)| a.clone()),
        Some(args(&[], &["-a", "--nolauncher"]))
    );
}

#[gpui::test]
fn the_section_debounce_writes_without_a_flush(cx: &mut TestAppContext) {
    let fake = fake_with_catalog();
    let tabs = open(&fake, cx);
    let args_tab = tabs.read_with(cx, |t, _| t.command_args().clone());
    args_tab.update(cx, |tab, cx| tab.toggle("vk", true, cx));
    cx.run_until_parked();
    assert!(
        fake.0.borrow().arg_saves.is_empty(),
        "the debounce holds the write"
    );
    cx.executor().advance_clock(Duration::from_millis(400));
    cx.run_until_parked();
    assert_eq!(
        fake.0.borrow().arg_saves,
        [("alpha".to_owned(), args(&["vk"], &[]))]
    );
}

#[gpui::test]
fn a_failed_write_owns_the_chip_and_retry_writes_it(cx: &mut TestAppContext) {
    let fake = fake_with_catalog();
    let tabs = open(&fake, cx);
    fake.0.borrow_mut().fail = true;
    let args_tab = tabs.read_with(cx, |t, _| t.command_args().clone());
    args_tab.update(cx, |tab, cx| tab.toggle("dx12", true, cx));
    flush(&tabs, cx);
    let merged = tabs.read_with(cx, |t, cx| {
        chip::read(t.environment(), t.command_args(), cx)
    });
    assert_eq!(merged.status.tone, AutosaveTone::Error);
    assert_eq!(merged.owner, Some(chip::ChipOwner::CommandArguments));
    tabs.update(cx, LaunchSubTabs::retry);
    cx.run_until_parked();
    assert_eq!(
        fake.0.borrow().arg_saves,
        [("alpha".to_owned(), args(&["dx12"], &[]))]
    );
}

#[gpui::test]
fn a_changed_file_offers_keep_or_reload(cx: &mut TestAppContext) {
    let fake = fake_with_catalog();
    let tabs = open(&fake, cx);
    fake.0.borrow_mut().changed = true;
    let args_tab = tabs.read_with(cx, |t, _| t.command_args().clone());
    args_tab.update(cx, |tab, cx| tab.toggle("vk", true, cx));
    flush(&tabs, cx);
    assert!(args_tab.read_with(cx, |tab, _| tab.conflict()));
    // Reload from disk drops the edit and adopts the file.
    fake.0
        .borrow_mut()
        .args
        .insert("alpha".into(), args(&["dx12"], &[]));
    args_tab.update(cx, |tab, cx| tab.resolve_conflict(false, cx));
    cx.run_until_parked();
    assert!(!args_tab.read_with(cx, |tab, _| tab.conflict()));
    assert_eq!(
        args_tab.read_with(cx, |tab, _| tab.enabled().to_vec()),
        ["dx12"]
    );
    assert!(fake.0.borrow().arg_saves.is_empty());
}

#[gpui::test]
fn the_detail_level_tabs_switch_the_groups(cx: &mut TestAppContext) {
    let fake = fake_with_catalog();
    let tabs = open(&fake, cx);
    let args_tab = tabs.read_with(cx, |t, _| t.command_args().clone());
    assert_eq!(
        args_tab.read_with(cx, |tab, _| tab.section()),
        ArgSection::Recommended
    );
    args_tab.update(cx, |tab, cx| tab.select_section(ArgSection::Advanced, cx));
    let ids: Vec<String> = args_tab.read_with(cx, |tab, _| {
        tab.catalog()
            .unwrap()
            .groups(tab.section())
            .into_iter()
            .flat_map(|(_, entries)| entries.into_iter().map(|e| e.id.clone()))
            .collect()
    });
    assert_eq!(ids, ["vk"]);
}

#[gpui::test]
fn a_switch_writes_a_toggle_made_during_the_outgoing_write_first(cx: &mut TestAppContext) {
    let fake = fake_with_catalog();
    fake.0
        .borrow_mut()
        .args
        .insert("beta".into(), args(&["vk"], &[]));
    let tabs = open(&fake, cx);
    let args_tab = tabs.read_with(cx, |t, _| t.command_args().clone());
    fake.0.borrow_mut().hold = true;
    args_tab.update(cx, |tab, cx| tab.toggle("dx11", true, cx));
    flush(&tabs, cx);
    tabs.update(cx, |t, cx| {
        t.sync_profile(profile("beta", LaunchMethod::ProtonRun, ""), cx);
    });
    cx.run_until_parked();
    let switching = args_tab.read_with(cx, |tab, _| {
        tab.switching()
            .map(|(from, to)| (from.to_owned(), to.to_owned()))
    });
    assert_eq!(switching, Some(("alpha".to_owned(), "beta".to_owned())));
    // A toggle queued behind the running write (the body is locked, but a
    // keyboard toggle may already be on its way).
    args_tab.update(cx, |tab, cx| tab.toggle("vk", true, cx));
    super::release(&fake, cx);
    cx.executor().advance_clock(Duration::from_millis(400));
    cx.run_until_parked();
    assert!(
        args_tab.read_with(cx, |tab, _| tab.switching().is_some()),
        "the switch waits for the queued write"
    );
    super::release(&fake, cx);
    assert_eq!(
        fake.0.borrow().arg_saves,
        [
            ("alpha".to_owned(), args(&["dx11"], &[])),
            ("alpha".to_owned(), args(&["dx11", "vk"], &[])),
        ]
    );
    assert_eq!(
        args_tab.read_with(cx, |tab, _| tab.enabled().to_vec()),
        ["vk"],
        "Beta's arguments show once Alpha's writes landed"
    );
}

#[gpui::test]
fn a_cleared_row_being_retyped_keeps_its_input_across_the_autosave(cx: &mut TestAppContext) {
    let fake = fake_with_catalog();
    fake.0
        .borrow_mut()
        .args
        .insert("alpha".into(), args(&[], &["-a", "-b"]));
    let tabs = open(&fake, cx);
    let args_tab = tabs.read_with(cx, |t, _| t.command_args().clone());
    let second = args_tab.read_with(cx, |tab, _| tab.tokens().rows()[1].id);
    args_tab.update(cx, |tab, cx| tab.set_token(second, String::new(), cx));
    flush(&tabs, cx);
    assert_eq!(
        fake.0.borrow().arg_saves.last().map(|(_, a)| a.clone()),
        Some(args(&[], &["-a"]))
    );
    // The row the user is retyping is still there, with the same id.
    let rows = args_tab.read_with(cx, |tab, _| tab.tokens().rows().to_vec());
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1].id, second);
}

#[gpui::test]
fn an_empty_added_row_does_not_block_an_outside_change(cx: &mut TestAppContext) {
    let fake = fake_with_catalog();
    let tabs = open(&fake, cx);
    let args_tab = tabs.read_with(cx, |t, _| t.command_args().clone());
    args_tab.update(cx, CommandArgsTab::add_token);
    fake.0
        .borrow_mut()
        .args
        .insert("alpha".into(), args(&["dx12"], &[]));
    args_tab.update(cx, CommandArgsTab::refresh_if_clean);
    cx.run_until_parked();
    assert_eq!(
        args_tab.read_with(cx, |tab, _| tab.enabled().to_vec()),
        ["dx12"],
        "the outside change is shown"
    );
    // A later edit writes onto it, not over it.
    args_tab.update(cx, |tab, cx| tab.toggle("vk", true, cx));
    flush(&tabs, cx);
    assert_eq!(
        fake.0.borrow().arg_saves.last().map(|(_, a)| a.clone()),
        Some(args(&["dx12", "vk"], &[]))
    );
}

#[gpui::test]
fn a_toggle_before_the_profile_loads_is_ignored(cx: &mut TestAppContext) {
    let fake = fake_with_catalog();
    let tabs = tabs_with(&fake, cx);
    let args_tab = tabs.read_with(cx, |t, _| t.command_args().clone());
    args_tab.update(cx, |tab, cx| tab.toggle("dx12", true, cx));
    assert!(args_tab.read_with(cx, |tab, _| tab.enabled().is_empty()));
}

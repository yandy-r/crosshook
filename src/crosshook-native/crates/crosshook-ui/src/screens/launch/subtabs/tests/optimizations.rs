//! The Optimizations tab over the fake port: optimistic toggles and their
//! rollback, the conflict guard, the catalog error, the presets with the
//! overwrite confirmation, "Save preset" and the drawn catalog.

use std::collections::BTreeMap;

use crosshook_view_model::launch::options::{
    BundledPreset, LaunchSubTab, OptimizationEntry, OptimizationsRecord,
};
use crosshook_view_model::launch::LaunchMethod;
use crosshook_view_model::profile::autosave::AutosaveTone;
use gpui::{Entity, TestAppContext};

use super::super::optimizations_tab::OptimizationsTab;
use super::super::{chip, LaunchSubTabs};
use super::drawn;
use super::{profile, tabs_with, Fake};
use crate::bridge::OptimizationPresetAction;

fn entry(id: &str, category: &str, advanced: bool, conflicts: &[&str]) -> OptimizationEntry {
    OptimizationEntry {
        id: id.into(),
        label: format!("Opt {id}"),
        description: format!("Does {id}"),
        help_text: format!("Helps {id}"),
        category: category.into(),
        advanced,
        applicable_methods: vec!["proton_run".into(), "steam_applaunch".into()],
        conflicts_with: conflicts.iter().map(|c| (*c).to_owned()).collect(),
        ..OptimizationEntry::default()
    }
}

pub(super) fn ids(list: &[&str]) -> Vec<String> {
    list.iter().map(|id| (*id).to_owned()).collect()
}

pub(super) fn fake_with_catalog() -> Fake {
    let fake = Fake::default();
    {
        let mut backend = fake.0.borrow_mut();
        backend.optimization_catalog = Some(vec![
            entry("hud", "performance", false, &["nohud"]),
            entry("nohud", "performance", false, &[]),
            entry("hdr", "graphics", true, &[]),
            entry("cursor", "input", false, &[]),
        ]);
        backend.bundled = vec![BundledPreset {
            preset_id: "nvidia_perf".into(),
            display_name: "NVIDIA performance".into(),
            vendor: "nvidia".into(),
            mode: "performance".into(),
            enabled_option_ids: ids(&["hdr"]),
        }];
    }
    fake
}

fn open(fake: &Fake, cx: &mut TestAppContext) -> (Entity<LaunchSubTabs>, Entity<OptimizationsTab>) {
    let tabs = tabs_with(fake, cx);
    tabs.update(cx, |t, cx| {
        t.sync_profile(profile("alpha", LaunchMethod::ProtonRun, ""), cx);
    });
    cx.run_until_parked();
    let tab = tabs.read_with(cx, |t, _| t.optimizations().clone());
    (tabs, tab)
}

fn flush(tabs: &Entity<LaunchSubTabs>, cx: &mut TestAppContext) {
    tabs.update(cx, LaunchSubTabs::flush);
    cx.run_until_parked();
}

fn saved(fake: &Fake) -> Vec<Vec<String>> {
    fake.0
        .borrow()
        .optimization_saves
        .iter()
        .map(|(_, record)| record.enabled_option_ids.clone())
        .collect()
}

#[gpui::test]
fn a_toggle_shows_at_once_saves_in_the_background_and_a_conflict_is_refused(
    cx: &mut TestAppContext,
) {
    let fake = fake_with_catalog();
    let (tabs, tab) = open(&fake, cx);
    tab.update(cx, |tab, cx| tab.toggle("hud", true, cx));
    // Same frame: the draft holds the toggle before any write ran.
    assert_eq!(
        tab.read_with(cx, |tab, _| tab.enabled().to_vec()),
        ids(&["hud"])
    );
    assert!(saved(&fake).is_empty());
    flush(&tabs, cx);
    assert_eq!(saved(&fake), [ids(&["hud"])]);
    let merged = tabs.read_with(cx, chip::read);
    assert_eq!(merged.status.label, "Saved automatically");
    assert_eq!(
        merged.status.detail.as_deref(),
        Some("Only the Launch Optimizations section was written to disk.")
    );
    assert_eq!(merged.owner, Some(chip::ChipOwner::Optimizations));

    tab.update(cx, |tab, cx| tab.toggle("nohud", true, cx));
    let status = tab.read_with(cx, |tab, _| tab.autosave_status());
    assert_eq!(status.tone, AutosaveTone::Warning);
    assert_eq!(status.label, "Conflicting option blocked");
    assert_eq!(
        status.detail.as_deref(),
        Some("Disable Opt hud before enabling Opt nohud.")
    );
    assert_eq!(
        tab.read_with(cx, |tab, _| tab.enabled().to_vec()),
        ids(&["hud"])
    );
}

#[gpui::test]
fn a_toggle_is_mirrored_into_the_active_preset(cx: &mut TestAppContext) {
    let fake = fake_with_catalog();
    fake.0.borrow_mut().optimizations.insert(
        "alpha".into(),
        OptimizationsRecord {
            enabled_option_ids: ids(&["hud"]),
            active_preset: "mine".into(),
            presets: BTreeMap::from([("mine".to_owned(), ids(&["hud"]))]),
        },
    );
    let (tabs, tab) = open(&fake, cx);
    tab.update(cx, |tab, cx| tab.toggle("cursor", true, cx));
    flush(&tabs, cx);
    let record = fake.0.borrow().optimizations["alpha"].clone();
    assert_eq!(record.enabled_option_ids, ids(&["hud", "cursor"]));
    assert_eq!(record.presets["mine"], ids(&["hud", "cursor"]));
}

#[gpui::test]
fn a_failed_write_rolls_back_and_retry_writes_it_again(cx: &mut TestAppContext) {
    let fake = fake_with_catalog();
    let (tabs, tab) = open(&fake, cx);
    fake.0.borrow_mut().fail = true;
    tab.update(cx, |tab, cx| tab.toggle("cursor", true, cx));
    flush(&tabs, cx);
    assert!(saved(&fake).is_empty());
    // Rolled back: the box is clear again and the chip shows the error.
    assert!(tab.read_with(cx, |tab, _| tab.enabled().is_empty()));
    let merged = tabs.read_with(cx, chip::read);
    assert_eq!(merged.status.tone, AutosaveTone::Error);
    assert_eq!(merged.status.label, "Failed to save");
    assert_eq!(merged.status.detail.as_deref(), Some("Disk is full."));
    assert_eq!(merged.owner, Some(chip::ChipOwner::Optimizations));
    // Nothing is left to write, so a profile switch is not held up.
    assert!(!tab.read_with(cx, |tab, _| tab.has_unsaved()));

    tabs.update(cx, LaunchSubTabs::retry);
    cx.run_until_parked();
    assert_eq!(saved(&fake), [ids(&["cursor"])]);
    assert_eq!(
        tab.read_with(cx, |tab, _| tab.enabled().to_vec()),
        ids(&["cursor"])
    );
    assert_ne!(
        tab.read_with(cx, |tab, _| tab.autosave_status().tone),
        AutosaveTone::Error
    );
}

#[gpui::test]
fn a_switch_waiting_on_a_write_that_fails_goes_ahead_after_the_rollback(cx: &mut TestAppContext) {
    let fake = fake_with_catalog();
    fake.0.borrow_mut().optimizations.insert(
        "beta".into(),
        OptimizationsRecord {
            enabled_option_ids: ids(&["hdr"]),
            ..OptimizationsRecord::default()
        },
    );
    let (tabs, tab) = open(&fake, cx);
    {
        let mut backend = fake.0.borrow_mut();
        backend.hold = true;
        backend.fail = true;
    }
    tab.update(cx, |tab, cx| tab.toggle("cursor", true, cx));
    flush(&tabs, cx);
    tabs.update(cx, |t, cx| {
        t.sync_profile(profile("beta", LaunchMethod::ProtonRun, ""), cx);
    });
    cx.run_until_parked();
    assert!(tab.read_with(cx, |tab, _| tab.switching().is_some()));
    fake.0.borrow_mut().hold = false;
    super::release(&fake, cx);
    // Nothing is left to write after the rollback: the switch is not stuck.
    assert!(tab.read_with(cx, |tab, _| tab.switching().is_none()));
    assert_eq!(
        tab.read_with(cx, |tab, _| tab.profile().map(str::to_owned)),
        Some("beta".to_owned())
    );
    assert_eq!(
        tab.read_with(cx, |tab, _| tab.enabled().to_vec()),
        ids(&["hdr"])
    );
    assert!(saved(&fake).is_empty());
}

#[gpui::test]
fn a_preset_dismisses_a_rolled_back_write(cx: &mut TestAppContext) {
    let fake = fake_with_catalog();
    let (tabs, tab) = open(&fake, cx);
    fake.0.borrow_mut().fail = true;
    tab.update(cx, |tab, cx| tab.toggle("cursor", true, cx));
    flush(&tabs, cx);
    assert!(tab.read_with(cx, |tab, _| tab.autosave_status().tone) == AutosaveTone::Error);
    tab.update(cx, |tab, cx| tab.choose_preset("bundled/nvidia_perf", cx));
    cx.run_until_parked();
    assert_eq!(
        tab.read_with(cx, |tab, _| tab.enabled().to_vec()),
        ids(&["hdr"])
    );
    // Retry has nothing left to write over the preset.
    tabs.update(cx, LaunchSubTabs::retry);
    cx.run_until_parked();
    assert!(saved(&fake).is_empty());
    assert_eq!(
        tab.read_with(cx, |tab, _| tab.enabled().to_vec()),
        ids(&["hdr"])
    );
}

#[gpui::test]
fn a_failed_write_replaces_a_refused_toggle_warning(cx: &mut TestAppContext) {
    let fake = fake_with_catalog();
    let (tabs, tab) = open(&fake, cx);
    {
        let mut backend = fake.0.borrow_mut();
        backend.hold = true;
        backend.fail = true;
    }
    tab.update(cx, |tab, cx| tab.toggle("hud", true, cx));
    flush(&tabs, cx);
    // Refused while the write runs: the warning shows first.
    tab.update(cx, |tab, cx| tab.toggle("nohud", true, cx));
    assert_eq!(
        tab.read_with(cx, |tab, _| tab.autosave_status().tone),
        AutosaveTone::Warning
    );
    fake.0.borrow_mut().hold = false;
    super::release(&fake, cx);
    let status = tab.read_with(cx, |tab, _| tab.autosave_status());
    assert_eq!(status.tone, AutosaveTone::Error);
    assert_eq!(status.label, "Failed to save");
}

#[gpui::test]
fn a_changed_file_offers_keep_or_reload(cx: &mut TestAppContext) {
    let fake = fake_with_catalog();
    let (tabs, tab) = open(&fake, cx);
    fake.0.borrow_mut().changed = true;
    tab.update(cx, |tab, cx| tab.toggle("cursor", true, cx));
    flush(&tabs, cx);
    assert!(tab.read_with(cx, |tab, _| tab.conflict()));
    // The draft is kept for the user's choice, not rolled back.
    assert_eq!(
        tab.read_with(cx, |tab, _| tab.enabled().to_vec()),
        ids(&["cursor"])
    );
    fake.0.borrow_mut().changed = false;
    tab.update(cx, |tab, cx| tab.resolve_conflict(true, cx));
    cx.run_until_parked();
    assert_eq!(saved(&fake), [ids(&["cursor"])]);
}

#[gpui::test]
fn a_bundled_preset_over_unsaved_toggles_asks_first(cx: &mut TestAppContext) {
    let fake = fake_with_catalog();
    let (tabs, tab) = open(&fake, cx);
    tab.update(cx, |tab, cx| tab.toggle("cursor", true, cx));
    tab.update(cx, |tab, cx| tab.choose_preset("bundled/nvidia_perf", cx));
    assert!(tab.read_with(cx, |tab, _| tab.pending_confirm().is_some()));
    tab.update(cx, |tab, cx| tab.answer_confirm(false, cx));
    cx.run_until_parked();
    assert!(fake.0.borrow().preset_actions.is_empty());
    assert_eq!(
        tab.read_with(cx, |tab, _| tab.enabled().to_vec()),
        ids(&["cursor"])
    );

    tab.update(cx, |tab, cx| tab.choose_preset("bundled/nvidia_perf", cx));
    tab.update(cx, |tab, cx| tab.answer_confirm(true, cx));
    cx.run_until_parked();
    // The toggle was written first, then the preset applied over it.
    assert_eq!(saved(&fake), [ids(&["cursor"])]);
    assert_eq!(
        fake.0.borrow().preset_actions,
        [OptimizationPresetAction::Bundled {
            name: "alpha".into(),
            preset_id: "nvidia_perf".into()
        }]
    );
    assert_eq!(
        tab.read_with(cx, |tab, _| tab.enabled().to_vec()),
        ids(&["hdr"])
    );
    let status = tab.read_with(cx, |tab, _| tab.autosave_status());
    assert_eq!(status.label, "Bundled preset applied");
    assert!(!tabs.read_with(cx, LaunchSubTabs::has_unsaved));
}

#[gpui::test]
fn toggles_held_by_the_active_preset_switch_without_asking(cx: &mut TestAppContext) {
    let fake = fake_with_catalog();
    fake.0.borrow_mut().optimizations.insert(
        "alpha".into(),
        OptimizationsRecord {
            enabled_option_ids: ids(&["hud"]),
            active_preset: "mine".into(),
            presets: BTreeMap::from([
                ("mine".to_owned(), ids(&["hud"])),
                ("other".to_owned(), ids(&["cursor"])),
            ]),
        },
    );
    let (_tabs, tab) = open(&fake, cx);
    tab.update(cx, |tab, cx| tab.choose_preset("other", cx));
    cx.run_until_parked();
    assert!(tab.read_with(cx, |tab, _| tab.pending_confirm().is_none()));
    assert_eq!(
        tab.read_with(cx, |tab, _| tab.enabled().to_vec()),
        ids(&["cursor"])
    );
    let status = tab.read_with(cx, |tab, _| tab.autosave_status());
    assert_eq!(
        status.detail.as_deref(),
        Some("Active optimization preset updated.")
    );
}

#[gpui::test]
fn save_preset_checks_the_name_and_activates_the_new_preset(cx: &mut TestAppContext) {
    let fake = fake_with_catalog();
    let (_tabs, tab) = open(&fake, cx);
    tab.update(cx, |tab, cx| tab.save_manual_preset("  ", cx));
    assert_eq!(
        tab.read_with(cx, |tab, _| tab.autosave_status().label),
        "Preset name required"
    );
    tab.update(cx, |tab, cx| tab.save_manual_preset("bundled/x", cx));
    assert_eq!(
        tab.read_with(cx, |tab, _| tab.autosave_status().label),
        "Reserved name"
    );
    tab.update(cx, |tab, cx| {
        tab.toggle("cursor", true, cx);
        tab.set_manual_name(" My set ".into(), cx);
        tab.save_manual_preset(" My set ", cx);
    });
    cx.run_until_parked();
    assert_eq!(
        fake.0.borrow().preset_actions.last(),
        Some(&OptimizationPresetAction::Manual {
            name: "alpha".into(),
            preset_name: "My set".into(),
            enabled_option_ids: ids(&["cursor"]),
        })
    );
    let status = tab.read_with(cx, |tab, _| tab.autosave_status());
    assert_eq!(status.label, "Preset saved");
    assert_eq!(
        status.detail.as_deref(),
        Some("Saved as \"My set\" and set as the active preset.")
    );
    assert_eq!(tab.read_with(cx, |tab, _| tab.manual_name().to_owned()), "");
    assert_eq!(
        tab.read_with(cx, |tab, _| tab.draft().map(|r| r.active_preset.clone())),
        Some("My set".to_owned())
    );
}

#[gpui::test]
fn the_steam_preview_uses_the_drafted_ids(cx: &mut TestAppContext) {
    let fake = fake_with_catalog();
    let tabs = tabs_with(&fake, cx);
    tabs.update(cx, |t, cx| {
        t.sync_profile(profile("alpha", LaunchMethod::SteamApplaunch, ""), cx);
    });
    cx.run_until_parked();
    let tab = tabs.read_with(cx, |t, _| t.optimizations().clone());
    tab.update(cx, |tab, cx| tab.toggle("hud", true, cx));
    cx.executor()
        .advance_clock(super::super::steam_options_tab::PREVIEW_DEBOUNCE);
    cx.run_until_parked();
    let last = fake.0.borrow().previews.last().cloned().expect("a preview");
    assert_eq!(last.option_ids, Some(ids(&["hud"])));
}

#[gpui::test]
fn a_failed_catalog_shows_its_error_and_retry_loads_it(cx: &mut TestAppContext) {
    let fake = fake_with_catalog();
    let catalog = fake.0.borrow_mut().optimization_catalog.take();
    let (sim, tabs) = drawn::open(&fake, cx);
    tabs.update(cx, |t, cx| {
        t.sync_profile(profile("alpha", LaunchMethod::ProtonRun, ""), cx);
    });
    cx.run_until_parked();
    sim.render(cx);
    assert_eq!(
        tabs.read_with(cx, |t, _| t.selected()),
        Some(LaunchSubTab::Optimizations)
    );
    assert!(sim.drawn(cx, "alert:catalog unavailable").is_some());
    // No empty form that could save blank values.
    assert!(sim
        .drawn(cx, "checkbox:launch.options.opt.option.hud")
        .is_none());

    fake.0.borrow_mut().optimization_catalog = catalog;
    let tab = tabs.read_with(cx, |t, _| t.optimizations().clone());
    tab.update(cx, OptimizationsTab::retry_catalog);
    cx.run_until_parked();
    sim.render(cx);
    for id in ["hud", "nohud", "cursor"] {
        let selector: &'static str =
            Box::leak(format!("checkbox:launch.options.opt.option.{id}").into_boxed_str());
        assert!(sim.drawn(cx, selector).is_some(), "{id} is drawn");
    }
    assert!(sim
        .drawn(cx, "legend:launch.options.opt.group.performance")
        .is_some());
    // The advanced option is on the Advanced tab.
    assert!(sim
        .drawn(cx, "checkbox:launch.options.opt.option.hdr")
        .is_none());
    tab.update(cx, |tab, cx| {
        tab.select_section(
            crosshook_view_model::launch::options::OptimizationSection::Advanced,
            cx,
        );
    });
    sim.render(cx);
    assert!(sim
        .drawn(cx, "checkbox:launch.options.opt.option.hdr")
        .is_some());
}

#[gpui::test]
fn the_inline_confirmation_is_drawn_with_classic_copy(cx: &mut TestAppContext) {
    let fake = fake_with_catalog();
    let (sim, tabs) = drawn::open(&fake, cx);
    tabs.update(cx, |t, cx| {
        t.sync_profile(profile("alpha", LaunchMethod::ProtonRun, ""), cx);
    });
    cx.run_until_parked();
    let tab = tabs.read_with(cx, |t, _| t.optimizations().clone());
    tab.update(cx, |tab, cx| {
        tab.toggle("cursor", true, cx);
        tab.choose_preset("bundled/nvidia_perf", cx);
    });
    sim.render(cx);
    assert!(sim.drawn(cx, "launch.options.opt.confirm").is_some());
    assert!(sim.drawn(cx, "Replace current optimizations?").is_some());
}

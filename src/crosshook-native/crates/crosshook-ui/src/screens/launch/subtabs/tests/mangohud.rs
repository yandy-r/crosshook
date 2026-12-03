//! The MangoHud tab over the fake port: optimistic edits and their rollback,
//! the conflict, the presets, the FPS text, the overlay hint, the method note,
//! the capability banner and the drawn body.

use crosshook_view_model::launch::options::mangohud::{
    ACTIVATION_HINT, FPS_INVALID, METHOD_NOTE, OVERLAY_OPTION_ID,
};
use crosshook_view_model::launch::options::{
    CapabilityStatus, LaunchSubTab, MangoHudPosition, MangoHudPreset, MangoHudRecord, MangoHudStat,
    MangoHudStats, OptimizationEntry,
};
use crosshook_view_model::launch::LaunchMethod;
use crosshook_view_model::profile::autosave::AutosaveTone;
use gpui::accesskit::Role;
use gpui::{Entity, TestAppContext};

use super::super::mangohud_tab::MangoHudTab;
use super::super::{chip, LaunchSubTabs};
use super::drawn;
use super::{profile, tabs_with, Fake};
use crate::platform::clipboard::Clipboard as _;

fn available(rationale: Option<&str>) -> CapabilityStatus {
    CapabilityStatus {
        id: "mangohud".into(),
        unavailable: false,
        rationale: rationale.map(str::to_owned),
        ..CapabilityStatus::default()
    }
}

fn preset(id: &str, fps_limit: Option<u32>, gpu: bool, position: Option<&str>) -> MangoHudPreset {
    MangoHudPreset {
        id: id.into(),
        label: format!("Label {id}"),
        description: format!("About {id}"),
        fps_limit,
        stats: MangoHudStats {
            gpu_stats: gpu,
            frametime: true,
            ..MangoHudStats::default()
        },
        position: position.map(str::to_owned),
    }
}

/// A fake whose host has MangoHud, with two presets and `alpha`'s config on.
pub(super) fn fake_with_mangohud() -> Fake {
    let fake = Fake::default();
    {
        let mut backend = fake.0.borrow_mut();
        backend.capabilities = vec![available(None)];
        backend.mangohud_presets = vec![
            preset("minimal", Some(0), false, None),
            preset("deck", None, true, Some("bottom-left")),
        ];
        backend.mangohud.insert(
            "alpha".into(),
            MangoHudRecord {
                enabled: true,
                ..MangoHudRecord::default()
            },
        );
    }
    fake
}

fn open_with(
    fake: &Fake,
    method: LaunchMethod,
    cx: &mut TestAppContext,
) -> (Entity<LaunchSubTabs>, Entity<MangoHudTab>) {
    let tabs = tabs_with(fake, cx);
    tabs.update(cx, |t, cx| t.sync_profile(profile("alpha", method, ""), cx));
    cx.run_until_parked();
    let tab = tabs.read_with(cx, |t, _| t.mangohud().clone());
    (tabs, tab)
}

fn open(fake: &Fake, cx: &mut TestAppContext) -> (Entity<LaunchSubTabs>, Entity<MangoHudTab>) {
    open_with(fake, LaunchMethod::ProtonRun, cx)
}

fn flush(tabs: &Entity<LaunchSubTabs>, cx: &mut TestAppContext) {
    tabs.update(cx, LaunchSubTabs::flush);
    cx.run_until_parked();
}

fn saved(fake: &Fake) -> Vec<MangoHudRecord> {
    let backend = fake.0.borrow();
    backend
        .mangohud_saves
        .iter()
        .map(|(_, r)| r.clone())
        .collect()
}

fn draft(tab: &Entity<MangoHudTab>, cx: &mut TestAppContext) -> MangoHudRecord {
    tab.read_with(cx, |tab, _| tab.draft().cloned().expect("loaded"))
}

#[gpui::test]
fn an_edit_shows_at_once_and_saves_in_the_background(cx: &mut TestAppContext) {
    let fake = fake_with_mangohud();
    let (tabs, tab) = open(&fake, cx);
    tab.update(cx, |tab, cx| tab.set_stat(MangoHudStat::Battery, true, cx));
    // Same frame: the draft holds the flag before any write ran.
    assert!(draft(&tab, cx).stats.battery);
    assert!(saved(&fake).is_empty());
    flush(&tabs, cx);
    assert_eq!(saved(&fake).len(), 1);
    assert!(saved(&fake)[0].stats.battery && saved(&fake)[0].enabled);
    let merged = tabs.read_with(cx, chip::read);
    assert_eq!(merged.status.label, "Saved automatically");
    assert_eq!(merged.status.detail, None, "Classic names no section");
    assert_eq!(merged.owner, Some(chip::ChipOwner::MangoHud));

    tab.update(cx, |tab, cx| tab.set_enabled(false, cx));
    flush(&tabs, cx);
    assert!(!saved(&fake)[1].enabled);
    // Off: the body takes no edits.
    tab.update(cx, |tab, cx| tab.set_stat(MangoHudStat::Gpu, true, cx));
    assert!(!draft(&tab, cx).stats.gpu_stats);
    assert!(!tabs.read_with(cx, LaunchSubTabs::has_unsaved));
}

#[gpui::test]
fn a_failed_write_rolls_back_and_retry_writes_it_again(cx: &mut TestAppContext) {
    let fake = fake_with_mangohud();
    let (tabs, tab) = open(&fake, cx);
    fake.0.borrow_mut().fail = true;
    tab.update(cx, |tab, cx| tab.set_stat(MangoHudStat::Cpu, true, cx));
    flush(&tabs, cx);
    assert!(saved(&fake).is_empty());
    assert!(!draft(&tab, cx).stats.cpu_stats, "rolled back");
    let merged = tabs.read_with(cx, chip::read);
    assert_eq!(merged.status.tone, AutosaveTone::Error);
    assert_eq!(merged.status.label, "Failed to save");
    assert_eq!(merged.status.detail.as_deref(), Some("Disk is full."));
    assert_eq!(merged.owner, Some(chip::ChipOwner::MangoHud));
    assert!(!tab.read_with(cx, |tab, _| tab.has_unsaved()));

    tabs.update(cx, LaunchSubTabs::retry);
    cx.run_until_parked();
    assert_eq!(saved(&fake).len(), 1);
    assert!(draft(&tab, cx).stats.cpu_stats);
    assert_ne!(
        tab.read_with(cx, |tab, _| tab.autosave_status().tone),
        AutosaveTone::Error
    );
}

#[gpui::test]
fn a_changed_file_offers_keep_or_reload(cx: &mut TestAppContext) {
    let fake = fake_with_mangohud();
    let (tabs, tab) = open(&fake, cx);
    fake.0.borrow_mut().changed = true;
    tab.update(cx, |tab, cx| tab.set_stat(MangoHudStat::Ram, true, cx));
    flush(&tabs, cx);
    assert!(tab.read_with(cx, |tab, _| tab.conflict()));
    assert!(draft(&tab, cx).stats.ram, "kept for the user's choice");
    // The chip's Resolve shows the MangoHud body, which offers the choice.
    tabs.update(cx, LaunchSubTabs::show_conflict);
    assert_eq!(
        tabs.read_with(cx, |t, _| t.selected()),
        Some(LaunchSubTab::MangoHud)
    );
    fake.0.borrow_mut().changed = false;
    tab.update(cx, |tab, cx| tab.resolve_conflict(true, cx));
    cx.run_until_parked();
    assert_eq!(saved(&fake).len(), 1);
    assert!(saved(&fake)[0].stats.ram);
}

#[gpui::test]
fn a_preset_applies_its_fields_and_custom_changes_nothing(cx: &mut TestAppContext) {
    let fake = fake_with_mangohud();
    let (tabs, tab) = open(&fake, cx);
    tab.update(cx, |tab, cx| tab.choose_preset("deck", cx));
    let record = draft(&tab, cx);
    assert!(record.enabled, "a preset keeps enabled");
    assert_eq!(record.position, Some(MangoHudPosition::BottomLeft));
    assert!(record.stats.gpu_stats && record.stats.frametime);
    let presets = tab.read_with(cx, |tab, _| tab.presets());
    assert_eq!(
        record.active_preset(&presets).map(|p| p.id.as_str()),
        Some("deck")
    );
    tab.update(cx, |tab, cx| tab.choose_preset("", cx));
    assert_eq!(draft(&tab, cx), record, "Custom changes nothing");
    flush(&tabs, cx);
    assert_eq!(saved(&fake), [record]);

    tab.update(cx, |tab, cx| tab.choose_position(None, cx));
    flush(&tabs, cx);
    assert_eq!(saved(&fake)[1].position, None);
}

#[gpui::test]
fn fps_text_saves_whole_numbers_and_invalid_text_saves_nothing(cx: &mut TestAppContext) {
    let fake = fake_with_mangohud();
    let (tabs, tab) = open(&fake, cx);
    tab.update(cx, |tab, cx| tab.set_fps_text("90".into(), cx));
    assert_eq!(draft(&tab, cx).fps_limit, Some(90));
    flush(&tabs, cx);
    assert_eq!(saved(&fake)[0].fps_limit, Some(90));

    tab.update(cx, |tab, cx| tab.set_fps_text("-5".into(), cx));
    assert_eq!(
        tab.read_with(cx, |tab, _| tab.fps_field()),
        ("-5".to_owned(), Some(FPS_INVALID))
    );
    assert_eq!(draft(&tab, cx).fps_limit, Some(90), "nothing changed");
    flush(&tabs, cx);
    assert_eq!(saved(&fake).len(), 1, "nothing was saved");

    tab.update(cx, |tab, cx| tab.set_fps_text(String::new(), cx));
    flush(&tabs, cx);
    assert_eq!(saved(&fake)[1].fps_limit, None);
    assert_eq!(
        tab.read_with(cx, |tab, _| tab.fps_field()),
        (String::new(), None)
    );
    // A preset replaces the typed text with its limit.
    tab.update(cx, |tab, cx| {
        tab.set_fps_text("12x".into(), cx);
        tab.choose_preset("minimal", cx);
    });
    assert_eq!(
        tab.read_with(cx, |tab, _| tab.fps_field()),
        ("0".to_owned(), None)
    );
    // So does one with the same (no) limit as before the typing.
    tab.update(cx, |tab, cx| {
        tab.set_fps_text(String::new(), cx);
        tab.set_fps_text("12x".into(), cx);
        tab.choose_preset("deck", cx);
    });
    assert_eq!(
        tab.read_with(cx, |tab, _| tab.fps_field()),
        (String::new(), None)
    );
}

#[gpui::test]
fn the_activation_hint_follows_the_optimizations_draft(cx: &mut TestAppContext) {
    let fake = fake_with_mangohud();
    fake.0.borrow_mut().optimization_catalog = Some(vec![OptimizationEntry {
        id: OVERLAY_OPTION_ID.into(),
        label: "MangoHud overlay".into(),
        category: "performance".into(),
        applicable_methods: vec!["proton_run".into()],
        ..OptimizationEntry::default()
    }]);
    let (sim, tabs) = drawn::open(&fake, cx);
    tabs.update(cx, |t, cx| {
        t.sync_profile(profile("alpha", LaunchMethod::ProtonRun, ""), cx);
        t.select(LaunchSubTab::MangoHud, cx);
    });
    cx.run_until_parked();
    let tab = tabs.read_with(cx, |t, _| t.mangohud().clone());
    assert_eq!(
        tab.read_with(cx, |tab, _| tab.overlay_enabled()),
        Some(false)
    );
    sim.render(cx);
    let hint: &'static str = Box::leak(format!("banner:{ACTIVATION_HINT}").into_boxed_str());
    assert!(sim.drawn(cx, hint).is_some());

    // An unsaved toggle in the Optimizations draft counts.
    let optimizations = tabs.read_with(cx, |t, _| t.optimizations().clone());
    optimizations.update(cx, |tab, cx| tab.toggle(OVERLAY_OPTION_ID, true, cx));
    assert_eq!(
        tab.read_with(cx, |tab, _| tab.overlay_enabled()),
        Some(true)
    );
    sim.render(cx);
    assert!(sim.drawn(cx, hint).is_none());
}

#[gpui::test]
fn the_method_note_shows_for_steam_launches(cx: &mut TestAppContext) {
    let fake = fake_with_mangohud();
    let (sim, tabs) = drawn::open(&fake, cx);
    let note: &'static str = Box::leak(format!("banner:{METHOD_NOTE}").into_boxed_str());
    for (method, shown) in [
        (LaunchMethod::SteamApplaunch, true),
        (LaunchMethod::ProtonRun, false),
    ] {
        tabs.update(cx, |t, cx| {
            t.sync_profile(profile("alpha", method, ""), cx);
            t.select(LaunchSubTab::MangoHud, cx);
        });
        cx.run_until_parked();
        sim.render(cx);
        assert_eq!(sim.drawn(cx, note).is_some(), shown, "{method:?}");
    }
}

#[gpui::test]
fn an_unavailable_capability_warns_and_disables_the_body(cx: &mut TestAppContext) {
    let fake = fake_with_mangohud();
    fake.0.borrow_mut().capabilities = vec![CapabilityStatus {
        id: "mangohud".into(),
        unavailable: true,
        rationale: Some("MangoHud is not installed.".into()),
        missing_tool_ids: vec!["mangohud".into()],
        install_command: Some("sudo pacman -S mangohud".into()),
        docs_url: Some("https://github.com/flightlessmango/MangoHud".into()),
    }];
    let (sim, tabs) = drawn::open(&fake, cx);
    tabs.update(cx, |t, cx| {
        t.sync_profile(profile("alpha", LaunchMethod::ProtonRun, ""), cx);
        t.select(LaunchSubTab::MangoHud, cx);
    });
    cx.run_until_parked();
    sim.render(cx);
    let banner = sim.find(cx, "launch.options.mangohud.capability");
    assert_eq!(banner.role(), Some(gpui::Role::Alert));
    assert!(sim.drawn(cx, "banner:MangoHud is not installed.").is_some());
    assert!(sim
        .drawn(cx, "launch.options.mangohud.body.disabled")
        .is_some());
    let nodes = drawn::nodes(&sim, cx);
    assert!(
        drawn::has(&nodes, Role::Button, "Copy install command"),
        "{nodes:?}"
    );
    // No link opener in the harness: "Open docs" is not offered.
    assert!(!drawn::has(&nodes, Role::Button, "Open docs"));

    let tab = tabs.read_with(cx, |t, _| t.mangohud().clone());
    tab.update(cx, |tab, cx| tab.set_stat(MangoHudStat::Gpu, true, cx));
    assert!(!draft(&tab, cx).stats.gpu_stats, "the body takes no edits");
    tab.update(cx, MangoHudTab::copy_install_command);
    let clipboard = fake.0.borrow().clipboard.clone();
    assert_eq!(
        cx.update(|cx| clipboard.read_text(cx)).as_deref(),
        Some("sudo pacman -S mangohud")
    );
}

#[gpui::test]
fn the_body_draws_its_controls_with_classic_copy(cx: &mut TestAppContext) {
    let fake = fake_with_mangohud();
    fake.0.borrow_mut().capabilities = vec![available(Some("MangoHud is ready."))];
    let (sim, tabs) = drawn::open(&fake, cx);
    tabs.update(cx, |t, cx| {
        t.sync_profile(profile("alpha", LaunchMethod::ProtonRun, ""), cx);
        t.select(LaunchSubTab::MangoHud, cx);
    });
    cx.run_until_parked();
    let tab = tabs.read_with(cx, |t, _| t.mangohud().clone());
    // Draw the profile (no stat shown) first, so the section's default is read before the preset.
    sim.render(cx);
    tab.update(cx, |tab, cx| tab.choose_preset("deck", cx));
    sim.render(cx);
    // "Displayed Stats" read its default (no stat shown) when the profile
    // was first drawn, so it stays collapsed until the user opens it.
    assert!(sim
        .drawn(cx, "collapsible:launch.options.mangohud.stats")
        .is_some());
    assert!(sim
        .drawn(cx, "checkbox:launch.options.mangohud.stat.gpu_stats")
        .is_none());
    tab.update(cx, |tab, cx| tab.set_stats_open(true, cx));
    sim.render(cx);
    assert!(sim.drawn(cx, "section:MangoHud Configuration").is_some());
    assert!(sim.drawn(cx, "banner:MangoHud is ready.").is_some());
    assert!(sim
        .drawn(cx, "launch.options.mangohud.body.enabled")
        .is_some());
    assert!(sim
        .drawn(cx, "checkbox-checked:launch.options.mangohud.enabled")
        .is_some());
    assert!(sim
        .drawn(
            cx,
            "checkbox-checked:launch.options.mangohud.stat.gpu_stats"
        )
        .is_some());
    assert!(sim
        .drawn(cx, "field-help:launch.options.mangohud.preset")
        .is_some());
    for text in ["Preset", "Display"] {
        assert!(sim.drawn(cx, text).is_some(), "{text}");
    }
    let nodes = drawn::nodes(&sim, cx);
    assert!(
        drawn::has(&nodes, Role::Button, "Displayed Stats"),
        "{nodes:?}"
    );
    for name in [
        "Enable per-profile MangoHud config",
        "GPU stats",
        "CPU stats",
        "RAM usage",
        "Frame time",
        "Battery",
        "Power draw (watts)",
    ] {
        assert!(
            drawn::has(&nodes, Role::CheckBox, name),
            "{name}: {nodes:?}"
        );
    }
    assert!(
        drawn::has(&nodes, Role::TextInput, "FPS Limit"),
        "{nodes:?}"
    );

    tab.update(cx, |tab, cx| tab.set_fps_text("6.5".into(), cx));
    sim.render(cx);
    assert!(sim
        .drawn(cx, "field-error:launch.options.mangohud.fps")
        .is_some());
}

#[gpui::test]
fn a_failed_capability_load_is_asked_again_for_the_next_profile(cx: &mut TestAppContext) {
    let fake = fake_with_mangohud();
    fake.0.borrow_mut().capabilities_fail = true;
    let (tabs, tab) = open(&fake, cx);
    assert!(!tab.read_with(cx, |tab, _| tab.body_editable()));
    fake.0.borrow_mut().capabilities_fail = false;
    tabs.update(cx, |t, cx| {
        t.sync_profile(profile("beta", LaunchMethod::ProtonRun, ""), cx);
    });
    cx.run_until_parked();
    tab.update(cx, |tab, cx| tab.set_enabled(true, cx));
    assert!(tab.read_with(cx, |tab, _| tab.body_editable()));
}

#[gpui::test]
fn invalid_fps_text_does_not_come_back_when_the_draft_returns(cx: &mut TestAppContext) {
    let fake = fake_with_mangohud();
    let (_tabs, tab) = open(&fake, cx);
    let own = tab.read_with(cx, |tab, _| tab.fps_field());
    tab.update(cx, |tab, cx| {
        tab.set_fps_text("abc".into(), cx);
        let on = !tab.draft().expect("loaded").stats.ram;
        tab.set_stat(MangoHudStat::Ram, on, cx);
        tab.set_stat(MangoHudStat::Ram, !on, cx);
    });
    assert_eq!(tab.read_with(cx, |tab, _| tab.fps_field()), own);
}

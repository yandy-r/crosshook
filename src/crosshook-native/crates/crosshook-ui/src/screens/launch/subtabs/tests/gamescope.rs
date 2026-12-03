//! The Gamescope tab over the fake port: optimistic edits and their rollback,
//! the conflict, the resolution presets, the number and extra-argument text,
//! fullscreen/borderless, the filter and sharpness, and the capability
//! reload. The drawn body and the session warning are in `gamescope_drawn`.

use crosshook_view_model::launch::options::gamescope::{
    GamescopeNumber, SHARPNESS_INVALID, WHOLE_NUMBER_INVALID,
};
use crosshook_view_model::launch::options::{
    CapabilityStatus, GamescopeFilter, GamescopeFlag, GamescopeRecord, GamescopeText, LaunchSubTab,
    ResolutionTarget,
};
use crosshook_view_model::launch::LaunchMethod;
use crosshook_view_model::profile::autosave::AutosaveTone;
use gpui::{Entity, TestAppContext};

use super::super::gamescope_tab::GamescopeTab;
use super::super::{chip, LaunchSubTabs};
use super::{profile, tabs_with, Fake};

pub(super) const WIDTH: GamescopeText = GamescopeText::Number(GamescopeNumber::InternalWidth);
pub(super) const FPS: GamescopeText = GamescopeText::Number(GamescopeNumber::FrameRateLimit);
pub(super) const SHARPNESS: GamescopeText = GamescopeText::Number(GamescopeNumber::FsrSharpness);

pub(super) fn available(rationale: Option<&str>) -> CapabilityStatus {
    CapabilityStatus {
        id: "gamescope".into(),
        unavailable: false,
        rationale: rationale.map(str::to_owned),
        ..CapabilityStatus::default()
    }
}

/// A fake whose host has gamescope, with `alpha`'s config on.
pub(super) fn fake_with_gamescope() -> Fake {
    let fake = Fake::default();
    {
        let mut backend = fake.0.borrow_mut();
        backend.capabilities = vec![available(None)];
        backend.gamescope.insert(
            "alpha".into(),
            GamescopeRecord {
                enabled: true,
                ..GamescopeRecord::default()
            },
        );
    }
    fake
}

pub(super) fn open(
    fake: &Fake,
    cx: &mut TestAppContext,
) -> (Entity<LaunchSubTabs>, Entity<GamescopeTab>) {
    let tabs = tabs_with(fake, cx);
    tabs.update(cx, |t, cx| {
        t.sync_profile(profile("alpha", LaunchMethod::ProtonRun, ""), cx);
    });
    cx.run_until_parked();
    let tab = tabs.read_with(cx, |t, _| t.gamescope().clone());
    (tabs, tab)
}

fn flush(tabs: &Entity<LaunchSubTabs>, cx: &mut TestAppContext) {
    tabs.update(cx, LaunchSubTabs::flush);
    cx.run_until_parked();
}

fn saved(fake: &Fake) -> Vec<GamescopeRecord> {
    let backend = fake.0.borrow();
    backend
        .gamescope_saves
        .iter()
        .map(|(_, r)| r.clone())
        .collect()
}

pub(super) fn draft(tab: &Entity<GamescopeTab>, cx: &mut TestAppContext) -> GamescopeRecord {
    tab.read_with(cx, |tab, _| tab.draft().cloned().expect("loaded"))
}

#[gpui::test]
fn a_toggle_shows_at_once_and_saves_in_the_background(cx: &mut TestAppContext) {
    let fake = fake_with_gamescope();
    let (tabs, tab) = open(&fake, cx);
    tab.update(cx, |tab, cx| tab.set_flag(GamescopeFlag::Hdr, true, cx));
    // Same frame: the draft holds the flag before any write ran.
    assert!(draft(&tab, cx).hdr_enabled);
    assert!(saved(&fake).is_empty());
    assert!(tabs.read_with(cx, LaunchSubTabs::has_unsaved));
    flush(&tabs, cx);
    assert_eq!(saved(&fake).len(), 1);
    assert!(saved(&fake)[0].hdr_enabled && saved(&fake)[0].enabled);
    let merged = tabs.read_with(cx, chip::read);
    assert_eq!(merged.status.label, "Saved automatically");
    assert_eq!(merged.status.detail, None, "Classic names no section");
    assert_eq!(merged.owner, Some(chip::ChipOwner::Gamescope));

    tab.update(cx, |tab, cx| tab.set_enabled(false, cx));
    flush(&tabs, cx);
    assert!(!saved(&fake)[1].enabled);
    // Off: the body takes no edits.
    tab.update(cx, |tab, cx| {
        tab.set_flag(GamescopeFlag::GrabCursor, true, cx);
    });
    assert!(!draft(&tab, cx).grab_cursor);
    assert!(!tabs.read_with(cx, LaunchSubTabs::has_unsaved));
}

#[gpui::test]
fn a_failed_write_rolls_back_and_retry_writes_it_again(cx: &mut TestAppContext) {
    let fake = fake_with_gamescope();
    let (tabs, tab) = open(&fake, cx);
    fake.0.borrow_mut().fail = true;
    tab.update(cx, |tab, cx| {
        tab.set_flag(GamescopeFlag::GrabCursor, true, cx);
    });
    flush(&tabs, cx);
    assert!(saved(&fake).is_empty());
    assert!(!draft(&tab, cx).grab_cursor, "rolled back");
    let merged = tabs.read_with(cx, chip::read);
    assert_eq!(merged.status.tone, AutosaveTone::Error);
    assert_eq!(merged.status.label, "Failed to save");
    assert_eq!(merged.status.detail.as_deref(), Some("Disk is full."));
    assert_eq!(merged.owner, Some(chip::ChipOwner::Gamescope));

    tabs.update(cx, LaunchSubTabs::retry);
    cx.run_until_parked();
    assert_eq!(saved(&fake).len(), 1);
    assert!(draft(&tab, cx).grab_cursor);
    assert_ne!(
        tab.read_with(cx, |tab, _| tab.autosave_status().tone),
        AutosaveTone::Error
    );
}

#[gpui::test]
fn a_changed_file_offers_keep_or_reload(cx: &mut TestAppContext) {
    let fake = fake_with_gamescope();
    let (tabs, tab) = open(&fake, cx);
    fake.0.borrow_mut().changed = true;
    tab.update(cx, |tab, cx| {
        tab.set_flag(GamescopeFlag::AllowNested, true, cx);
    });
    flush(&tabs, cx);
    assert!(tab.read_with(cx, |tab, _| tab.conflict()));
    assert!(draft(&tab, cx).allow_nested, "kept for the user's choice");
    tabs.update(cx, LaunchSubTabs::show_conflict);
    assert_eq!(
        tabs.read_with(cx, |t, _| t.selected()),
        Some(LaunchSubTab::Gamescope)
    );
    fake.0.borrow_mut().changed = false;
    tab.update(cx, |tab, cx| tab.resolve_conflict(true, cx));
    cx.run_until_parked();
    assert_eq!(saved(&fake).len(), 1);
    assert!(saved(&fake)[0].allow_nested);
}

#[gpui::test]
fn a_resolution_preset_sets_the_size_and_custom_clears_it(cx: &mut TestAppContext) {
    let fake = fake_with_gamescope();
    let (tabs, tab) = open(&fake, cx);
    tab.update(cx, |tab, cx| {
        tab.choose_resolution(ResolutionTarget::Output, "2560x1440", cx);
    });
    let record = draft(&tab, cx);
    assert_eq!(
        record.resolution(ResolutionTarget::Output),
        (Some(2560), Some(1440))
    );
    assert_eq!(
        record
            .resolution_preset(ResolutionTarget::Output)
            .map(|p| p.value),
        Some("2560x1440")
    );
    assert_eq!(record.resolution(ResolutionTarget::Internal), (None, None));
    flush(&tabs, cx);
    assert_eq!(saved(&fake), [record]);
    // The fields show the preset's size.
    let height = GamescopeText::Number(GamescopeNumber::OutputHeight);
    assert_eq!(
        tab.read_with(cx, |tab, _| tab.field(height)),
        ("1440".to_owned(), None)
    );
    tab.update(cx, |tab, cx| {
        tab.choose_resolution(ResolutionTarget::Output, "", cx);
    });
    flush(&tabs, cx);
    assert_eq!(
        saved(&fake)[1].resolution(ResolutionTarget::Output),
        (None, None)
    );
}

#[gpui::test]
fn invalid_number_text_saves_nothing(cx: &mut TestAppContext) {
    let fake = fake_with_gamescope();
    let (tabs, tab) = open(&fake, cx);
    tab.update(cx, |tab, cx| tab.set_text(WIDTH, "1600".into(), cx));
    assert_eq!(draft(&tab, cx).internal_width, Some(1600));
    flush(&tabs, cx);
    assert_eq!(saved(&fake)[0].internal_width, Some(1600));

    for bad in ["0", "-5", "16.5", "wide"] {
        tab.update(cx, |tab, cx| tab.set_text(WIDTH, bad.into(), cx));
        assert_eq!(
            tab.read_with(cx, |tab, _| tab.field(WIDTH)),
            (bad.to_owned(), Some(WHOLE_NUMBER_INVALID))
        );
        assert_eq!(draft(&tab, cx).internal_width, Some(1600), "{bad}");
    }
    flush(&tabs, cx);
    assert_eq!(saved(&fake).len(), 1, "nothing was saved");

    tab.update(cx, |tab, cx| tab.set_text(FPS, String::new(), cx));
    tab.update(cx, |tab, cx| tab.set_text(WIDTH, String::new(), cx));
    flush(&tabs, cx);
    assert_eq!(saved(&fake)[1].internal_width, None);
    // Another change drops the stale typed text.
    tab.update(cx, |tab, cx| {
        tab.set_text(FPS, "x".into(), cx);
        tab.set_flag(GamescopeFlag::Hdr, true, cx);
    });
    assert_eq!(
        tab.read_with(cx, |tab, _| tab.field(FPS)),
        (String::new(), None)
    );
    // Extra arguments keep the typed spaces while the parsed list is saved.
    tab.update(cx, |tab, cx| {
        tab.set_text(GamescopeText::ExtraArgs, "--expose-wayland ".into(), cx);
    });
    assert_eq!(draft(&tab, cx).extra_args, ["--expose-wayland"]);
    assert_eq!(
        tab.read_with(cx, |tab, _| tab.field(GamescopeText::ExtraArgs))
            .0,
        "--expose-wayland "
    );
}

#[gpui::test]
fn fullscreen_and_borderless_exclude_each_other(cx: &mut TestAppContext) {
    let fake = fake_with_gamescope();
    let (tabs, tab) = open(&fake, cx);
    tab.update(cx, |tab, cx| {
        tab.set_flag(GamescopeFlag::Fullscreen, true, cx);
    });
    assert!(draft(&tab, cx).fullscreen);
    tab.update(cx, |tab, cx| {
        tab.set_flag(GamescopeFlag::Borderless, true, cx);
    });
    let record = draft(&tab, cx);
    assert!(record.borderless && !record.fullscreen);
    flush(&tabs, cx);
    let last = saved(&fake).pop().expect("saved");
    assert!(last.borderless && !last.fullscreen);
}

#[gpui::test]
fn a_non_fsr_filter_clears_the_sharpness_which_only_fsr_takes(cx: &mut TestAppContext) {
    let fake = fake_with_gamescope();
    let (tabs, tab) = open(&fake, cx);
    tab.update(cx, |tab, cx| tab.set_text(SHARPNESS, "5".into(), cx));
    assert_eq!(draft(&tab, cx).fsr_sharpness, None, "inert without FSR");
    tab.update(cx, |tab, cx| {
        tab.choose_filter(Some(GamescopeFilter::Fsr), cx);
        tab.set_text(SHARPNESS, "5".into(), cx);
    });
    assert_eq!(draft(&tab, cx).fsr_sharpness, Some(5));
    tab.update(cx, |tab, cx| tab.set_text(SHARPNESS, "21".into(), cx));
    assert_eq!(
        tab.read_with(cx, |tab, _| tab.field(SHARPNESS)).1,
        Some(SHARPNESS_INVALID)
    );
    tab.update(cx, |tab, cx| {
        tab.choose_filter(Some(GamescopeFilter::Nis), cx);
    });
    let record = draft(&tab, cx);
    assert_eq!(record.upscale_filter, Some(GamescopeFilter::Nis));
    assert_eq!(record.fsr_sharpness, None);
    flush(&tabs, cx);
    assert_eq!(saved(&fake).pop(), Some(record));
}

#[gpui::test]
fn a_failed_capability_load_is_asked_again_for_the_next_profile(cx: &mut TestAppContext) {
    let fake = fake_with_gamescope();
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

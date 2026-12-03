//! The Trainer gamescope panel on the real editor: the derived config with
//! Classic's notice and hint, an edit that materializes the trainer's own
//! config and saves through the draft, keyboard reach over every control
//! ("Advanced" collapsed until Enter opens it),
//! and no panel for native launches.

use crosshook_view_model::launch::options::gamescope::GamescopeNumber;
use crosshook_view_model::launch::options::{
    GamescopeEdit, GamescopeFilter, GamescopeFlag, GamescopeRecord, GamescopeText,
};
use crosshook_view_model::profile::editor::{
    EditorSection, ProfileField, TRAINER_GAMESCOPE_DERIVED, TRAINER_GAMESCOPE_ENABLE_HINT,
};
use crosshook_widgets::focus::FocusId;
use gpui::{px, size, TestAppContext};

use super::support::{harness, leak, profile, Harness, Script};
use crate::bridge::{ProfileEditorIntent, ProfileEditorTestProfile};
use crate::screens::profiles::editor::trainer_gamescope::prefix;
use crate::screens::profiles::editor::ProfileEditorView;

/// A `proton_run` profile whose game launches under gamescope (fullscreen,
/// 60 fps) and whose trainer has no config of its own.
fn derived_profile() -> ProfileEditorTestProfile {
    let mut profile = profile("", "");
    profile.trainer.path = "/trainers/alpha.exe".to_owned();
    profile.launch.gamescope.enabled = true;
    profile.launch.gamescope.fullscreen = true;
    profile.launch.gamescope.frame_rate_limit = Some(60);
    profile
}

/// `suffix` under the panel's prefix.
fn id(suffix: &str) -> String {
    format!("{}.{suffix}", prefix())
}

/// Opens `profile` on the Trainer tab, tall enough for the whole panel.
fn open_trainer(cx: &mut TestAppContext, profile: ProfileEditorTestProfile) -> Harness {
    let h = harness(cx, Script::new(profile));
    cx.simulate_window_resize(h.window, size(px(960.0), px(3200.0)));
    h.open(cx);
    h.select(cx, EditorSection::Trainer);
    h.settle(cx, |cx| {
        h.read(cx, |view| !view.trainer_gamescope_gate().unavailable)
    });
    h
}

fn shown(h: &Harness, cx: &mut TestAppContext) -> GamescopeRecord {
    h.read(cx, |view| view.trainer_gamescope_display().config)
}

#[gpui::test]
fn the_derived_config_shows_with_the_notice_and_the_hint(cx: &mut TestAppContext) {
    let h = open_trainer(cx, derived_profile());
    let display = h.read(cx, ProfileEditorView::trainer_gamescope_display);
    assert!(display.from_game);
    assert!(display.config.enabled && !display.config.fullscreen);
    assert_eq!(display.config.frame_rate_limit, Some(60));

    assert!(h
        .drawn(cx, leak(format!("banner:{TRAINER_GAMESCOPE_DERIVED}")))
        .is_some());
    assert!(h.drawn(cx, TRAINER_GAMESCOPE_ENABLE_HINT).is_some());
    assert!(h
        .drawn(cx, leak(format!("checkbox-checked:{}", id("enabled"))))
        .is_some());
    assert!(h.drawn(cx, leak(id("body.enabled"))).is_some());
    assert!(
        h.drawn(cx, leak(id("session"))).is_none(),
        "the trainer never shows the session warning"
    );
    assert_eq!(h.log.borrow().capability_reads, 1, "asked once");
    h.sim.render(cx);
    assert_eq!(h.log.borrow().capability_reads, 1, "never per frame");
}

#[gpui::test]
fn an_edit_materializes_the_override_and_saves_through_the_draft(cx: &mut TestAppContext) {
    let h = open_trainer(cx, derived_profile());
    let fps = id(GamescopeText::Number(GamescopeNumber::FrameRateLimit).id());
    h.sim.click(cx, fps.clone());
    h.sim.tap_key(cx, "secondary-a");
    h.sim.tap_key(cx, "backspace");
    h.sim.type_text(cx, "30");
    h.sim.render(cx);

    let draft = h.read(cx, |view| view.editor().draft().trainer.gamescope.clone());
    assert!(draft.enabled, "the shown config became the trainer's own");
    assert_eq!(draft.frame_rate_limit, Some(30));
    assert!(!draft.fullscreen, "windowed, as derived");
    assert!(h.read(cx, |view| view
        .editor()
        .form()
        .is_dirty(ProfileField::TrainerGamescope)));
    assert!(!h.read(cx, |view| view.trainer_gamescope_display().from_game));
    assert!(
        h.drawn(cx, leak(format!("banner:{TRAINER_GAMESCOPE_DERIVED}")))
            .is_none(),
        "the notice goes with the derivation"
    );

    h.view
        .update(cx, |view, cx| view.send(ProfileEditorIntent::Save, cx));
    h.settle(cx, |_| h.log.borrow().saves == 1);
    let saved = h.log.borrow().saved.clone().expect("saved profile");
    let trainer = &saved.launch.trainer_gamescope;
    assert!(trainer.enabled && !trainer.fullscreen);
    assert_eq!(trainer.frame_rate_limit, Some(30));
    assert_eq!(
        saved.launch.gamescope.frame_rate_limit,
        Some(60),
        "game kept"
    );
}

#[gpui::test]
fn switching_a_derived_config_off_keeps_it_derived(cx: &mut TestAppContext) {
    let h = open_trainer(cx, derived_profile());
    let before = shown(&h, cx);
    h.view.update(cx, |view, cx| {
        view.apply_trainer_gamescope(GamescopeEdit::Enabled(false), cx);
    });
    h.sim.render(cx);
    // Classic writes the derived values switched off, then re-derives.
    let draft = h.read(cx, |view| view.editor().draft().trainer.gamescope.clone());
    assert_eq!(
        draft,
        GamescopeRecord {
            enabled: false,
            ..before.clone()
        }
    );
    assert_eq!(shown(&h, cx), before);
    assert!(h
        .drawn(cx, leak(format!("banner:{TRAINER_GAMESCOPE_DERIVED}")))
        .is_some());
}

#[gpui::test]
fn keyboard_navigation_reaches_every_control(cx: &mut TestAppContext) {
    let mut explicit = derived_profile();
    explicit.launch.trainer_gamescope.enabled = true;
    let h = open_trainer(cx, explicit);
    // The sharpness takes focus only under FSR.
    h.view.update(cx, |view, cx| {
        view.apply_trainer_gamescope(GamescopeEdit::Filter(Some(GamescopeFilter::Fsr)), cx);
    });
    let start = id("enabled");
    h.view.update(cx, |view, cx| {
        view.focus_when_ready(FocusId::from(start.clone()), cx);
    });
    h.sim.render(cx);
    h.sim.render(cx);
    assert_eq!(
        h.read(cx, |view| view.focused().map(|id| id.as_str().to_owned())),
        Some(start.clone())
    );
    let mut reached = vec![start];
    for _ in 0..40 {
        h.sim.tap_key(cx, "tab");
        h.sim.render(cx);
        if let Some(focused) = h.read(cx, |view| view.focused().map(|id| id.as_str().to_owned())) {
            reached.push(focused);
        }
    }
    let mut expected: Vec<String> = [
        "settings",
        "internal.preset",
        "output.preset",
        "upscale_filter",
        "advanced",
    ]
    .into_iter()
    .map(id)
    .collect();
    expected.extend(
        GamescopeNumber::ALL
            .into_iter()
            .map(|n| id(GamescopeText::Number(n).id())),
    );
    expected.extend(
        [
            GamescopeFlag::Fullscreen,
            GamescopeFlag::Borderless,
            GamescopeFlag::GrabCursor,
            GamescopeFlag::ForceGrabCursor,
            GamescopeFlag::Hdr,
        ]
        .map(|flag| id(flag.id())),
    );
    for control in &expected {
        assert!(
            reached.contains(control),
            "{control} not reached: {reached:?}"
        );
    }
    // "Advanced" starts collapsed (nothing in it is set): its controls are no Tab stops.
    let advanced = [
        id(GamescopeFlag::AllowNested.id()),
        id(GamescopeText::ExtraArgs.id()),
    ];
    for control in &advanced {
        assert!(
            !reached.contains(control),
            "{control} reached while collapsed"
        );
    }

    // Enter (the controller's A) on its header opens it and keeps focus there.
    let header = id("advanced");
    h.view.update(cx, |view, cx| {
        view.focus_when_ready(FocusId::from(header.clone()), cx);
    });
    h.sim.render(cx);
    h.sim.render(cx);
    h.sim.tap_key(cx, "enter");
    h.sim.render(cx);
    let focused = |h: &Harness, cx: &mut TestAppContext| {
        h.read(cx, |view| view.focused().map(|id| id.as_str().to_owned()))
    };
    assert_eq!(focused(&h, cx), Some(header));
    let mut opened = Vec::new();
    for _ in 0..3 {
        h.sim.tap_key(cx, "tab");
        h.sim.render(cx);
        opened.extend(focused(&h, cx));
    }
    for control in &advanced {
        assert!(
            opened.contains(control),
            "{control} not reached: {opened:?}"
        );
    }
}

#[gpui::test]
fn native_launches_have_no_trainer_gamescope_panel(cx: &mut TestAppContext) {
    let mut native = derived_profile();
    native.launch.method = "native".to_owned();
    let h = harness(cx, Script::new(native));
    h.open(cx);
    h.view.update(cx, |view, cx| {
        view.send(
            ProfileEditorIntent::SelectSection(EditorSection::Trainer),
            cx,
        );
    });
    h.sim.render(cx);
    assert_ne!(
        h.read(cx, |view| view.editor().section()),
        EditorSection::Trainer
    );
    assert!(h
        .drawn(cx, leak(format!("checkbox-checked:{}", id("enabled"))))
        .is_none());
    assert!(h.drawn(cx, TRAINER_GAMESCOPE_ENABLE_HINT).is_none());
    assert_eq!(h.log.borrow().capability_reads, 0, "nothing asked");
}

#[gpui::test]
fn a_failing_capability_read_is_not_repeated_per_frame(cx: &mut TestAppContext) {
    let h = harness(cx, Script::new(derived_profile()));
    h.log.borrow_mut().capabilities_fail = true;
    cx.simulate_window_resize(h.window, size(px(960.0), px(3200.0)));
    h.open(cx);
    h.select(cx, EditorSection::Trainer);
    for _ in 0..3 {
        cx.run_until_parked();
        h.sim.render(cx);
    }
    assert_eq!(h.log.borrow().capability_reads, 1, "never per frame");
    assert!(h.read(cx, |view| view.trainer_gamescope_gate().unavailable));
}

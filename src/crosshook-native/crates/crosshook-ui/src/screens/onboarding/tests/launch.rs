//! The Review stage's launch rows (YAN-2816): the bundled preset picker and the custom
//! environment variables, edited on the unsaved profile and stamped on it by the save (Classic
//! `OnboardingReviewStageBody.tsx` in create mode).

use crosshook_view_model::launch::options::{BundledPreset, EnvRowError};
use crosshook_view_model::onboarding::OnboardingWizard;
use crosshook_view_model::profile::editor::ProfileField;
use crosshook_view_model::profile::launch_draft::{PRESET_HELP, PRESET_HELP_EMPTY};
use crosshook_widgets::focus::FocusId;
use gpui::TestAppContext;

use super::super::launch::{ENV_ID, PRESET_ID};
use super::support::{rig, snapshot, Rig};

fn presets() -> Vec<BundledPreset> {
    vec![BundledPreset {
        preset_id: "nvidia_perf".into(),
        display_name: "NVIDIA performance".into(),
        vendor: "nvidia".into(),
        mode: "performance".into(),
        enabled_option_ids: vec!["nvapi".into(), "dlss_upgrade".into()],
    }]
}

/// A rig at the Review stage of a complete native draft, with `bundled` listed.
fn at_review(cx: &mut TestAppContext, bundled: Vec<BundledPreset>) -> Rig {
    let rig = rig(cx, false, move |port, _| {
        *port.immediate.borrow_mut() = Some(Ok(snapshot("10:00")));
        *port.bundled.borrow_mut() = bundled;
    });
    rig.open(cx, None);
    rig.fill_native(cx);
    rig.to_review(cx);
    rig
}

fn page(id: &str) -> FocusId {
    FocusId::new(id.to_owned())
}

/// Focuses the page control `id` (a launch row) and taps `key`.
fn tap(rig: &Rig, cx: &mut TestAppContext, id: &str, key: &str) {
    assert!(rig.focus(cx, &page(id)), "{id} can take focus");
    rig.sim.tap_key(cx, key);
    rig.sim.render(cx);
}

fn type_into(rig: &Rig, cx: &mut TestAppContext, id: &str, text: &str) {
    assert!(rig.focus(cx, &page(id)), "{id} can take focus");
    rig.sim.type_text(cx, text);
    rig.sim.render(cx);
}

/// Adds one environment row and types `key` and `value` into it.
fn add_env(rig: &Rig, cx: &mut TestAppContext, row: usize, key: &str, value: &str) {
    tap(rig, cx, &format!("{ENV_ID}.add"), "enter");
    type_into(rig, cx, &format!("{ENV_ID}.{row}.key"), key);
    type_into(rig, cx, &format!("{ENV_ID}.{row}.value"), value);
}

fn last_saved(rig: &Rig) -> crate::bridge::ProfileEditorTestProfile {
    rig.editor
        .saved_profiles
        .borrow()
        .last()
        .cloned()
        .expect("a save was asked")
}

#[gpui::test]
fn the_chosen_preset_and_env_vars_reach_the_created_profile(cx: &mut TestAppContext) {
    let rig = at_review(cx, presets());
    assert!(rig.drawn(cx, "onboarding.launch"));
    assert_eq!(rig.vm(cx, |vm| vm.launch().preset_help()), PRESET_HELP);
    // Pick the built-in preset from the keyboard: open the list, take the first option.
    tap(&rig, cx, PRESET_ID, "enter");
    rig.sim.tap_key(cx, "enter");
    rig.sim.render(cx);
    assert_eq!(
        rig.vm(cx, |vm| vm.launch().launch().active_preset.clone()),
        "bundled/nvidia_perf"
    );
    add_env(&rig, cx, 0, "DXVK_HUD", "1");

    rig.press(cx, "save");
    assert_eq!(*rig.closed.borrow(), [Some("My Game".to_owned())]);
    let launch = last_saved(&rig).launch;
    assert_eq!(launch.active_preset, "bundled/nvidia_perf");
    assert_eq!(
        launch.optimizations.enabled_option_ids,
        ["nvapi", "dlss_upgrade"]
    );
    assert_eq!(
        launch.presets["bundled/nvidia_perf"].enabled_option_ids,
        ["nvapi", "dlss_upgrade"]
    );
    assert_eq!(
        launch.custom_env_vars.get("DXVK_HUD").map(String::as_str),
        Some("1")
    );
}

#[gpui::test]
fn an_untouched_launch_draft_saves_the_profile_unchanged(cx: &mut TestAppContext) {
    let rig = at_review(cx, presets());
    rig.press(cx, "save");
    let launch = last_saved(&rig).launch;
    assert!(
        launch.active_preset.is_empty(),
        "the writer's default preset applies"
    );
    assert!(launch.presets.is_empty());
    assert!(launch.custom_env_vars.is_empty());
}

#[gpui::test]
fn without_presets_the_picker_is_locked_with_classic_help(cx: &mut TestAppContext) {
    let rig = at_review(cx, Vec::new());
    assert!(rig.vm(cx, OnboardingWizard::preset_locked));
    assert_eq!(
        rig.vm(cx, |vm| vm.launch().preset_help()),
        PRESET_HELP_EMPTY
    );
    assert!(
        !rig.focus(cx, &page(PRESET_ID)),
        "a disabled select is no Tab stop"
    );
    // The environment table still works.
    tap(&rig, cx, &format!("{ENV_ID}.add"), "enter");
    assert_eq!(rig.vm(cx, |vm| vm.launch().env().rows.len()), 1);
}

#[gpui::test]
fn a_reserved_key_shows_its_error_and_is_never_saved(cx: &mut TestAppContext) {
    let rig = at_review(cx, Vec::new());
    add_env(&rig, cx, 0, "LD_PRELOAD", "/tmp/evil.so");
    let error = rig.vm(cx, |vm| {
        vm.launch().env().row_errors()[0].map(EnvRowError::message)
    });
    assert_eq!(
        error,
        Some("This key is managed by CrossHook runtime and cannot be overridden.")
    );
    rig.press(cx, "save");
    let launch = last_saved(&rig).launch;
    assert!(!launch.custom_env_vars.contains_key("LD_PRELOAD"));
}

#[gpui::test]
fn removing_a_row_drops_it_from_the_draft(cx: &mut TestAppContext) {
    let rig = at_review(cx, Vec::new());
    add_env(&rig, cx, 0, "DXVK_HUD", "1");
    add_env(&rig, cx, 1, "PROTON_LOG", "1");
    tap(&rig, cx, &format!("{ENV_ID}.0.remove"), "enter");
    let record = rig.vm(cx, |vm| vm.launch().launch().custom_env_vars.clone());
    assert_eq!(
        record.keys().map(String::as_str).collect::<Vec<_>>(),
        ["PROTON_LOG"]
    );
}

#[gpui::test]
fn a_refused_create_keeps_the_launch_draft_for_the_retry(cx: &mut TestAppContext) {
    let rig = at_review(cx, presets());
    tap(&rig, cx, PRESET_ID, "enter");
    rig.sim.tap_key(cx, "enter");
    rig.sim.render(cx);
    add_env(&rig, cx, 0, "DXVK_HUD", "1");
    // Another writer took the name after the wizard read the names: the create refuses it.
    rig.editor.names.borrow_mut().push("My Game".to_owned());
    rig.press(cx, "save");
    for _ in 0..3 {
        rig.sim.render(cx);
    }
    assert!(rig.closed.borrow().is_empty(), "the wizard stays open");
    assert!(rig.vm(cx, |vm| vm.banner().is_some()));
    assert_eq!(
        rig.vm(cx, |vm| vm.launch().launch().active_preset.clone()),
        "bundled/nvidia_perf",
        "the launch draft survives the refusal"
    );

    // The refusal took the wizard to the name; rename and come back.
    rig.fill(cx, ProfileField::ProfileName, "My Game 2");
    rig.to_review(cx);
    assert_eq!(
        rig.vm(cx, |vm| vm.launch().env().rows.len()),
        1,
        "the table kept its row across the stages"
    );
    rig.press(cx, "save");
    assert_eq!(*rig.closed.borrow(), [Some("My Game 2".to_owned())]);
    let launch = last_saved(&rig).launch;
    assert_eq!(launch.active_preset, "bundled/nvidia_perf");
    assert_eq!(
        launch.custom_env_vars.get("DXVK_HUD").map(String::as_str),
        Some("1")
    );
}

#[gpui::test]
fn a_launch_edit_counts_as_input_for_skip_setup(cx: &mut TestAppContext) {
    let rig = rig(cx, false, |port, _| {
        *port.immediate.borrow_mut() = Some(Ok(snapshot("10:00")));
    });
    rig.open(cx, None);
    rig.window(cx, |h, _, cx| {
        h.wizard.update(cx, |wizard, cx| {
            wizard.send_launch(
                crosshook_view_model::profile::launch_draft::LaunchDraftIntent::Env(
                    crosshook_view_model::launch::options::EnvDraftIntent::AddRow,
                ),
                cx,
            );
        });
    });
    rig.sim.render(cx);
    rig.press(cx, "skip");
    assert_eq!(rig.depth(cx), 2, "Skip Setup asks first");
    assert!(rig.closed.borrow().is_empty());
}

#[gpui::test]
fn tab_reaches_the_preset_then_the_env_table_before_the_required_rows(cx: &mut TestAppContext) {
    let rig = at_review(cx, presets());
    assert!(rig.focus(cx, &page(PRESET_ID)));
    let first_row = rig.id(cx, "field.profile-name");
    let mut walk = Vec::new();
    for _ in 0..4 {
        rig.sim.tap_key(cx, "tab");
        rig.sim.render(cx);
        walk.extend(rig.focused(cx));
    }
    let at = |id: &str| walk.iter().position(|each| each == id);
    let add = at(&format!("{ENV_ID}.add")).unwrap_or_else(|| panic!("env add: {walk:?}"));
    let row = at(first_row.as_str()).unwrap_or_else(|| panic!("required row: {walk:?}"));
    assert!(add < row, "{walk:?}");
}

#[gpui::test]
fn the_launch_rows_are_named_and_described_and_the_review_audits_clean(cx: &mut TestAppContext) {
    use crate::screens::a11y_names::{assert_all_named, audit, named, recorded};
    use crosshook_widgets::a11y::snapshot;
    use gpui::{accesskit, VisualTestContext};

    cx.update(|cx| cx.set_global(snapshot::Recorder::default()));
    let rig = at_review(cx, presets());
    tap(&rig, cx, &format!("{ENV_ID}.add"), "enter");
    rig.window(cx, |_, window, cx| {
        snapshot::clear(cx);
        window.refresh();
    });
    rig.sim.render(cx);

    let mut vcx = VisualTestContext::from_window(rig.sim.window(), cx);
    audit(&mut vcx, None).assert_clean();
    let nodes = recorded(&mut vcx);
    assert_eq!(
        named(&nodes, PRESET_ID),
        (accesskit::Role::ComboBox, "Preset".to_owned())
    );
    assert!(assert_all_named(&nodes, ENV_ID) >= 3, "{nodes:?}");
    let description = vcx.update(|_, cx| {
        let (update, keys) = snapshot::tree(cx);
        let (_, id) = keys
            .iter()
            .find(|(key, _)| key == PRESET_ID)
            .expect("the preset select is recorded");
        update
            .nodes
            .iter()
            .find(|(key, _)| key == id)
            .and_then(|(_, node)| node.description().map(str::to_owned))
    });
    assert_eq!(description.as_deref(), Some(PRESET_HELP));
}

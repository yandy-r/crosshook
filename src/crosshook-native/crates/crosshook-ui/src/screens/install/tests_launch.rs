//! The Install form's launch preset picker and custom environment variables
//! (YAN-3041): both reach the review's saved profile, and Reset clears them
//! (Classic `WizardPresetPicker`, `CustomEnvironmentVariablesSection`).

use crosshook_view_model::install::launch_draft::{PRESET_HELP, PRESET_HELP_EMPTY};
use crosshook_view_model::install::{InstallIntent, InstallStep};
use crosshook_view_model::launch::options::{BundledPreset, EnvRowError};
use crosshook_widgets::focus::FocusId;
use gpui::TestAppContext;

use super::launch_rows::{ENV_ID, PRESET_ID};
use super::tests_install::installed;
use super::tests_support::*;

fn presets() -> Vec<BundledPreset> {
    vec![BundledPreset {
        preset_id: "nvidia_perf".into(),
        display_name: "NVIDIA performance".into(),
        vendor: "nvidia".into(),
        mode: "performance".into(),
        enabled_option_ids: vec!["nvapi".into(), "dlss_upgrade".into()],
    }]
}

fn with_presets() -> InstallFake {
    let install = InstallFake::default();
    install.0.borrow_mut().bundled_presets = presets();
    install
}

impl Opened<'_> {
    fn focus_id(&mut self, id: &str) -> bool {
        let target = FocusId::from(id.to_owned());
        let done = self.shell.update_in(self.cx, |shell, window, cx| {
            shell.focus_control(&target, window, cx)
        });
        self.cx.run_until_parked();
        done
    }

    fn type_into(&mut self, id: &str, text: &str) {
        assert!(self.focus_id(id), "{id} is drawn");
        self.cx.simulate_input(text);
        self.cx.run_until_parked();
    }

    fn launch_help(&self) -> &'static str {
        self.screen
            .read_with(self.cx, |screen, _| screen.install_launch().preset_help())
    }
}

#[gpui::test]
fn without_presets_the_picker_is_disabled_and_says_so(cx: &mut TestAppContext) {
    let mut o = open(
        cx,
        InstallFake::default(),
        UpdateFake::default(),
        ReviewFake::default(),
    );
    o.step(InstallStep::InstallerReview);
    assert_eq!(o.launch_help(), PRESET_HELP_EMPTY);
    assert!(!o.focus_id(PRESET_ID), "a disabled select is no Tab stop");
}

#[gpui::test]
fn the_preset_and_env_vars_reach_the_saved_profile(cx: &mut TestAppContext) {
    let mut o = open(
        cx,
        with_presets(),
        UpdateFake::default(),
        ReviewFake::default(),
    );
    o.step(InstallStep::InstallerReview);
    assert_eq!(o.launch_help(), PRESET_HELP);
    // Pick the built-in preset from the keyboard.
    assert!(o.focus_id(PRESET_ID));
    o.key("enter");
    o.key("enter");
    let active = o.screen.read_with(o.cx, |screen, _| {
        screen.install_launch().launch().active_preset.clone()
    });
    assert_eq!(active, "bundled/nvidia_perf");
    // Add one environment variable.
    assert!(o.focus_id(&format!("{ENV_ID}.add")));
    o.key("enter");
    o.type_into(&format!("{ENV_ID}.0.key"), "DXVK_HUD");
    o.type_into(&format!("{ENV_ID}.0.value"), "1");

    o.fill();
    o.start();
    o.install.finish(0, Some(Ok(installed("game"))));
    o.cx.run_until_parked();
    assert!(o.review_open());
    o.key("enter");
    let profiles = o.review.0.borrow().profiles.clone();
    assert_eq!(profiles.len(), 1);
    let launch = &profiles[0].game_profile().launch;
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
fn a_reserved_key_shows_its_error_and_is_not_saved(cx: &mut TestAppContext) {
    let mut o = open(
        cx,
        InstallFake::default(),
        UpdateFake::default(),
        ReviewFake::default(),
    );
    o.step(InstallStep::InstallerReview);
    assert!(o.focus_id(&format!("{ENV_ID}.add")));
    o.key("enter");
    o.type_into(&format!("{ENV_ID}.0.key"), "WINEPREFIX");
    o.type_into(&format!("{ENV_ID}.0.value"), "/tmp/pfx");
    let (record, error) = o.screen.read_with(o.cx, |screen, _| {
        let launch = screen.install_launch();
        (
            launch.launch().custom_env_vars.clone(),
            launch.env().row_errors()[0].map(EnvRowError::message),
        )
    });
    // Typing writes each valid prefix of the key (as Classic does); the
    // reserved key itself never reaches the record.
    assert!(!record.contains_key("WINEPREFIX"));
    assert_eq!(
        error,
        Some("This key is managed by CrossHook runtime and cannot be overridden.")
    );
}

#[gpui::test]
fn reset_clears_the_preset_and_the_env_table(cx: &mut TestAppContext) {
    let mut o = open(
        cx,
        with_presets(),
        UpdateFake::default(),
        ReviewFake::default(),
    );
    o.step(InstallStep::InstallerReview);
    assert!(o.focus_id(PRESET_ID));
    o.key("enter");
    o.key("enter");
    assert!(o.focus_id(&format!("{ENV_ID}.add")));
    o.key("enter");
    o.send_install(InstallIntent::Reset);
    o.screen.read_with(o.cx, |screen, _| {
        let launch = screen.install_launch();
        assert!(launch.launch().active_preset.is_empty());
        assert!(launch.env().rows.is_empty());
    });
}

#[gpui::test]
fn tab_reaches_the_enabled_preset_then_the_env_table_after_the_installer(cx: &mut TestAppContext) {
    let mut o = open(
        cx,
        with_presets(),
        UpdateFake::default(),
        ReviewFake::default(),
    );
    o.step(InstallStep::InstallerReview);
    let installer = format!(
        "{}{}",
        super::INSTALL_PREFIX,
        crosshook_view_model::install::InstallField::InstallerPath.id()
    );
    assert!(o.focus_id(&installer));
    let mut walk = Vec::new();
    for _ in 0..4 {
        o.key("tab");
        walk.extend(o.focused());
    }
    let at = |id: &str| walk.iter().position(|each| each == id);
    let preset = at(PRESET_ID).unwrap_or_else(|| panic!("preset not reached: {walk:?}"));
    let add =
        at(&format!("{ENV_ID}.add")).unwrap_or_else(|| panic!("env add not reached: {walk:?}"));
    assert!(preset < add, "{walk:?}");
}

#[gpui::test]
fn removing_a_middle_env_row_keeps_the_others(cx: &mut TestAppContext) {
    let mut o = open(
        cx,
        InstallFake::default(),
        UpdateFake::default(),
        ReviewFake::default(),
    );
    o.step(InstallStep::InstallerReview);
    for (row, key) in ["A_ONE", "B_TWO", "C_THREE"].into_iter().enumerate() {
        assert!(o.focus_id(&format!("{ENV_ID}.add")));
        o.key("enter");
        o.type_into(&format!("{ENV_ID}.{row}.key"), key);
        o.type_into(&format!("{ENV_ID}.{row}.value"), "1");
    }
    assert!(o.focus_id(&format!("{ENV_ID}.1.remove")));
    o.key("enter");
    let keys: Vec<String> = o.screen.read_with(o.cx, |screen, _| {
        screen
            .install_launch()
            .launch()
            .custom_env_vars
            .keys()
            .cloned()
            .collect()
    });
    assert_eq!(keys, ["A_ONE", "C_THREE"]);
}

#[gpui::test]
fn a_launch_edit_during_save_supersedes_its_late_completion(cx: &mut TestAppContext) {
    let mut o = open(
        cx,
        with_presets(),
        UpdateFake::default(),
        ReviewFake::default(),
    );
    o.step(InstallStep::InstallerReview);
    o.review.0.borrow_mut().hold = true;
    o.fill();
    o.start();
    o.install.finish(0, Some(Ok(installed("game"))));
    o.cx.run_until_parked();
    o.key("enter");
    assert_eq!(o.review.calls(), ["save:game"]);
    // Change the preset while the save is in flight.
    o.screen.update(o.cx, |screen, cx| {
        screen.send_launch(
            crosshook_view_model::install::launch_draft::InstallLaunchIntent::ChoosePreset(
                "bundled/nvidia_perf".into(),
            ),
            cx,
        );
    });
    o.review.resolve(0);
    o.cx.run_until_parked();
    assert!(
        o.review_open(),
        "the superseded save must not close the review with a newer launch draft"
    );
    o.screen
        .update(o.cx, super::InstallScreen::save_review_for_test);
    o.review.resolve(1);
    o.cx.run_until_parked();
    assert!(!o.review_open());
    let profiles = o.review.0.borrow().profiles.clone();
    assert_eq!(
        profiles.last().unwrap().game_profile().launch.active_preset,
        "bundled/nvidia_perf"
    );
}

//! Install launch draft flows (Classic `InstallGamePanel` preset handlers,
//! `WizardPresetPicker` and the install env table).

use super::*;
use crate::error::ServiceErrorKind;
use crate::launch::options::EnvRowId;
use crate::testing::Script;

fn preset(id: &str, name: &str, ids: &[&str]) -> BundledPreset {
    BundledPreset {
        preset_id: id.into(),
        display_name: name.into(),
        vendor: "nvidia".into(),
        mode: "performance".into(),
        enabled_option_ids: ids.iter().map(|s| (*s).to_owned()).collect(),
    }
}

fn loaded() -> InstallLaunchModel {
    let mut model = InstallLaunchModel::new();
    model.reduce(InstallLaunchIntent::BundledLoaded(Ok(vec![
        preset(
            "nvidia_perf",
            "NVIDIA performance",
            &["dlss_upgrade", "nvapi"],
        ),
        preset("amd_perf", "AMD performance", &["fsr"]),
    ])));
    model
}

#[test]
fn mount_loads_the_bundled_catalog_and_a_failure_leaves_it_empty() {
    let mut model = InstallLaunchModel::new();
    assert_eq!(
        model.reduce(InstallLaunchIntent::Mount),
        vec![InstallLaunchEffect::LoadBundledPresets]
    );
    assert!(model.preset_menu().is_empty());
    assert_eq!(model.preset_help(), PRESET_HELP_EMPTY);
    model.reduce(InstallLaunchIntent::BundledLoaded(Err(ServiceError::new(
        ServiceErrorKind::Io,
        "metadata unavailable",
    ))));
    assert!(model.preset_menu().is_empty());
    let model = loaded();
    assert_eq!(model.preset_help(), PRESET_HELP);
    let menu = model.preset_menu();
    assert_eq!(menu.groups.len(), 1);
    assert_eq!(menu.groups[0].label, "Built-in");
    assert_eq!(menu.groups[0].options[0].value, "bundled/nvidia_perf");
    assert_eq!(menu.groups[0].options[0].label, "NVIDIA performance");
    assert_eq!(menu.value, None);
    assert_eq!(
        menu.flat_options(),
        [
            (
                "bundled/nvidia_perf".to_owned(),
                "NVIDIA performance · Built-in".to_owned()
            ),
            (
                "bundled/amd_perf".to_owned(),
                "AMD performance · Built-in".to_owned()
            ),
        ]
    );
}

#[test]
fn choosing_a_built_in_preset_sets_ids_the_preset_entry_and_the_active_key() {
    let mut model = loaded();
    model.reduce(InstallLaunchIntent::ChoosePreset(
        "bundled/nvidia_perf".into(),
    ));
    let launch = model.launch();
    assert_eq!(launch.active_preset, "bundled/nvidia_perf");
    assert_eq!(launch.enabled_option_ids, ["dlss_upgrade", "nvapi"]);
    assert_eq!(
        launch.presets.get("bundled/nvidia_perf").map(Vec::as_slice),
        Some(["dlss_upgrade".to_owned(), "nvapi".to_owned()].as_slice())
    );
    // The bundled key is selected but never listed under "Saved".
    let menu = model.preset_menu();
    assert_eq!(menu.value.as_deref(), Some("bundled/nvidia_perf"));
    assert_eq!(menu.groups.len(), 1);
    // Switching presets replaces the ids and keeps both entries.
    model.reduce(InstallLaunchIntent::ChoosePreset("bundled/amd_perf".into()));
    assert_eq!(model.launch().enabled_option_ids, ["fsr"]);
    assert_eq!(model.launch().presets.len(), 2);
}

#[test]
fn a_saved_preset_switches_only_when_the_draft_has_it() {
    let mut model = loaded();
    // A fresh draft has no saved presets: picking one is a no-op.
    model.reduce(InstallLaunchIntent::ChoosePreset("My tweaks".into()));
    assert_eq!(model.launch(), &InstallLaunch::default());
    // A bundled key the catalog lost is treated as a saved name.
    model
        .launch
        .presets
        .insert("My tweaks".into(), vec!["dxvk_async".into()]);
    model.reduce(InstallLaunchIntent::ChoosePreset("  My tweaks ".into()));
    assert_eq!(model.launch().active_preset, "My tweaks");
    assert_eq!(model.launch().enabled_option_ids, ["dxvk_async"]);
    let menu = model.preset_menu();
    assert_eq!(menu.groups[1].label, "Saved");
    assert_eq!(menu.value.as_deref(), Some("My tweaks"));
    model.reduce(InstallLaunchIntent::ChoosePreset("bundled/retired".into()));
    assert_eq!(model.launch().active_preset, "My tweaks");
    model.reduce(InstallLaunchIntent::ChoosePreset("   ".into()));
    assert_eq!(model.launch().active_preset, "My tweaks");
}

#[test]
fn only_a_valid_table_writes_the_custom_env_vars() {
    let _ = Script::new(InstallLaunchModel::new())
        .step(InstallLaunchIntent::Env(EnvDraftIntent::AddRow), [])
        .step(
            InstallLaunchIntent::Env(EnvDraftIntent::SetKey {
                id: EnvRowId(0),
                key: "DXVK_HUD".into(),
            }),
            [],
        )
        .step(
            InstallLaunchIntent::Env(EnvDraftIntent::SetValue {
                id: EnvRowId(0),
                value: "1".into(),
            }),
            [],
        )
        .assert_state(|model| {
            assert_eq!(
                model
                    .launch()
                    .custom_env_vars
                    .get("DXVK_HUD")
                    .map(String::as_str),
                Some("1")
            );
        })
        // A reserved key makes the table invalid: the last valid record stays.
        .step(
            InstallLaunchIntent::Env(EnvDraftIntent::SetKey {
                id: EnvRowId(0),
                key: "WINEPREFIX".into(),
            }),
            [],
        )
        .assert_state(|model| {
            assert!(model.env().row_errors()[0].is_some());
            assert_eq!(
                model
                    .launch()
                    .custom_env_vars
                    .get("DXVK_HUD")
                    .map(String::as_str),
                Some("1")
            );
        })
        .step(
            InstallLaunchIntent::Env(EnvDraftIntent::RemoveRow(EnvRowId(0))),
            [],
        )
        .assert_state(|model| assert!(model.launch().custom_env_vars.is_empty()));
}

#[test]
fn reset_clears_the_draft_but_keeps_the_catalog() {
    let mut model = loaded();
    model.reduce(InstallLaunchIntent::ChoosePreset(
        "bundled/nvidia_perf".into(),
    ));
    model.reduce(InstallLaunchIntent::Env(EnvDraftIntent::AddRow));
    model.reduce(InstallLaunchIntent::Reset);
    assert_eq!(model.launch(), &InstallLaunch::default());
    assert!(model.env().rows.is_empty());
    assert!(!model.preset_menu().is_empty());
}

//! The Review stage's launch draft (YAN-2816): the bundled preset picker and
//! the custom environment variables, edited before the first save (Classic
//! `OnboardingWizard.tsx` create mode, `WizardPresetPicker.tsx`).

use super::*;
use crate::error::ServiceErrorKind;
use crate::launch::options::environment::{EnvDraftIntent, EnvRowId};
use crate::launch::options::BundledPreset;
use crate::launch::LaunchMethod::ProtonRun;
use crate::profile::launch_draft::{PRESET_HELP, PRESET_HELP_EMPTY};
use crate::testing::Script;
use crate::ServiceError;
use OnboardingEffect as E;
use OnboardingIntent as I;
use OnboardingStage as S;

fn preset(id: &str, name: &str, ids: &[&str]) -> BundledPreset {
    BundledPreset {
        preset_id: id.into(),
        display_name: name.into(),
        vendor: "nvidia".into(),
        mode: "performance".into(),
        enabled_option_ids: ids.iter().map(|s| (*s).to_owned()).collect(),
    }
}

fn catalog() -> I {
    I::Launch(LaunchDraftIntent::BundledLoaded(Ok(vec![
        preset("nvidia_perf", "NVIDIA performance", &["nvapi", "dlss"]),
        preset("amd_perf", "AMD performance", &["fsr"]),
    ])))
}

fn env(intent: EnvDraftIntent) -> I {
    I::Launch(LaunchDraftIntent::Env(intent))
}

/// Open, mount the launch draft, load the catalog and walk to the Review stage.
fn at_review() -> Script<OnboardingWizard> {
    let mut script = Script::new(OnboardingWizard::default())
        .step(
            I::Open { seed: None },
            [
                E::LoadCachedSnapshot {
                    request: RequestId(1),
                },
                E::CheckReadiness {
                    request: RequestId(1),
                },
            ],
        )
        .step(I::Launch(LaunchDraftIntent::Mount), [E::LoadBundledPresets])
        .step(catalog(), []);
    for _ in 0..4 {
        script = script.step(I::Next { method: ProtonRun }, []);
    }
    script.assert_state(|w| assert_eq!(w.stage(), S::Review))
}

fn save() -> I {
    I::Save {
        name: "Game".into(),
        existing_names: Vec::new(),
        ready: true,
    }
}

#[test]
fn mount_asks_for_the_bundled_catalog_and_the_picker_unlocks_once_listed() {
    let _ = Script::new(OnboardingWizard::default())
        .step(
            I::Open { seed: None },
            [
                E::LoadCachedSnapshot {
                    request: RequestId(1),
                },
                E::CheckReadiness {
                    request: RequestId(1),
                },
            ],
        )
        .assert_state(|w| {
            assert!(w.preset_locked(), "nothing listed yet");
            assert_eq!(w.launch().preset_help(), PRESET_HELP_EMPTY);
            assert!(!w.has_launch_input());
        })
        .step(I::Launch(LaunchDraftIntent::Mount), [E::LoadBundledPresets])
        .step(catalog(), [])
        .assert_state(|w| {
            assert!(!w.preset_locked());
            assert_eq!(w.launch().preset_help(), PRESET_HELP);
            let menu = w.launch().preset_menu();
            assert_eq!(
                menu.flat_options()
                    .into_iter()
                    .map(|(value, _)| value)
                    .collect::<Vec<_>>(),
                ["bundled/nvidia_perf", "bundled/amd_perf"]
            );
            assert_eq!(menu.value, None);
        });
}

#[test]
fn a_failed_catalog_keeps_the_picker_locked_with_classic_help() {
    let _ = Script::new(OnboardingWizard::default())
        .step(
            I::Open { seed: None },
            [
                E::LoadCachedSnapshot {
                    request: RequestId(1),
                },
                E::CheckReadiness {
                    request: RequestId(1),
                },
            ],
        )
        .step(
            I::Launch(LaunchDraftIntent::BundledLoaded(Err(ServiceError::new(
                ServiceErrorKind::Unavailable,
                "metadata store is unavailable",
            )))),
            [],
        )
        .assert_state(|w| {
            assert!(w.preset_locked());
            assert_eq!(w.launch().preset_help(), PRESET_HELP_EMPTY);
        });
}

#[test]
fn choosing_a_bundled_preset_fills_the_draft_like_classic_create_mode() {
    let _ = at_review()
        .step(
            I::Launch(LaunchDraftIntent::ChoosePreset(
                "bundled/nvidia_perf".into(),
            )),
            [],
        )
        .assert_state(|w| {
            let launch = w.launch().launch();
            assert_eq!(launch.active_preset, "bundled/nvidia_perf");
            assert_eq!(launch.enabled_option_ids, ["nvapi", "dlss"]);
            assert_eq!(
                launch.presets.get("bundled/nvidia_perf").map(Vec::as_slice),
                Some(["nvapi".to_owned(), "dlss".to_owned()].as_slice())
            );
            assert_eq!(
                w.launch().preset_menu().value.as_deref(),
                Some("bundled/nvidia_perf")
            );
            assert!(w.has_launch_input());
        });
}

#[test]
fn environment_rows_edit_the_draft_and_a_reserved_key_keeps_the_last_valid_record() {
    let _ = at_review()
        .step(env(EnvDraftIntent::AddRow), [])
        .assert_state(|w| {
            assert!(w.has_launch_input(), "a blank row counts as input");
            assert!(w.launch().launch().custom_env_vars.is_empty());
        })
        .step(
            env(EnvDraftIntent::SetKey {
                id: EnvRowId(0),
                key: "DXVK_HUD".into(),
            }),
            [],
        )
        .step(
            env(EnvDraftIntent::SetValue {
                id: EnvRowId(0),
                value: "1".into(),
            }),
            [],
        )
        .assert_state(|w| {
            assert_eq!(w.launch().launch().custom_env_vars["DXVK_HUD"], "1");
        })
        .step(env(EnvDraftIntent::AddRow), [])
        .step(
            env(EnvDraftIntent::SetKey {
                id: EnvRowId(1),
                key: "LD_PRELOAD".into(),
            }),
            [],
        )
        .assert_state(|w| {
            assert!(w.launch().env().has_errors());
            assert!(w.launch().env().row_error(EnvRowId(1)).is_some());
            let record = &w.launch().launch().custom_env_vars;
            assert_eq!(record.len(), 1, "the reserved key is never stamped");
            assert!(!record.contains_key("LD_PRELOAD"));
        })
        .step(env(EnvDraftIntent::RemoveRow(EnvRowId(1))), [])
        .step(env(EnvDraftIntent::RemoveRow(EnvRowId(0))), [])
        .assert_state(|w| {
            assert!(w.launch().launch().custom_env_vars.is_empty());
            assert!(!w.has_launch_input());
        });
}

#[test]
fn edits_are_ignored_while_saving_but_the_catalog_answer_still_lands() {
    let _ = at_review()
        .step(
            save(),
            [E::SaveDraft {
                name: "Game".into(),
            }],
        )
        .assert_state(|w| assert!(w.preset_locked(), "locked while saving"))
        .step(
            I::Launch(LaunchDraftIntent::ChoosePreset("bundled/amd_perf".into())),
            [],
        )
        .step(env(EnvDraftIntent::AddRow), [])
        .assert_state(|w| assert!(!w.has_launch_input()))
        .step(
            I::Launch(LaunchDraftIntent::BundledLoaded(Ok(vec![preset(
                "solo",
                "Solo",
                &["x"],
            )]))),
            [],
        )
        .assert_state(|w| {
            assert_eq!(w.launch().preset_menu().flat_options().len(), 1);
        });
}

#[test]
fn a_launch_edit_clears_the_save_error_banner() {
    let _ = at_review()
        .step(
            save(),
            [E::SaveDraft {
                name: "Game".into(),
            }],
        )
        .step(
            I::SaveFinished(Err(ServiceError::new(
                ServiceErrorKind::Internal,
                "write failed",
            ))),
            [],
        )
        .assert_state(|w| assert_eq!(w.banner(), Some("write failed")))
        .step(
            I::Launch(LaunchDraftIntent::ChoosePreset("bundled/amd_perf".into())),
            [],
        )
        .assert_state(|w| assert_eq!(w.banner(), None));
}

#[test]
fn open_and_abandon_reset_the_launch_draft() {
    let script = at_review().step(
        I::Launch(LaunchDraftIntent::ChoosePreset("bundled/amd_perf".into())),
        [],
    );
    let _ = script
        .step(I::Abandon, [])
        .assert_state(|w| {
            assert!(!w.has_launch_input());
            assert!(w.preset_locked(), "the catalog goes with the opening");
        })
        .step(
            I::Open { seed: None },
            [
                E::LoadCachedSnapshot {
                    request: RequestId(2),
                },
                E::CheckReadiness {
                    request: RequestId(2),
                },
            ],
        )
        .assert_state(|w| assert!(!w.has_launch_input()));
}

#[test]
fn a_catalog_answer_after_the_wizard_closed_is_ignored() {
    let _ = at_review()
        .step(I::Abandon, [])
        .step(catalog(), [])
        .assert_state(|w| assert!(w.launch().preset_menu().is_empty()));
}

#[test]
fn a_late_catalog_failure_never_empties_a_listed_catalog() {
    let _ = at_review()
        .step(
            I::Launch(LaunchDraftIntent::BundledLoaded(Err(ServiceError::new(
                ServiceErrorKind::Unavailable,
                "metadata store is unavailable",
            )))),
            [],
        )
        .assert_state(|w| {
            assert_eq!(w.launch().preset_menu().flat_options().len(), 2);
            assert!(!w.preset_locked());
        });
}

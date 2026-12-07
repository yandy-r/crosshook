//! `SaveWithLaunch`: a new profile's save carries the launch draft edited
//! before the first save; a saved profile ignores it.

use super::*;
use crate::profile::launch_draft::LaunchDraft;

fn launch() -> LaunchDraft {
    LaunchDraft {
        active_preset: "bundled/nvidia_perf".to_owned(),
        enabled_option_ids: vec!["nvapi".to_owned()],
        presets: [("bundled/nvidia_perf".to_owned(), vec!["nvapi".to_owned()])].into(),
        custom_env_vars: [("DXVK_HUD".to_owned(), "1".to_owned())].into(),
    }
}

fn save_effect(
    name: &str,
    draft: ProfileDraft,
    is_new: bool,
    launch: Option<LaunchDraft>,
) -> Effect {
    Effect::Save {
        id: crate::SubmitId::nth(1),
        request: Box::new(SaveProfileRequest {
            name: name.to_owned(),
            base: 7,
            draft,
            is_new,
            launch,
        }),
    }
}

#[test]
fn a_new_profile_save_carries_the_launch_draft() {
    let mut draft = ProfileDraft::default();
    draft.identity.name = "Gamma".to_owned();
    draft.identity.executable_path = "/g/gamma.exe".to_owned();
    draft.runtime.working_directory = "/g".to_owned();
    let _ = Script::new(Editor::default())
        .step(
            Intent::Open(OpenTarget::New),
            [Effect::CreateProfile { request: rid(1) }],
        )
        .step(
            Intent::Loaded {
                request: rid(1),
                result: loaded(None, ProfileDraft::default()),
            },
            [],
        )
        .step(text(ProfileField::ProfileName, "Gamma"), [])
        .step(text(ProfileField::ExecutablePath, "/g/gamma.exe"), [])
        .step(
            Intent::SaveWithLaunch(Box::new(launch())),
            [save_effect("Gamma", draft, true, Some(launch()))],
        )
        .assert_state(|e| assert!(e.is_saving()));
}

#[test]
fn a_saved_profile_ignores_the_launch_draft() {
    let mut draft = saved_draft();
    draft.identity.game_name = "Edited".to_owned();
    let _ = Script::new(opened())
        .step(text(ProfileField::GameName, "Edited"), [])
        .step(
            Intent::SaveWithLaunch(Box::new(launch())),
            [save_effect("Alpha", draft, false, None)],
        );
}

#[test]
fn an_invalid_draft_does_not_save_with_launch() {
    let _ = Script::new(Editor::default())
        .step(
            Intent::Open(OpenTarget::New),
            [Effect::CreateProfile { request: rid(1) }],
        )
        .step(
            Intent::Loaded {
                request: rid(1),
                result: loaded(None, ProfileDraft::default()),
            },
            [],
        )
        .step(Intent::SaveWithLaunch(Box::new(launch())), [])
        .assert_state(|e| assert!(!e.is_saving()));
}

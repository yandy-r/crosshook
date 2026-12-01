//! The request phase flags, the panel's target and the validation mapping, without I/O.

use crosshook_core::launch::LaunchRequest;
use crosshook_core::profile::GameProfile;
use crosshook_view_model::launch::preview::{Severity, ValidationIssue};
use crosshook_view_model::launch::{LaunchAction, LaunchMethod, ValidationOutcome};
use crosshook_view_model::{ServiceError, ServiceErrorKind};

use super::app::{apply_phase, target, validation_outcome};

fn profile(method: &str, exe: &str) -> GameProfile {
    let mut profile = GameProfile::default();
    profile.launch.method = method.into();
    profile.game.executable_path = exe.into();
    profile.trainer.required_protontricks = vec!["vcrun2019".into()];
    profile.runtime.prefix_path = " /pfx ".into();
    profile
}

#[test]
fn each_step_launches_only_its_half() {
    let mut request = LaunchRequest::default();
    apply_phase(&mut request, LaunchAction::Game);
    assert!(request.launch_game_only && !request.launch_trainer_only);
    apply_phase(&mut request, LaunchAction::Trainer);
    assert!(!request.launch_game_only && request.launch_trainer_only);
}

#[test]
fn the_target_carries_method_request_and_gate_scope() {
    let quest = target(" Quest ", &profile("native", "/games/quest"), true);
    assert_eq!(quest.context.profile_name, "Quest");
    assert_eq!(quest.context.method, LaunchMethod::Native);
    assert!(quest.context.has_request);
    assert_eq!(quest.gate.prefix_path, "/pfx");
    assert_eq!(quest.gate.required_packages, ["vcrun2019"]);
    assert!(quest.gate.auto_install);

    let unset = target("Quest", &profile("proton_run", "  "), false);
    assert_eq!(unset.context.method, LaunchMethod::ProtonRun);
    assert!(!unset.context.has_request, "no executable, no request");

    let steam = target("Quest", &profile("steam_applaunch", "/g"), false);
    assert_eq!(steam.context.method, LaunchMethod::SteamApplaunch);
}

#[test]
fn validation_maps_issues_and_failures() {
    assert_eq!(validation_outcome(Ok(Ok(()))), ValidationOutcome::Passed);
    let issue = ValidationIssue {
        message: "The game executable does not exist.".into(),
        severity: Severity::Fatal,
        code: Some("game_path_missing".into()),
    };
    assert_eq!(
        validation_outcome(Ok(Err(issue.clone()))),
        ValidationOutcome::Blocked(vec![issue])
    );
    let failed = validation_outcome(Err(ServiceError::new(
        ServiceErrorKind::NotFound,
        "profile not found",
    )));
    assert!(matches!(failed, ValidationOutcome::Failed(_)));
}

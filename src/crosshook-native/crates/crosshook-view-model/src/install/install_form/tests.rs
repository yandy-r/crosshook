//! `InstallGameModel` against the Classic `useInstallGame.ts` /
//! `InstallGamePanel.tsx` scenarios, with the cancel, detached-start and
//! default-prefix cases made explicit.

use crate::testing::Script;
use crate::ViewModel;
use crate::{ServiceError, ServiceErrorKind};

use super::types::InstallStart;
use super::types::{
    InstallEffect as E, InstallIntent as I, InstallStage as S, InstallStartError as StartError,
    InstallValidationOutcome as V,
};
use super::*;

const NAME: &str = "god-of-war-ragnarok";
const GAME: &str = "God of War Ragnarok";
const INSTALLER: &str = "/mnt/media/setup.exe";
const PROTON: &str = "/proton/proton";
const PREFIX: &str = "/prefixes/god-of-war-ragnarok";
const LOG: &str = "/logs/install-god-of-war-ragnarok.log";
const RUN: &str = "install-1";

fn set(field: InstallField, value: &str) -> I {
    I::SetField {
        field,
        value: value.to_owned(),
    }
}

fn error(kind: ServiceErrorKind, message: &str) -> ServiceError {
    ServiceError::new(kind, message)
}

fn started(run_id: &str) -> Result<InstallStart, InstallStartError> {
    Ok(InstallStart {
        run_id: run_id.to_owned(),
    })
}

fn finished(run_id: &str, completion: Option<InstallCompletion>) -> I {
    I::Finished {
        run_id: run_id.to_owned(),
        completion,
    }
}

/// The backend's result after a successful installer: the first candidate
/// confirmed, its parent as the working directory.
fn result(candidates: &[&str]) -> InstallResult {
    InstallResult {
        succeeded: true,
        message: "Installer completed. Review the generated profile.".to_owned(),
        helper_log_path: LOG.to_owned(),
        profile_name: NAME.to_owned(),
        needs_executable_confirmation: true,
        discovered_game_executable_candidates: candidates.iter().map(|c| (*c).to_owned()).collect(),
        executable_path: candidates[0].to_owned(),
        working_directory: "/pfx/drive_c/Game".to_owned(),
    }
}

const CANDIDATES: [&str; 2] = [
    "/pfx/drive_c/Game/Game.exe",
    "/pfx/drive_c/Game/Launcher.exe",
];

/// The `ResolveDefaultPrefix` effect of an intent.
fn prefix_request(effects: &[InstallEffect]) -> u64 {
    match effects {
        [E::ResolveDefaultPrefix { request, .. }] => *request,
        other => panic!("expected one default-prefix request, got {other:?}"),
    }
}

/// Fills the required inputs (the profile-name edit's default-prefix
/// request is returned for the caller to answer).
fn fill_required(model: &mut InstallGameModel) -> u64 {
    let request = prefix_request(&model.reduce(set(InstallField::ProfileName, NAME)));
    for intent in [
        set(InstallField::DisplayName, GAME),
        set(InstallField::InstallerPath, INSTALLER),
        set(InstallField::ProtonPath, PROTON),
    ] {
        assert!(model.reduce(intent).is_empty());
    }
    request
}

/// A model whose required inputs are set and whose suggested prefix
/// resolved to [`PREFIX`].
fn filled() -> InstallGameModel {
    let mut model = InstallGameModel::new();
    let request = fill_required(&mut model);
    assert!(model
        .reduce(I::DefaultPrefixResolved {
            request,
            result: Ok(PREFIX.to_owned()),
        })
        .is_empty());
    model
}

/// `filled()`, confirmed, validated and started as [`RUN`].
fn running() -> InstallGameModel {
    let mut model = filled();
    assert_eq!(model.reduce(I::StartConfirmed).len(), 1);
    assert!(
        model
            .reduce(I::Validated {
                generation: 1,
                outcome: V::Passed,
            })
            .len()
            == 1
    );
    assert!(model
        .reduce(I::StartFinished {
            generation: 1,
            result: started(RUN),
        })
        .is_empty());
    model
}

/// `running()`, finished with a successful result.
fn reviewed() -> InstallGameModel {
    let mut model = running();
    assert_eq!(
        model
            .reduce(finished(RUN, Some(Ok(result(&CANDIDATES)))))
            .len(),
        1
    );
    model
}

fn validate(generation: u64, request: &InstallGameForm) -> InstallEffect {
    E::Validate {
        generation,
        request: request.clone(),
    }
}

fn start(generation: u64, request: &InstallGameForm) -> InstallEffect {
    E::Start {
        generation,
        request: request.clone(),
    }
}

mod editing;
mod lifecycle;
mod prefix;
mod review;
mod run_control;

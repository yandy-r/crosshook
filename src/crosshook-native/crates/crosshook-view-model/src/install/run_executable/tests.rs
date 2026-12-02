//! `RunExecutableModel` against the Classic `useRunExecutable.test.ts`
//! scenarios, with the cancel/stop and detached-start cases made explicit.

use crate::launch::LaunchPhase;
use crate::profile::editor::{ProtonInstallOption, ProtonInstalls};
use crate::testing::Script;
use crate::ViewModel;
use crate::{ServiceError, ServiceErrorKind};

use super::types::{RunCompletion, RunResult};
use super::{
    RunEffect as E, RunExecutableForm, RunExecutableModel, RunField, RunIntent as I, RunStage as S,
    RunStartError, RunValidationError, RunValidationOutcome as V,
};

const EXE: &str = "/mnt/media/setup.exe";
const PROTON: &str = "/proton/proton";
const RUN: &str = "run-1";

fn form(executable_path: &str, proton_path: &str) -> RunExecutableForm {
    RunExecutableForm {
        executable_path: executable_path.to_owned(),
        proton_path: proton_path.to_owned(),
        ..RunExecutableForm::default()
    }
}

fn request() -> RunExecutableForm {
    form(EXE, PROTON)
}

fn started(run_id: &str) -> RunResult {
    RunResult {
        message: "Executable launched.".to_owned(),
        helper_log_path: "/logs/run-executable.log".to_owned(),
        resolved_prefix_path: "/prefixes/_run-adhoc/setup".to_owned(),
        run_id: run_id.to_owned(),
    }
}

fn started_intent(generation: u64, run_id: &str) -> I {
    I::StartFinished {
        generation,
        result: Ok(started(run_id)),
    }
}

fn error(kind: ServiceErrorKind, message: &str) -> ServiceError {
    ServiceError::new(kind, message)
}

fn install(name: &str, path: &str, official: bool) -> ProtonInstallOption {
    ProtonInstallOption {
        name: name.to_owned(),
        path: path.to_owned(),
        is_official: official,
    }
}

/// A model whose form holds both required inputs (the preview effects of the
/// edits are dropped here).
fn filled() -> RunExecutableModel {
    let mut model = RunExecutableModel::new();
    let _ = model.reduce(I::SetField {
        field: RunField::ExecutablePath,
        value: EXE.to_owned(),
    });
    let _ = model.reduce(I::SetField {
        field: RunField::ProtonPath,
        value: PROTON.to_owned(),
    });
    model
}

/// A running `RUN`: filled, confirmed, validated, started.
fn running() -> RunExecutableModel {
    let mut model = filled();
    for intent in [
        I::StartConfirmed,
        I::Validated {
            generation: 1,
            outcome: V::Passed,
        },
        started_intent(1, RUN),
    ] {
        let _ = model.reduce(intent);
    }
    model
}

mod catalogue;
mod inputs;
mod lifecycle;
mod reset;

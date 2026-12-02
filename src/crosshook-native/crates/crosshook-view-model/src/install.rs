//! Install & Run view-models (YAN-901, PR 1): the Run EXE/MSI flow.
//!
//! Parity oracle: the Classic React `RunExecutablePanel.tsx`, its hook
//! `useRunExecutable.ts` and `runExecutablePreview.ts`. Classic keeps its
//! TypeScript copy. The flow's state machine is [`run_executable::
//! RunExecutableModel`]; its intents, effects and the mirrors of the service's
//! validation, start and completion results live beside it.
//!
//! All state is runtime-only (nothing persists): the form, the validation
//! errors, the tracked run, the Proton install list and the pipeline preview
//! are rebuilt from service results on each start.

pub mod run_executable;

pub use run_executable::{
    RunCompletion, RunEffect, RunExecutableForm, RunExecutableModel, RunField, RunIntent,
    RunResult, RunStage, RunStartError, RunValidationError, RunValidationOutcome,
    RunValidationState, NO_COMPLETION,
};

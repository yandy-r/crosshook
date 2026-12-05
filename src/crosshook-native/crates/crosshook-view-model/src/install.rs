//! Install & Run view-models (YAN-901): the Run EXE/MSI flow (PR 1), the
//! Install flow, the Update flow, the Lutris import and the contracts their
//! native screens consume.
//!
//! Parity oracles: the Classic React `RunExecutablePanel.tsx`, its hook
//! `useRunExecutable.ts` and `runExecutablePreview.ts` for Run;
//! `InstallGamePanel.tsx`, `useInstallGame.ts`, `components/install/*` and
//! `hooks/install/*` for Install; `UpdateGamePanel.tsx` and `useUpdateGame.ts`
//! for Update; `useLutrisImport.ts`, `LutrisImportModal.tsx` and the Lutris
//! handlers of `CommunityBrowser.tsx` for the Lutris import. Classic keeps
//! its TypeScript copies.
//!
//! - [`run_executable`]: the Run EXE/MSI state machine.
//! - [`tab`]: the page's tabs ([`InstallTab`]), in display order; the shell
//!   records the selected one in its history.
//! - [`validation`]: the install and update validation tables (texts, field
//!   ids, message mapping, the required-field gate) shared by both flows.
//! - [`install_form`]: the Install flow's state machine, form and job.
//! - [`update_form`]: the Update flow's state machine, form, profile list
//!   and job.
//! - [`review`]: the post-install review step (candidates, final executable,
//!   dirty state, save gating) and the result-into-draft merge.
//! - [`lutris`]: the Lutris import flow (page texts, prepare and chooser,
//!   the preview's selection, the import with its progress and result).
//!
//! All state is runtime-only (nothing persists): the forms, the validation
//! errors, the tracked runs, the suggested default prefix, the review
//! draft, the Lutris preview and its selection are rebuilt from service
//! results on each start.

pub mod install_form;
pub mod launch_draft;
pub mod lutris;
pub mod review;
pub mod run_executable;
pub mod step;
pub mod tab;
pub mod update_form;
pub mod validation;

pub use lutris::{
    LutrisImportEffect, LutrisImportEntry, LutrisImportEntryResult, LutrisImportFailure,
    LutrisImportIntent, LutrisImportModel, LutrisImportOutcome, LutrisImportPreview,
    LutrisImportProgress, LutrisImportResult, LutrisImportStage, LutrisImportSummary,
    LutrisProgressBar, LutrisSelection, BUTTON_LABEL as LUTRIS_BUTTON_LABEL,
    DIRECTORY_PICKER as LUTRIS_DIRECTORY_PICKER, EMPTY_LIST_MESSAGE as LUTRIS_EMPTY_LIST_MESSAGE,
    ROOT_NOT_FOUND as LUTRIS_ROOT_NOT_FOUND, UNKNOWN_ERROR as LUTRIS_UNKNOWN_ERROR,
};
pub use step::InstallStep;
pub use tab::InstallTab;

#[cfg(feature = "app")]
pub use install_form::{install_start_error, install_validation_outcome};
pub use install_form::{
    install_start_failure, install_validation_failure, DefaultPrefixState, InstallCandidate,
    InstallCompletion, InstallEffect, InstallField, InstallGameForm, InstallGameModel,
    InstallIntent, InstallResult, InstallReview, InstallReviewPayload, InstallReviewSource,
    InstallStage, InstallStart, InstallStartError, InstallValidationError,
    InstallValidationOutcome, RequiredFields, ReviewDraft, NO_COMPLETION as INSTALL_NO_COMPLETION,
    OWNER_BUSY_MESSAGE,
};
pub use run_executable::{
    RunCompletion, RunEffect, RunExecutableForm, RunExecutableModel, RunField, RunIntent,
    RunResult, RunStage, RunStartError, RunValidationError, RunValidationOutcome,
    RunValidationState, NO_COMPLETION,
};
#[cfg(feature = "app")]
pub use update_form::{update_start_error, update_validation_outcome};
pub use update_form::{
    update_start_failure, update_validation_failure, UpdateCompletion, UpdateCoverSource,
    UpdateEffect, UpdateField, UpdateGameForm, UpdateGameModel, UpdateIntent, UpdateProfileList,
    UpdateProfileSource, UpdateResult, UpdateStage, UpdateStartError, UpdateValidationError,
    UpdateValidationOutcome, NO_COMPLETION as UPDATE_NO_COMPLETION,
};
pub use validation::{
    evaluate_install_required_fields, install_validation_target, map_install_validation_message,
    map_update_validation_message, update_validation_target, InstallRequiredArgs, RequiredField,
    ValidationState,
};

//! The Run EXE/MSI flow's state machine ([`RunExecutableModel`]), the native
//! counterpart of Classic `useRunExecutable.ts` (parity oracle, with
//! `RunExecutablePanel.tsx` and `runExecutablePreview.ts`).
//!
//! ```text
//! Idle ─Run─▶ confirm ─▶ Preparing{Validating} ─ok─▶ Preparing{Starting} ─started─▶ Running ─exit─▶ Succeeded | Failed
//!                      │          │ issue                      │ error                            │ Cancel / Stop
//!                      │          ▼                            ▼                                  ▼
//!                   Idle      Idle (field error)      Idle | Busy | Failed | Cancelled    Cancelling | Stopping ─end─▶ Cancelled
//! ```
//!
//! - **Generation.** Every start and every reset bumps it; a result of an
//!   older generation never applies. A run that started after a reset (its
//!   start was in flight) is cancelled by the model unless a newer run is
//!   tracked or starting, so the window's run slot is freed without touching
//!   a newer run (Classic `recentCompletionsRef`, without the completion
//!   buffer the handle-first streams make unnecessary).
//! - **One tracked run.** The model tracks one run by id: output and the end
//!   of any other run are ignored, so a late event of a reset run never lands
//!   on the next one.
//! - **Cancel and Stop** act on the window's active run, so they also end the
//!   run behind [`RunStage::Busy`] (a run this screen never tracked, e.g.
//!   after a remount). A cancel or stop asked before the executable spawned
//!   ends the run without starting it.
//! - **Logs** live in the view's ring (10,000 lines, 8 MiB); the model only
//!   records that output arrived, and keeps it after a failure or a cancel
//!   until the next start or reset.
//! - **The preview** is asked for when the trimmed inputs change and both
//!   required inputs are set; only the newest answer applies, and a failed
//!   preview shows no pipeline detail (Classic).
//!
//! All state is runtime-only; nothing persists.

mod types;

#[cfg(feature = "app")]
mod app;

#[cfg(test)]
mod tests;

pub use types::{
    RunCompletion, RunEffect, RunExecutableForm, RunField, RunIntent, RunResult, RunStage,
    RunStartError, RunValidationError, RunValidationOutcome, RunValidationState, NO_COMPLETION,
};

use crate::launch::{LaunchPhase, LaunchPreview};
use crate::profile::editor::{proton_install_labels, sort_proton_installs, ProtonInstalls};
use crate::profile::editor::{ProtonInstallOption, PICKER_FALLBACK};
use crate::ServiceErrorKind;
use crate::ViewModel;

use types::RunEffect as E;
use types::RunIntent as I;
use types::RunStage as S;
use types::RunStartError as StartError;

/// The file name shown in the confirmation title when the path is blank.
const DEFAULT_FILE_NAME: &str = "executable";
/// The prefix the confirmation names when the form's prefix is blank.
const THROWAWAY_PREFIX_HINT: &str = "a new throwaway prefix under _run-adhoc/";
/// Status text of a cancelled run.
const CANCELLED_STATUS: &str = "Run cancelled.";
/// Fallback status text of a succeeded run without a service message.
const SUCCEEDED_STATUS: &str = "Executable run complete.";

/// A step of a start in flight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Validating,
    Starting,
}

/// The Run EXE/MSI flow: the form, the run it tracks and its pipeline preview.
#[derive(Debug, Clone)]
pub struct RunExecutableModel {
    form: RunExecutableForm,
    validation: RunValidationState,
    stage: RunStage,
    result: Option<RunResult>,
    error: Option<String>,
    /// The run whose output and end apply; kept after it ended.
    run_id: Option<String>,
    /// Whether output of the current or the last run arrived.
    has_output: bool,
    /// The start in flight: its generation and step.
    pending: Option<(u64, Step)>,
    generation: u64,
    /// Monotonic id of the chooser and Proton discovery requests.
    next_request: u64,
    pick_request: Option<u64>,
    proton: ProtonInstalls,
    proton_request: Option<u64>,
    preview: Option<LaunchPreview>,
    preview_seq: u64,
    preview_loading: bool,
}

impl Default for RunExecutableModel {
    fn default() -> Self {
        Self::new()
    }
}

impl RunExecutableModel {
    /// An idle flow with an empty form.
    #[must_use]
    pub fn new() -> Self {
        Self {
            form: RunExecutableForm::default(),
            validation: RunValidationState::default(),
            stage: RunStage::Idle,
            result: None,
            error: None,
            run_id: None,
            has_output: false,
            pending: None,
            generation: 0,
            next_request: 0,
            pick_request: None,
            proton: ProtonInstalls::Idle,
            proton_request: None,
            preview: None,
            preview_seq: 0,
            preview_loading: false,
        }
    }

    /// The form.
    #[must_use]
    pub fn form(&self) -> &RunExecutableForm {
        &self.form
    }

    /// The field's text.
    #[must_use]
    pub fn field_text(&self, field: RunField) -> &str {
        self.form.text(field)
    }

    /// The field's validation error, if any.
    #[must_use]
    pub fn field_error(&self, field: RunField) -> Option<&str> {
        self.validation.field_error(field)
    }

    /// The validation error that belongs to no field.
    #[must_use]
    pub fn general_error(&self) -> Option<&str> {
        self.validation.general_error()
    }

    /// The current stage.
    #[must_use]
    pub const fn stage(&self) -> RunStage {
        self.stage
    }

    /// The start acknowledgement of the current or the last run.
    #[must_use]
    pub fn result(&self) -> Option<&RunResult> {
        self.result.as_ref()
    }

    /// The run's log path, once a run started.
    #[must_use]
    pub fn log_path(&self) -> Option<&str> {
        self.result.as_ref().map(|r| r.helper_log_path.as_str())
    }

    /// The prefix the run uses, once a run started.
    #[must_use]
    pub fn resolved_prefix_path(&self) -> Option<&str> {
        self.result
            .as_ref()
            .map(|r| r.resolved_prefix_path.as_str())
    }

    /// The id of the run the model tracks, once a run started.
    #[must_use]
    pub fn run_id(&self) -> Option<&str> {
        self.run_id.as_deref()
    }

    /// Why the start or the run failed (the danger banner).
    #[must_use]
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Whether Run may be pressed: nothing is starting or running, and both
    /// required inputs hold something other than whitespace. The backend
    /// stays authoritative (Classic `canStart`).
    #[must_use]
    pub fn can_start(&self) -> bool {
        matches!(
            self.stage,
            S::Idle | S::Succeeded | S::Failed | S::Cancelled
        ) && self.form.has_required()
    }

    /// Whether a start or a run is in flight, cancel and stop included.
    #[must_use]
    pub const fn is_running(&self) -> bool {
        matches!(
            self.stage,
            S::Preparing | S::Running | S::Cancelling | S::Stopping
        )
    }

    /// Whether Cancel and Stop apply: to the tracked run, or to the window's
    /// earlier run behind [`S::Busy`].
    #[must_use]
    pub const fn can_cancel(&self) -> bool {
        self.is_running() || matches!(self.stage, S::Busy)
    }

    /// Whether the output region shows: while a run is in flight, or once
    /// output of the last run arrived.
    #[must_use]
    pub const fn log_visible(&self) -> bool {
        self.is_running() || self.run_id.is_some() || self.has_output
    }

    /// Whether output of the current or the last run arrived (an empty
    /// region shows "Waiting for output...").
    #[must_use]
    pub const fn has_output(&self) -> bool {
        self.has_output
    }

    /// The live phase the pipeline overlays (Classic `pipelinePhase`).
    #[must_use]
    pub const fn pipeline_phase(&self) -> LaunchPhase {
        if self.is_running() {
            LaunchPhase::GameLaunching
        } else {
            LaunchPhase::Idle
        }
    }

    /// The status line under the form (Classic `statusText`). A failure's
    /// detail lives in [`Self::error`], so the line is empty then.
    #[must_use]
    pub fn status_text(&self) -> String {
        match self.stage {
            S::Preparing => "Validating...".to_owned(),
            S::Running => "Running executable...".to_owned(),
            S::Cancelling => "Cancelling...".to_owned(),
            S::Stopping => "Stopping...".to_owned(),
            S::Busy => "A run started earlier in this window is still active.".to_owned(),
            S::Succeeded => self
                .result
                .as_ref()
                .map(|r| r.message.clone())
                .unwrap_or_else(|| SUCCEEDED_STATUS.to_owned()),
            S::Cancelled => CANCELLED_STATUS.to_owned(),
            S::Idle | S::Failed => String::new(),
        }
    }

    /// The hint under the status line (Classic `hintText`).
    #[must_use]
    pub const fn hint_text(&self) -> &'static str {
        match self.stage {
            S::Preparing | S::Idle => "",
            S::Running => "Live output is shown below.",
            S::Cancelling => "Waiting for the executable to exit.",
            S::Stopping => "Waiting for the executable to be killed.",
            S::Busy => "Cancel or Stop it to start a new run.",
            S::Succeeded => "The executable finished. Review the log for details.",
            S::Failed | S::Cancelled => "Review the output below and the run log for details.",
        }
    }

    /// The Run button's label (Classic `actionLabel`).
    #[must_use]
    pub const fn action_label(&self) -> &'static str {
        match self.stage {
            S::Preparing => "Validating...",
            S::Running => "Running...",
            S::Cancelling => "Cancelling...",
            S::Stopping => "Stopping...",
            _ => "Run",
        }
    }

    /// The stage badge (Classic `stageLabel`).
    #[must_use]
    pub const fn stage_label(&self) -> &'static str {
        match self.stage {
            S::Idle => "Idle",
            S::Preparing => "Preparing",
            S::Running => "Running",
            S::Cancelling => "Cancelling",
            S::Stopping => "Stopping",
            S::Busy => "Busy",
            S::Succeeded => "Complete",
            S::Failed => "Failed",
            S::Cancelled => "Cancelled",
        }
    }

    /// The prefix the confirmation names: the form's trimmed prefix, or the
    /// throwaway one when it is blank (Classic `prefixHint`).
    #[must_use]
    pub fn prefix_hint(&self) -> &str {
        let prefix = self.form.prefix_path.trim();
        if prefix.is_empty() {
            THROWAWAY_PREFIX_HINT
        } else {
            prefix
        }
    }

    /// The confirmation's title (Classic `fileNameFromPath`).
    #[must_use]
    pub fn confirm_title(&self) -> String {
        format!(
            "Run {} through Proton?",
            file_name_from_path(&self.form.executable_path)
        )
    }

    /// The confirmation's body.
    #[must_use]
    pub fn confirm_body(&self) -> String {
        format!(
            "This will spawn the executable inside {} and stream its output below.",
            self.prefix_hint()
        )
    }

    /// Detected Proton installs as the select shows them.
    #[must_use]
    pub fn proton_installs(&self) -> &ProtonInstalls {
        &self.proton
    }

    /// Installs with labels, and the index matching the form's Proton path
    /// (trimmed), if any.
    #[must_use]
    pub fn proton_options(&self) -> (&[ProtonInstallOption], &[String], Option<usize>) {
        let (installs, labels): (&[ProtonInstallOption], &[String]) = match &self.proton {
            ProtonInstalls::Loaded(i, l) | ProtonInstalls::Loading(i, l) => (i, l),
            _ => (&[], &[]),
        };
        let current = self.form.proton_path.trim();
        let selected = installs.iter().position(|i| i.path.trim() == current);
        (installs, labels, selected)
    }

    /// Proton discovery's error, if the last discovery failed.
    #[must_use]
    pub fn proton_error(&self) -> Option<&str> {
        match &self.proton {
            ProtonInstalls::Failed(message) => Some(message),
            _ => None,
        }
    }

    /// The pipeline preview of the current inputs, once one was built.
    #[must_use]
    pub fn preview(&self) -> Option<&LaunchPreview> {
        self.preview.as_ref()
    }

    /// Whether a preview is being built.
    #[must_use]
    pub const fn preview_loading(&self) -> bool {
        self.preview_loading
    }

    /// Whether the model waits for `run_id`'s events.
    fn tracks(&self, run_id: &str) -> bool {
        self.run_id.as_deref() == Some(run_id)
    }

    /// Whether Cancel or Stop was asked and the run has not ended yet.
    const fn end_requested(&self) -> bool {
        matches!(self.stage, S::Cancelling | S::Stopping)
    }

    fn next_request(&mut self) -> u64 {
        self.next_request += 1;
        self.next_request
    }

    /// The form changed: the preview follows the trimmed inputs.
    fn preview_edited(&mut self, before: [String; 4]) -> Vec<RunEffect> {
        if self.form.preview_key() == before {
            return Vec::new();
        }
        self.preview_seq += 1;
        self.preview = None;
        self.preview_loading = self.form.has_required();
        if !self.preview_loading {
            return Vec::new();
        }
        vec![E::Preview {
            seq: self.preview_seq,
            request: self.form.clone(),
        }]
    }

    fn edit(&mut self, field: RunField, value: String) -> Vec<RunEffect> {
        if field == RunField::SteamClientInstallPath {
            return Vec::new();
        }
        let before = self.form.preview_key();
        self.form.set(field, value);
        self.validation.clear_field(field);
        self.preview_edited(before)
    }

    fn path_picked(
        &mut self,
        request: u64,
        field: RunField,
        result: Result<Option<String>, crate::ServiceError>,
    ) -> Vec<RunEffect> {
        if self.pick_request != Some(request) {
            return Vec::new();
        }
        self.pick_request = None;
        match result {
            Ok(Some(path)) if !path.is_empty() => self.edit(field, path),
            Ok(_) => Vec::new(),
            Err(error) if error.kind == ServiceErrorKind::Cancelled => Vec::new(),
            Err(error) => {
                self.validation
                    .set_general_error(format!("{} {PICKER_FALLBACK}", error.message));
                Vec::new()
            }
        }
    }

    fn request_proton_installs(&mut self) -> Vec<RunEffect> {
        let request = self.next_request();
        self.proton_request = Some(request);
        self.proton = match std::mem::take(&mut self.proton) {
            ProtonInstalls::Loaded(installs, labels)
            | ProtonInstalls::Loading(installs, labels) => {
                ProtonInstalls::Loading(installs, labels)
            }
            _ => ProtonInstalls::Loading(Vec::new(), Vec::new()),
        };
        vec![E::ListProtonInstalls { request }]
    }

    fn proton_loaded(
        &mut self,
        request: u64,
        result: Result<Vec<ProtonInstallOption>, crate::ServiceError>,
    ) -> Vec<RunEffect> {
        if self.proton_request != Some(request) {
            return Vec::new();
        }
        self.proton_request = None;
        self.proton = match result {
            Ok(mut installs) => {
                sort_proton_installs(&mut installs);
                let labels = proton_install_labels(&installs);
                ProtonInstalls::Loaded(installs, labels)
            }
            Err(error) if error.kind == ServiceErrorKind::Cancelled => ProtonInstalls::Idle,
            Err(error) => ProtonInstalls::Failed(error.to_string()),
        };
        Vec::new()
    }

    /// Clears the previous run and asks for validation.
    fn begin(&mut self) -> Vec<RunEffect> {
        self.generation += 1;
        self.pending = Some((self.generation, Step::Validating));
        self.validation = RunValidationState::default();
        self.error = None;
        self.result = None;
        self.run_id = None;
        self.has_output = false;
        self.stage = S::Preparing;
        vec![E::Validate {
            generation: self.generation,
            request: self.form.clone(),
        }]
    }

    fn validated(&mut self, generation: u64, outcome: RunValidationOutcome) -> Vec<RunEffect> {
        if self.pending != Some((generation, Step::Validating)) {
            return Vec::new();
        }
        self.pending = None;
        // Cancel or stop landed while validating: nothing starts.
        if self.end_requested() {
            self.stage = S::Cancelled;
            return Vec::new();
        }
        match outcome {
            RunValidationOutcome::Passed => {
                self.pending = Some((generation, Step::Starting));
                vec![E::Start {
                    generation,
                    request: self.form.clone(),
                }]
            }
            RunValidationOutcome::Invalid(variant) => {
                self.stage = S::Idle;
                self.validation
                    .set_field_error(variant.field(), variant.message());
                Vec::new()
            }
            RunValidationOutcome::Failed(error) => {
                self.stage = S::Idle;
                self.validation.set_general_error(error.to_string());
                Vec::new()
            }
        }
    }

    fn start_finished(
        &mut self,
        generation: u64,
        result: Result<RunResult, RunStartError>,
    ) -> Vec<RunEffect> {
        if self.pending != Some((generation, Step::Starting)) {
            // Reset, or a newer start, happened while this start was in
            // flight: detach from the run and stop it, unless the window's
            // slot may belong to a newer run (tracked or starting).
            if result.is_ok() && self.run_id.is_none() && self.pending.is_none() {
                if self.stage == S::Busy {
                    self.stage = S::Idle;
                }
                return vec![E::CancelRun];
            }
            return Vec::new();
        }
        self.pending = None;
        match result {
            Ok(result) => {
                self.run_id = Some(result.run_id.clone());
                self.result = Some(result);
                // After Cancel or Stop the run's own end finishes it.
                if !self.end_requested() {
                    self.stage = S::Running;
                }
            }
            Err(StartError::Validation(variant)) => {
                self.stage = S::Idle;
                self.validation
                    .set_field_error(variant.field(), variant.message());
            }
            Err(StartError::Busy) => {
                self.stage = S::Busy;
                self.error = None;
            }
            Err(StartError::Cancelled) => {
                self.stage = S::Cancelled;
                self.error = None;
            }
            Err(StartError::Runtime(error)) => {
                self.stage = S::Failed;
                self.error = Some(error.to_string());
            }
        }
        Vec::new()
    }

    fn finished(&mut self, run_id: &str, completion: Option<RunCompletion>) -> Vec<RunEffect> {
        if !self.tracks(run_id) {
            return Vec::new();
        }
        if self.end_requested() {
            // The user asked for this end: not a failure.
            self.stage = S::Cancelled;
            self.error = None;
            return Vec::new();
        }
        let failure = completion
            .map(RunCompletion::failure)
            .unwrap_or_else(|| Some(NO_COMPLETION.to_owned()));
        self.stage = if failure.is_some() {
            S::Failed
        } else {
            S::Succeeded
        };
        self.error = failure;
        Vec::new()
    }

    fn cancel(&mut self) -> Vec<RunEffect> {
        match self.stage {
            // The window's earlier run: end it, and a new run may start.
            S::Busy => {
                self.stage = S::Idle;
                vec![E::CancelRun]
            }
            S::Preparing | S::Running => {
                self.stage = S::Cancelling;
                vec![E::CancelRun]
            }
            S::Cancelling | S::Stopping => Vec::new(),
            S::Idle | S::Succeeded | S::Failed | S::Cancelled => Vec::new(),
        }
    }

    fn stop(&mut self) -> Vec<RunEffect> {
        match self.stage {
            S::Busy => {
                self.stage = S::Idle;
                vec![E::StopRun]
            }
            // Stop after Cancel escalates to the kill.
            S::Preparing | S::Running | S::Cancelling => {
                self.stage = S::Stopping;
                vec![E::StopRun]
            }
            S::Stopping => Vec::new(),
            S::Idle | S::Succeeded | S::Failed | S::Cancelled => Vec::new(),
        }
    }

    fn reset(&mut self) -> Vec<RunEffect> {
        let effects = if self.is_running() {
            vec![E::CancelRun]
        } else {
            Vec::new()
        };
        self.generation += 1;
        self.pending = None;
        self.run_id = None;
        self.form = RunExecutableForm::default();
        self.validation = RunValidationState::default();
        self.stage = S::Idle;
        self.result = None;
        self.error = None;
        self.has_output = false;
        self.pick_request = None;
        self.preview_seq += 1;
        self.preview = None;
        self.preview_loading = false;
        effects
    }
}

/// Classic `fileNameFromPath`: the last `/`- or `\`-separated segment of the
/// trimmed path, or `executable` when there is none.
fn file_name_from_path(path: &str) -> &str {
    let normalized = path.trim();
    let name = normalized
        .rsplit(['/', '\\'])
        .next()
        .filter(|segment| !segment.is_empty())
        .unwrap_or(normalized);
    if name.is_empty() {
        DEFAULT_FILE_NAME
    } else {
        name
    }
}

impl ViewModel for RunExecutableModel {
    type Intent = RunIntent;
    type Effect = RunEffect;

    fn reduce(&mut self, intent: RunIntent) -> Vec<RunEffect> {
        match intent {
            I::Mount | I::ReloadProtonInstalls => self.request_proton_installs(),
            I::SetField { field, value } => self.edit(field, value),
            I::Browse(field) => {
                if field.picker().is_none() {
                    return Vec::new();
                }
                let request = self.next_request();
                self.pick_request = Some(request);
                vec![E::PickPath { request, field }]
            }
            I::PathPicked {
                request,
                field,
                result,
            } => self.path_picked(request, field, result),
            I::ProtonInstallsLoaded { request, result } => self.proton_loaded(request, result),
            I::PreviewLoaded { seq, result } => {
                if seq != self.preview_seq {
                    return Vec::new();
                }
                self.preview_loading = false;
                self.preview = result.ok().map(|preview| *preview);
                Vec::new()
            }
            I::RunPressed => {
                if self.can_start() {
                    vec![E::ConfirmStart]
                } else {
                    Vec::new()
                }
            }
            I::StartConfirmed if self.can_start() => self.begin(),
            I::StartConfirmed => Vec::new(),
            I::Validated {
                generation,
                outcome,
            } => self.validated(generation, outcome),
            I::StartFinished { generation, result } => self.start_finished(generation, result),
            I::Output { run_id } => {
                if self.tracks(&run_id) {
                    self.has_output = true;
                }
                Vec::new()
            }
            I::Finished { run_id, completion } => self.finished(&run_id, completion),
            I::Cancel => self.cancel(),
            I::Stop => self.stop(),
            I::Reset => self.reset(),
        }
    }
}

//! Reducer helpers and the `ViewModel` implementation.

use super::*;
use crate::ViewModel;
use types::RunEffect as E;
use types::RunIntent as I;
use types::RunStartError as StartError;

impl RunExecutableModel {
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
        if self.end_requested() && completion.is_none_or(|done| done.code.is_none()) {
            // A signal-terminated or status-free end followed Cancel/Stop.
            // A natural exit keeps its actual code, even when it races one of
            // those requests (Classic's completion mapping).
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

impl ViewModel for RunExecutableModel {
    type Intent = RunIntent;
    type Effect = RunEffect;

    fn reduce(&mut self, intent: RunIntent) -> Vec<RunEffect> {
        match intent {
            I::Mount => self.request_proton_installs(),
            I::ReloadProtonInstalls if self.form_editable() => self.request_proton_installs(),
            I::ReloadProtonInstalls => Vec::new(),
            I::SetField { field, value } if self.form_editable() => self.edit(field, value),
            I::SetField { .. } => Vec::new(),
            I::Browse(field) if self.form_editable() && field.picker().is_some() => {
                let request = self.next_request();
                self.pick_request = Some(request);
                vec![E::PickPath { request, field }]
            }
            I::Browse(_) => Vec::new(),
            I::PathPicked {
                request,
                field,
                result,
            } if self.form_editable() => self.path_picked(request, field, result),
            I::PathPicked { .. } => Vec::new(),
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

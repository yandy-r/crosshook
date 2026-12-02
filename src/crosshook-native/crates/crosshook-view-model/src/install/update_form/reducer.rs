//! Reducer helpers and the `ViewModel` implementation.

use super::*;
use crate::ViewModel;
use types::UpdateEffect as E;
use types::UpdateIntent as I;
use types::UpdateStartError as StartError;
use types::UpdateValidationOutcome as V;

/// The fields the user edits; the profile name comes from the selection and
/// the Steam client path is always empty (see [`UpdateField::SteamClientInstallPath`]).
const EDITABLE: [UpdateField; 3] = [
    UpdateField::UpdaterPath,
    UpdateField::ProtonPath,
    UpdateField::PrefixPath,
];

impl UpdateGameModel {
    fn next_request(&mut self) -> u64 {
        self.next_request += 1;
        self.next_request
    }

    fn edit(&mut self, field: UpdateField, value: String) -> Vec<UpdateEffect> {
        if !EDITABLE.contains(&field) {
            return Vec::new();
        }
        self.form.set(field, value);
        self.validation.clear_field(field);
        Vec::new()
    }

    fn path_picked(
        &mut self,
        request: u64,
        field: UpdateField,
        result: Result<Option<String>, crate::ServiceError>,
    ) -> Vec<UpdateEffect> {
        if self.pick_request != Some((request, field)) {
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

    fn request_profiles(&mut self) -> Vec<UpdateEffect> {
        let request = self.next_request();
        self.profiles_request = Some(request);
        self.profiles = match std::mem::take(&mut self.profiles) {
            Profiles::Loaded(names) | Profiles::Loading(names) => Profiles::Loading(names),
            Profiles::Idle | Profiles::Failed(_) => Profiles::Loading(Vec::new()),
        };
        self.profiles_error = None;
        vec![E::LoadProfiles { request }]
    }

    fn profiles_loaded(
        &mut self,
        request: u64,
        result: Result<UpdateProfileList, crate::ServiceError>,
    ) -> Vec<UpdateEffect> {
        if self.profiles_request != Some(request) {
            return Vec::new();
        }
        self.profiles_request = None;
        match result {
            Ok(list) => {
                self.profiles_error = list.skipped_error();
                self.profiles = Profiles::Loaded(list.proton_run_profiles);
            }
            Err(error) if error.kind == ServiceErrorKind::Cancelled => {
                self.profiles = Profiles::Idle;
            }
            Err(error) => {
                // Classic keeps the list empty and prefixes the message.
                self.profiles_error = None;
                self.profiles = Profiles::Failed(format!("Failed to load profiles: {error}"));
            }
        }
        Vec::new()
    }

    fn select_profile(&mut self, name: String) -> Vec<UpdateEffect> {
        if !self.form_editable() || name.trim().is_empty() {
            return Vec::new();
        }
        let request = self.next_request();
        self.profile_request = Some((request, name.clone()));
        vec![E::LoadProfile { request, name }]
    }

    fn profile_loaded(
        &mut self,
        request: u64,
        name: &str,
        result: Result<UpdateProfileSource, crate::ServiceError>,
    ) -> Vec<UpdateEffect> {
        let matches_request =
            self.profile_request.as_ref().map(|(r, n)| (*r, n.as_str())) == Some((request, name));
        if !matches_request {
            return Vec::new();
        }
        if !self.form_editable() {
            self.profile_request = None;
            return Vec::new();
        }
        self.profile_request = None;
        match result {
            Ok(source) => {
                self.form.profile_name = name.to_owned();
                self.form.proton_path = source.proton_path.clone();
                self.form.prefix_path = source.prefix_path.clone();
                self.selected_profile = name.to_owned();
                self.cover = Some(source.cover_source());
                self.validation.clear();
            }
            Err(error) => {
                self.validation
                    .set_general_error(format!("Failed to load profile \"{name}\": {error}"));
            }
        }
        Vec::new()
    }

    /// Clears the previous run and asks for validation.
    fn begin(&mut self) -> Vec<UpdateEffect> {
        let request = self
            .confirmation
            .take()
            .unwrap_or_else(|| self.form.clone());
        self.generation += 1;
        let step = Step::Validating(request.clone());
        self.pending = Some((self.generation, step));
        self.validation.clear();
        self.error = None;
        self.result = None;
        self.run_id = None;
        self.has_output = false;
        self.stage = S::Preparing;
        vec![E::Validate {
            generation: self.generation,
            request,
        }]
    }

    fn validated(
        &mut self,
        generation: u64,
        outcome: UpdateValidationOutcome,
    ) -> Vec<UpdateEffect> {
        let Some((pending_generation, Step::Validating(request))) = &self.pending else {
            return Vec::new();
        };
        if *pending_generation != generation {
            return Vec::new();
        }
        // Cancel landed while validating: nothing starts.
        if self.end_requested() {
            self.pending = None;
            self.stage = S::Cancelled;
            return Vec::new();
        }
        match outcome {
            V::Passed => {
                let request = request.clone();
                let step = Step::Starting(request.clone());
                self.pending = Some((generation, step));
                vec![E::Start {
                    generation,
                    request,
                }]
            }
            V::Invalid(variant) => {
                self.pending = None;
                self.stage = S::Idle;
                self.validation
                    .set_field_error(variant.field(), variant.message());
                Vec::new()
            }
            V::Failed(error) => {
                self.pending = None;
                self.stage = S::Idle;
                self.validation
                    .show(update_validation_target(&error), &error);
                Vec::new()
            }
        }
    }

    fn start_finished(
        &mut self,
        generation: u64,
        result: Result<UpdateResult, UpdateStartError>,
    ) -> Vec<UpdateEffect> {
        if !matches!(&self.pending, Some((pending_generation, Step::Starting(_))) if *pending_generation == generation)
        {
            // Reset, or a newer start, happened while this start was in
            // flight: detach from the run and cancel it, unless the window's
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
                // After Cancel the run's own end finishes it.
                if !self.end_requested() {
                    self.stage = S::Running;
                }
            }
            Err(StartError::Validation(variant)) => {
                self.stage = S::Idle;
                self.validation
                    .set_field_error(variant.field(), variant.message());
            }
            Err(StartError::Field(error)) => {
                self.stage = S::Idle;
                self.validation
                    .show(update_validation_target(&error), &error);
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
                self.error = Some(error.message);
            }
        }
        Vec::new()
    }

    fn finished(
        &mut self,
        run_id: &str,
        completion: Option<UpdateCompletion>,
    ) -> Vec<UpdateEffect> {
        if !self.tracks(run_id) {
            return Vec::new();
        }
        if self.end_requested() && completion.is_none_or(|done| done.code.is_none()) {
            // A signal-terminated or status-free end followed Cancel. A
            // natural exit keeps its actual code, even when it races the
            // request.
            self.stage = S::Cancelled;
            self.error = None;
            return Vec::new();
        }
        let failure = completion
            .map(UpdateCompletion::failure)
            .unwrap_or_else(|| Some(NO_COMPLETION.to_owned()));
        self.stage = if failure.is_some() {
            S::Failed
        } else {
            S::Complete
        };
        self.error = failure;
        Vec::new()
    }

    fn cancel(&mut self) -> Vec<UpdateEffect> {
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
            S::Cancelling | S::Idle | S::Cancelled | S::Complete | S::Failed => Vec::new(),
        }
    }

    fn reset(&mut self) -> Vec<UpdateEffect> {
        // The backend claims the window's run slot at the start, so a
        // cancel while preparing aborts the pending start before it spawns.
        let effects = if self.is_running() {
            vec![E::CancelRun]
        } else {
            Vec::new()
        };
        self.generation += 1;
        self.pending = None;
        self.confirmation = None;
        self.run_id = None;
        self.form = UpdateGameForm::default();
        self.validation = ValidationState::default();
        self.stage = S::Idle;
        self.result = None;
        self.error = None;
        self.has_output = false;
        self.pick_request = None;
        self.profile_request = None;
        self.selected_profile.clear();
        self.cover = None;
        effects
    }
}

impl ViewModel for UpdateGameModel {
    type Intent = UpdateIntent;
    type Effect = UpdateEffect;

    fn reduce(&mut self, intent: UpdateIntent) -> Vec<UpdateEffect> {
        match intent {
            I::Mount => self.request_profiles(),
            I::ReloadProfiles => self.request_profiles(),
            I::ProfilesLoaded { request, result } => self.profiles_loaded(request, result),
            I::SelectProfile { name } => self.select_profile(name),
            I::ProfileLoaded {
                request,
                name,
                result,
            } => self.profile_loaded(request, &name, result),
            I::SetField { field, value } if self.form_editable() => self.edit(field, value),
            I::SetField { .. } => Vec::new(),
            I::Browse(field) if self.form_editable() && field.picker().is_some() => {
                let request = self.next_request();
                self.pick_request = Some((request, field));
                vec![E::PickPath { request, field }]
            }
            I::Browse(_) => Vec::new(),
            I::PathPicked {
                request,
                field,
                result,
            } if self.form_editable() => self.path_picked(request, field, result),
            I::PathPicked { .. } => Vec::new(),
            I::StartPressed => {
                if self.can_start() {
                    self.confirmation = Some(self.form.clone());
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
            I::Reset => self.reset(),
        }
    }
}

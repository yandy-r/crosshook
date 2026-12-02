//! Reducer helpers and the `ViewModel` implementation.

use super::*;
use crate::ViewModel;
use types::InstallEffect as E;
use types::InstallIntent as I;
use types::InstallStartError as StartError;
use types::InstallValidationOutcome as V;

impl InstallGameModel {
    fn next_request(&mut self) -> u64 {
        self.next_request += 1;
        self.next_request
    }

    /// Recomputes the cached required-field gate after a form change.
    fn refresh_required(&mut self) {
        self.required = self.form.required_fields();
    }

    /// After a successful install, the stage follows the final executable:
    /// ReadyToSave once it holds text, ReviewRequired while it is blank.
    fn follow_final_executable(&mut self) {
        if self.can_review() && matches!(self.stage, S::ReviewRequired | S::ReadyToSave) {
            self.stage = if self.review.can_save() {
                S::ReadyToSave
            } else {
                S::ReviewRequired
            };
        }
    }

    /// Copies the review draft's two fields onto the form so a retry sends
    /// what the review shows (Classic edits the same draft profile).
    fn sync_review_into_form(&mut self) {
        let draft = self.review.draft().clone();
        self.form.installed_game_executable_path = draft.executable_path;
        self.form.working_directory = draft.working_directory;
    }

    /// The profile name changed: Classic asks for the suggested prefix on
    /// every edit of a non-blank name (the screen debounces) and resets the
    /// suggestion when the name is blank.
    fn profile_name_edited(&mut self) -> Vec<InstallEffect> {
        let name = self.form.resolved_profile_name().to_owned();
        if name.is_empty() {
            self.prefix_request = None;
            self.default_prefix_path.clear();
            self.last_auto_prefix.clear();
            self.default_prefix_state = DefaultPrefixState::Idle;
            self.default_prefix_error = None;
            return Vec::new();
        }
        let request = self.next_request();
        self.prefix_request = Some(request);
        self.default_prefix_state = DefaultPrefixState::Loading;
        self.default_prefix_error = None;
        vec![E::ResolveDefaultPrefix {
            request,
            profile_name: name,
        }]
    }

    fn edit(&mut self, field: InstallField, value: String) -> Vec<InstallEffect> {
        let effects = match field {
            InstallField::InstalledGameExecutablePath => {
                // Classic `setInstalledExecutablePath`: the working
                // directory follows the executable.
                self.review.set_executable_path(value);
                self.sync_review_into_form();
                Vec::new()
            }
            InstallField::WorkingDirectory => {
                self.review.set_working_directory(value);
                self.sync_review_into_form();
                Vec::new()
            }
            InstallField::ProfileName => {
                self.form.set(field, value);
                self.profile_name_edited()
            }
            field => {
                self.form.set(field, value);
                Vec::new()
            }
        };
        self.validation.clear_field(field);
        self.refresh_required();
        self.follow_final_executable();
        effects
    }

    fn path_picked(
        &mut self,
        request: u64,
        field: InstallField,
        result: Result<Option<String>, crate::ServiceError>,
    ) -> Vec<InstallEffect> {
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

    fn select_candidate(&mut self, index: usize) -> Vec<InstallEffect> {
        if !self.review.select_candidate(index) {
            return Vec::new();
        }
        self.sync_review_into_form();
        self.validation
            .clear_field(InstallField::InstalledGameExecutablePath);
        self.follow_final_executable();
        Vec::new()
    }

    /// Clears the previous run and asks for the default prefix (when the
    /// form's is blank) or for validation.
    fn begin(&mut self) -> Vec<InstallEffect> {
        self.generation += 1;
        self.validation.clear();
        self.error = None;
        self.result = None;
        self.review = InstallReview::empty();
        self.run_id = None;
        self.has_output = false;
        self.stage = S::Preparing;
        if self.form.prefix_path.trim().is_empty() {
            // Classic `startInstall`: resolve the default prefix first and
            // validate whatever comes back.
            let request = self.next_request();
            self.pending = Some((self.generation, Step::ResolvingPrefix(request)));
            self.default_prefix_state = DefaultPrefixState::Loading;
            self.default_prefix_error = None;
            vec![E::ResolveDefaultPrefix {
                request,
                profile_name: self.form.resolved_profile_name().to_owned(),
            }]
        } else {
            self.pending = Some((self.generation, Step::Validating));
            vec![E::Validate {
                generation: self.generation,
                request: self.form.clone(),
            }]
        }
    }

    /// The generation of the start waiting on default-prefix `request`, if
    /// any.
    fn start_waiting_for(&self, request: u64) -> Option<u64> {
        match self.pending {
            Some((generation, Step::ResolvingPrefix(r))) if r == request => Some(generation),
            _ => None,
        }
    }

    /// Classic `resolveDefaultPrefixPath`: the suggestion state follows the
    /// answer; a start waiting on it validates what came back; a suggestion
    /// request fills the form while the prefix is empty or still the
    /// previous suggestion. Any other answer is stale.
    fn prefix_resolved(
        &mut self,
        request: u64,
        result: Result<String, crate::ServiceError>,
    ) -> Vec<InstallEffect> {
        let waiting = self.start_waiting_for(request);
        let is_suggestion = self.prefix_request == Some(request);
        if waiting.is_none() && !is_suggestion {
            return Vec::new();
        }
        if is_suggestion {
            self.prefix_request = None;
        }
        let previous_auto = self.last_auto_prefix.trim().to_owned();
        let resolved = match result {
            Ok(path) => {
                self.default_prefix_path.clone_from(&path);
                self.last_auto_prefix.clone_from(&path);
                self.default_prefix_state = DefaultPrefixState::Ready;
                self.default_prefix_error = None;
                Some(path)
            }
            Err(error) => {
                self.default_prefix_path.clear();
                self.last_auto_prefix.clear();
                self.default_prefix_state = DefaultPrefixState::Failed;
                self.default_prefix_error = Some(error.message);
                None
            }
        };
        let Some(generation) = waiting else {
            let current = self.form.prefix_path.trim();
            let should_apply =
                current.is_empty() || (!previous_auto.is_empty() && current == previous_auto);
            if should_apply {
                if let Some(path) = resolved {
                    self.form.prefix_path = path;
                    self.validation.clear_field(InstallField::PrefixPath);
                    self.refresh_required();
                }
            }
            return Vec::new();
        };
        if self.end_requested() {
            // Cancel landed while the prefix was being resolved: nothing starts.
            self.pending = None;
            self.stage = S::Cancelled;
            return Vec::new();
        }
        // The start's own resolution writes the form unconditionally (the
        // prefix was blank), "" on failure, and validation reports that.
        if let Some(path) = resolved {
            self.form.prefix_path = path;
        }
        self.validation.clear_field(InstallField::PrefixPath);
        self.refresh_required();
        self.pending = Some((generation, Step::Validating));
        vec![E::Validate {
            generation,
            request: self.form.clone(),
        }]
    }

    fn validated(
        &mut self,
        generation: u64,
        outcome: InstallValidationOutcome,
    ) -> Vec<InstallEffect> {
        if self.pending != Some((generation, Step::Validating)) {
            return Vec::new();
        }
        self.pending = None;
        // Cancel landed while validating: nothing starts.
        if self.end_requested() {
            self.stage = S::Cancelled;
            return Vec::new();
        }
        match outcome {
            V::Passed => {
                self.pending = Some((generation, Step::Starting));
                vec![E::Start {
                    generation,
                    request: self.form.clone(),
                }]
            }
            V::Invalid(variant) => {
                self.stage = S::Idle;
                self.validation
                    .set_field_error(variant.field(), variant.message());
                Vec::new()
            }
            V::Failed(error) => {
                self.stage = S::Idle;
                self.validation
                    .show(install_validation_target(&error), &error);
                Vec::new()
            }
        }
    }

    fn start_finished(
        &mut self,
        generation: u64,
        result: Result<InstallStart, InstallStartError>,
    ) -> Vec<InstallEffect> {
        if self.pending != Some((generation, Step::Starting)) {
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
            Ok(start) => {
                self.run_id = Some(start.run_id);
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
                    .show(install_validation_target(&error), &error);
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
        completion: Option<InstallCompletion>,
    ) -> Vec<InstallEffect> {
        if !self.tracks(run_id) {
            return Vec::new();
        }
        let ended_by_cancel = match &completion {
            None => true,
            Some(Err(error)) => error.kind == ServiceErrorKind::Cancelled,
            Some(Ok(_)) => false,
        };
        if self.end_requested() && ended_by_cancel {
            self.stage = S::Cancelled;
            self.error = None;
            return Vec::new();
        }
        match completion {
            None => {
                self.stage = S::Failed;
                self.error = Some(NO_COMPLETION.to_owned());
                Vec::new()
            }
            Some(Err(error)) => {
                self.stage = S::Failed;
                self.error = Some(error.message);
                Vec::new()
            }
            Some(Ok(result)) => {
                self.result = Some(result.clone());
                if !result.succeeded {
                    self.stage = S::Failed;
                    self.error = Some(result.message);
                    return Vec::new();
                }
                self.error = None;
                self.review = InstallReview::new(
                    &result.executable_path,
                    &result.working_directory,
                    &result.discovered_game_executable_candidates,
                );
                self.sync_review_into_form();
                self.validation
                    .clear_field(InstallField::InstalledGameExecutablePath);
                self.stage = if result.needs_executable_confirmation {
                    S::ReviewRequired
                } else {
                    S::ReadyToSave
                };
                // Classic opens the review once per finished install.
                self.review_payload()
                    .map(|payload| {
                        vec![E::OpenReview {
                            source: InstallReviewSource::InstallComplete,
                            payload,
                        }]
                    })
                    .unwrap_or_default()
            }
        }
    }

    fn cancel(&mut self) -> Vec<InstallEffect> {
        match self.stage {
            // The window's earlier install: end it, and a new one may start.
            S::Busy => {
                self.stage = S::Idle;
                vec![E::CancelRun]
            }
            S::Preparing | S::Running => {
                self.stage = S::Cancelling;
                vec![E::CancelRun]
            }
            S::Cancelling
            | S::Idle
            | S::Cancelled
            | S::ReviewRequired
            | S::ReadyToSave
            | S::Failed => Vec::new(),
        }
    }

    fn reset(&mut self) -> Vec<InstallEffect> {
        let effects = if self.is_running() {
            vec![E::CancelRun]
        } else {
            Vec::new()
        };
        self.generation += 1;
        self.pending = None;
        self.run_id = None;
        self.form = InstallGameForm::default();
        self.validation = ValidationState::default();
        self.refresh_required();
        self.stage = S::Idle;
        self.result = None;
        self.error = None;
        self.has_output = false;
        self.pick_request = None;
        self.prefix_request = None;
        self.default_prefix_path.clear();
        self.default_prefix_state = DefaultPrefixState::Idle;
        self.default_prefix_error = None;
        self.last_auto_prefix.clear();
        self.review = InstallReview::empty();
        effects
    }
}

impl ViewModel for InstallGameModel {
    type Intent = InstallIntent;
    type Effect = InstallEffect;

    fn reduce(&mut self, intent: InstallIntent) -> Vec<InstallEffect> {
        match intent {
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
            I::DefaultPrefixResolved { request, result } => self.prefix_resolved(request, result),
            I::InstallPressed => {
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
            I::SelectCandidate { index } if self.form_editable() => self.select_candidate(index),
            I::SelectCandidate { .. } => Vec::new(),
            I::OpenReviewPressed => self
                .review_payload()
                .map(|payload| {
                    vec![E::OpenReview {
                        source: InstallReviewSource::ManualVerify,
                        payload,
                    }]
                })
                .unwrap_or_default(),
            I::Reset => self.reset(),
        }
    }
}

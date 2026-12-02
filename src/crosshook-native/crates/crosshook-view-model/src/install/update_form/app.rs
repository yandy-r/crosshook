//! Conversions from the update service's request, response and completion
//! (`app` feature), and the classifiers that turn its `AppError`s into the
//! model's outcome and start-error types. The validation-error conversions
//! live in `validation::app`.
//!
//! Every struct deconstruction is exhaustive on purpose: a new core field
//! must fail to compile here instead of silently being dropped.

use crosshook_app::services::{UpdateCompletion as ServiceCompletion, UpdateGameResponse};
use crosshook_app::AppError;
use crosshook_core::update::{UpdateGameRequest, UpdateGameResult};

use super::types::{
    update_start_failure, update_validation_failure, UpdateCompletion, UpdateResult,
    UpdateStartError, UpdateValidationOutcome,
};
use super::UpdateGameForm;

impl From<UpdateGameForm> for UpdateGameRequest {
    fn from(form: UpdateGameForm) -> Self {
        let UpdateGameForm {
            profile_name,
            updater_path,
            proton_path,
            prefix_path,
            steam_client_install_path,
        } = form;
        Self {
            profile_name,
            updater_path,
            proton_path,
            prefix_path,
            steam_client_install_path,
        }
    }
}

impl From<UpdateGameResponse> for UpdateResult {
    fn from(response: UpdateGameResponse) -> Self {
        let UpdateGameResponse { result, run_id } = response;
        // `succeeded` is always true on this path: a failed spawn rejects
        // the start instead of answering.
        let UpdateGameResult {
            succeeded,
            message,
            helper_log_path,
        } = result;
        Self {
            succeeded,
            message,
            helper_log_path,
            run_id,
        }
    }
}

impl From<ServiceCompletion> for UpdateCompletion {
    fn from(done: ServiceCompletion) -> Self {
        let ServiceCompletion { code, signal } = done;
        Self { code, signal }
    }
}

/// The model's view of `UpdateService::validate`'s answer.
pub fn update_validation_outcome(result: Result<(), AppError>) -> UpdateValidationOutcome {
    match result {
        Ok(()) => UpdateValidationOutcome::Passed,
        Err(error) => update_validation_failure(error.into()),
    }
}

/// The model's view of a failed `UpdateService::start_owned`.
pub fn update_start_error(error: AppError) -> UpdateStartError {
    update_start_failure(error.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::install::validation::UpdateValidationError;
    use crate::ServiceErrorKind;

    #[test]
    fn the_form_is_the_request_and_the_response_is_the_result() {
        let form = UpdateGameForm {
            profile_name: "game".to_owned(),
            updater_path: "/mnt/media/update.exe".to_owned(),
            proton_path: "/proton/proton".to_owned(),
            prefix_path: "/prefixes/game".to_owned(),
            steam_client_install_path: String::new(),
        };
        let request = UpdateGameRequest::from(form.clone());
        assert_eq!(request.profile_name, "game");
        assert_eq!(request.updater_path, "/mnt/media/update.exe");
        assert_eq!(request.proton_path, "/proton/proton");
        assert_eq!(request.prefix_path, "/prefixes/game");
        assert_eq!(request.steam_client_install_path, "");

        let response = UpdateGameResponse {
            result: UpdateGameResult {
                succeeded: true,
                message: "Update executable launched.".to_owned(),
                helper_log_path: "/logs/update.log".to_owned(),
            },
            run_id: "job-9".to_owned(),
        };
        let result = UpdateResult::from(response);
        assert_eq!(result.message, "Update executable launched.");
        assert_eq!(result.helper_log_path, "/logs/update.log");
        assert_eq!(result.run_id, "job-9");
        assert!(result.succeeded);
    }

    #[test]
    fn the_completion_keeps_code_and_signal_and_the_app_classifies_errors() {
        let signalled = UpdateCompletion::from(ServiceCompletion {
            code: None,
            signal: Some(15),
        });
        assert_eq!(
            signalled.failure().as_deref(),
            Some("Update process was terminated by a signal.")
        );
        let failed = UpdateCompletion::from(ServiceCompletion {
            code: Some(3),
            signal: None,
        });
        assert_eq!(
            failed.failure().as_deref(),
            Some("Update process exited with code 3.")
        );

        assert_eq!(
            update_validation_outcome(Ok(())),
            UpdateValidationOutcome::Passed
        );
        assert_eq!(
            update_validation_outcome(Err(AppError::validation(
                "prefix_path",
                "The prefix path must be a directory."
            ))),
            UpdateValidationOutcome::Invalid(UpdateValidationError::PrefixPathNotDirectory)
        );
        let io = update_validation_outcome(Err(std::io::Error::other("boom").into()));
        assert!(
            matches!(io, UpdateValidationOutcome::Failed(ref e) if e.kind == ServiceErrorKind::Io)
        );

        let io = update_start_error(std::io::Error::other("disk").into());
        assert!(matches!(io, UpdateStartError::Runtime(ref e) if e.kind == ServiceErrorKind::Io));
        let field = update_start_error(AppError::validation("updater_path", "odd text"));
        assert!(
            matches!(field, UpdateStartError::Field(ref e) if e.kind == ServiceErrorKind::Validation { field: "updater_path" })
        );
        assert_eq!(
            update_start_error(AppError::validation(
                "updater_path",
                "The updater executable path is required."
            )),
            UpdateStartError::Validation(UpdateValidationError::UpdaterPathRequired)
        );
    }
}

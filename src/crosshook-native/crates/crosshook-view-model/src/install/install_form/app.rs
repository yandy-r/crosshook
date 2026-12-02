//! Conversions from the install service's request and result (`app`
//! feature), and the classifiers that turn its `AppError`s into the model's
//! outcome and start-error types. The validation-error conversions live in
//! `validation::app`.
//!
//! Every struct deconstruction is exhaustive on purpose: a new core field
//! must fail to compile here instead of silently being dropped.

use crosshook_app::AppError;
use crosshook_core::install::{InstallGameRequest, InstallGameResult};

use crate::install::review::review_draft;

use super::types::{
    install_start_failure, install_validation_failure, InstallResult, InstallStartError,
    InstallValidationOutcome,
};
use super::InstallGameForm;

impl From<InstallGameForm> for InstallGameRequest {
    fn from(form: InstallGameForm) -> Self {
        let InstallGameForm {
            profile_name,
            display_name,
            installer_path,
            trainer_path,
            proton_path,
            prefix_path,
            installed_game_executable_path,
            launcher_icon_path,
            custom_cover_art_path,
            runner_method,
            steam_app_id,
            custom_portrait_art_path,
            custom_background_art_path,
            working_directory,
        } = form;
        Self {
            profile_name,
            display_name,
            installer_path,
            trainer_path,
            proton_path,
            prefix_path,
            installed_game_executable_path,
            launcher_icon_path,
            custom_cover_art_path,
            runner_method,
            steam_app_id,
            custom_portrait_art_path,
            custom_background_art_path,
            working_directory,
        }
    }
}

impl From<InstallGameResult> for InstallResult {
    fn from(result: InstallGameResult) -> Self {
        let InstallGameResult {
            succeeded,
            message,
            helper_log_path,
            profile_name,
            needs_executable_confirmation,
            discovered_game_executable_candidates,
            profile,
        } = result;
        // The review reads two fields of the generated profile; the bridge
        // keeps the profile itself for the review handoff.
        let review = review_draft(&profile);
        Self {
            succeeded,
            message,
            helper_log_path,
            profile_name,
            needs_executable_confirmation,
            discovered_game_executable_candidates,
            executable_path: review.executable_path,
            working_directory: review.working_directory,
        }
    }
}

/// The model's view of `InstallService::validate`'s answer.
pub fn install_validation_outcome(result: Result<(), AppError>) -> InstallValidationOutcome {
    match result {
        Ok(()) => InstallValidationOutcome::Passed,
        Err(error) => install_validation_failure(error.into()),
    }
}

/// The model's view of a failed `InstallService::start_owned`.
pub fn install_start_error(error: AppError) -> InstallStartError {
    install_start_failure(error.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::install::validation::{InstallField, InstallValidationError};
    use crate::ServiceErrorKind;

    #[test]
    fn the_form_is_the_request_field_for_field() {
        let mut form = InstallGameForm::default();
        for (index, field) in InstallField::ALL.into_iter().enumerate() {
            form.set(field, format!("value-{index}"));
        }
        let request = InstallGameRequest::from(form);
        let texts = [
            &request.profile_name,
            &request.display_name,
            &request.installer_path,
            &request.trainer_path,
            &request.proton_path,
            &request.prefix_path,
            &request.installed_game_executable_path,
            &request.launcher_icon_path,
            &request.custom_cover_art_path,
            &request.runner_method,
            &request.steam_app_id,
            &request.custom_portrait_art_path,
            &request.custom_background_art_path,
            &request.working_directory,
        ];
        for (index, text) in texts.iter().enumerate() {
            assert_eq!(
                *text,
                &format!("value-{index}"),
                "{:?}",
                InstallField::ALL[index]
            );
        }
        let default = InstallGameRequest::from(InstallGameForm::default());
        assert_eq!(default.runner_method, "proton_run");
        assert!(default.installer_path.is_empty());
        assert!(default.working_directory.is_empty());
    }

    #[test]
    fn the_result_carries_the_review_seed() {
        let mut profile = crosshook_core::profile::GameProfile::default();
        profile.game.executable_path = "/pfx/drive_c/Game/Game.exe".to_owned();
        profile.runtime.working_directory = "/pfx/drive_c/Game".to_owned();
        let result = InstallResult::from(InstallGameResult {
            succeeded: true,
            message: "Installer completed. Review the generated profile.".to_owned(),
            helper_log_path: "/logs/install.log".to_owned(),
            profile_name: "game".to_owned(),
            needs_executable_confirmation: true,
            discovered_game_executable_candidates: vec!["/pfx/drive_c/Game/Game.exe".to_owned()],
            profile,
        });
        assert_eq!(result.executable_path, "/pfx/drive_c/Game/Game.exe");
        assert_eq!(result.working_directory, "/pfx/drive_c/Game");
        assert_eq!(result.helper_log_path, "/logs/install.log");
        assert_eq!(result.discovered_game_executable_candidates.len(), 1);
    }

    #[test]
    fn the_app_wrappers_reach_the_pure_classifiers() {
        // Only `validation` and the `io::Error` conversion build an
        // `AppError` from outside the crate; the pure classifier
        // (`install_start_failure`) covers the other kinds.
        assert_eq!(
            install_validation_outcome(Ok(())),
            InstallValidationOutcome::Passed
        );
        assert_eq!(
            install_validation_outcome(Err(AppError::validation(
                "installer_path",
                "An installer path is required."
            ))),
            InstallValidationOutcome::Invalid(InstallValidationError::InstallerPathRequired)
        );
        let io = install_validation_outcome(Err(std::io::Error::other("boom").into()));
        assert!(
            matches!(io, InstallValidationOutcome::Failed(ref e) if e.kind == ServiceErrorKind::Io)
        );

        let io = install_start_error(std::io::Error::other("disk").into());
        assert!(matches!(io, InstallStartError::Runtime(ref e) if e.kind == ServiceErrorKind::Io));
        let file = install_start_error(AppError::validation(
            "prefix_path",
            "The selected prefix path '/p' already exists as a file. Choose a directory path instead.",
        ));
        assert!(
            matches!(file, InstallStartError::Field(ref e) if e.kind == ServiceErrorKind::Validation { field: "prefix_path" })
        );
        assert_eq!(
            install_start_error(AppError::validation(
                "proton_path",
                "A Proton path is required."
            )),
            InstallStartError::Validation(InstallValidationError::ProtonPathRequired)
        );
    }
}

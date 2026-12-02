//! Conversions from the run-executable service's types (`app` feature).
//!
//! Every enum `match` and struct deconstruction is exhaustive on purpose: a
//! new core variant or field must fail to compile here instead of silently
//! mapping to something else.

use crosshook_app::services::{RunCompletion as ServiceCompletion, RunExecutableResponse};
use crosshook_core::run_executable::{
    RunExecutableRequest, RunExecutableResult, RunExecutableValidationError as Core,
};

use super::types::{RunCompletion, RunExecutableForm, RunResult, RunValidationError};

impl From<RunExecutableForm> for RunExecutableRequest {
    fn from(form: RunExecutableForm) -> Self {
        let RunExecutableForm {
            executable_path,
            proton_path,
            prefix_path,
            working_directory,
            steam_client_install_path,
        } = form;
        Self {
            executable_path,
            proton_path,
            prefix_path,
            working_directory,
            steam_client_install_path,
        }
    }
}

impl From<RunExecutableResponse> for RunResult {
    fn from(response: RunExecutableResponse) -> Self {
        let RunExecutableResponse { result, run_id } = response;
        // `succeeded` is always true on this path: a failed spawn rejects the
        // start instead of answering.
        let RunExecutableResult {
            succeeded: _,
            message,
            helper_log_path,
            resolved_prefix_path,
        } = result;
        Self {
            message,
            helper_log_path,
            resolved_prefix_path,
            run_id,
        }
    }
}

impl From<Core> for RunValidationError {
    fn from(error: Core) -> Self {
        use RunValidationError as V;
        match error {
            Core::ExecutablePathRequired => V::ExecutablePathRequired,
            Core::ExecutablePathNotAbsolute => V::ExecutablePathNotAbsolute,
            Core::ExecutablePathMissing => V::ExecutablePathMissing,
            Core::ExecutablePathNotFile => V::ExecutablePathNotFile,
            Core::ExecutablePathNotWindowsExecutable => V::ExecutablePathNotWindowsExecutable,
            Core::ProtonPathRequired => V::ProtonPathRequired,
            Core::ProtonPathNotAbsolute => V::ProtonPathNotAbsolute,
            Core::ProtonPathMissing => V::ProtonPathMissing,
            Core::ProtonPathNotExecutable => V::ProtonPathNotExecutable,
            Core::PrefixPathNotAbsolute => V::PrefixPathNotAbsolute,
            Core::PrefixPathMissing => V::PrefixPathMissing,
            Core::PrefixPathNotDirectory => V::PrefixPathNotDirectory,
        }
    }
}

impl From<&Core> for RunValidationError {
    fn from(error: &Core) -> Self {
        Self::from(error.clone())
    }
}

impl From<ServiceCompletion> for RunCompletion {
    fn from(done: ServiceCompletion) -> Self {
        let ServiceCompletion { code, signal } = done;
        Self { code, signal }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The fixed texts are the backend's own: a drifted message would show
    /// the UI's wording for one path and the backend's for another.
    #[test]
    fn every_validation_variant_mirrors_its_field_message_and_wire_name() {
        for (index, variant) in RunValidationError::ALL.iter().copied().enumerate() {
            let core: Core = serde_json::from_value(serde_json::json!(core_wire_names()[index]))
                .expect("the wire fixture deserializes");
            assert_eq!(RunValidationError::from(core.clone()), variant, "{core:?}");
            assert_eq!(RunValidationError::from(&core), variant, "{core:?}");
            assert_eq!(variant.message(), core.message(), "{core:?}");
            assert_eq!(variant.field().id(), core.field(), "{core:?}");
            let wire = serde_json::to_value(&core).expect("serializes");
            assert_eq!(
                wire,
                serde_json::json!(core_wire_names()[index]),
                "{core:?}"
            );
        }
    }

    #[test]
    fn the_form_is_the_request_and_the_response_is_the_result() {
        let form = RunExecutableForm {
            executable_path: "/mnt/media/setup.exe".to_owned(),
            proton_path: "/proton/proton".to_owned(),
            prefix_path: String::new(),
            working_directory: "/mnt/media".to_owned(),
            steam_client_install_path: String::new(),
        };
        let request = RunExecutableRequest::from(form.clone());
        assert_eq!(request.executable_path, form.executable_path);
        assert_eq!(request.proton_path, form.proton_path);
        assert_eq!(request.prefix_path, "");
        assert_eq!(request.working_directory, "/mnt/media");
        assert_eq!(request.steam_client_install_path, "");

        let response = RunExecutableResponse {
            result: crosshook_core::run_executable::RunExecutableResult {
                succeeded: true,
                message: "Executable launched.".to_owned(),
                helper_log_path: "/logs/run.log".to_owned(),
                resolved_prefix_path: "/prefixes/_run-adhoc/setup".to_owned(),
            },
            run_id: "job-7".to_owned(),
        };
        let result = RunResult::from(response);
        assert_eq!(result.message, "Executable launched.");
        assert_eq!(result.helper_log_path, "/logs/run.log");
        assert_eq!(result.resolved_prefix_path, "/prefixes/_run-adhoc/setup");
        assert_eq!(result.run_id, "job-7");
    }

    #[test]
    fn the_completion_keeps_code_and_signal() {
        let done = RunCompletion::from(ServiceCompletion {
            code: None,
            signal: Some(15),
        });
        assert_eq!(
            done.failure().as_deref(),
            Some("Run process was terminated by signal 15.")
        );
    }

    /// The backend's snake_case names, in `Core`'s declaration order.
    fn core_wire_names() -> [&'static str; 12] {
        [
            "executable_path_required",
            "executable_path_not_absolute",
            "executable_path_missing",
            "executable_path_not_file",
            "executable_path_not_windows_executable",
            "proton_path_required",
            "proton_path_not_absolute",
            "proton_path_missing",
            "proton_path_not_executable",
            "prefix_path_not_absolute",
            "prefix_path_missing",
            "prefix_path_not_directory",
        ]
    }
}

//! Launch-request path checks: the shared sandbox-or-host view in
//! [`crate::platform`] (see `platform/host_view.rs`).

pub(crate) use crate::platform::{
    path_exists_visible_or_host, path_is_dir_visible_or_host, path_is_executable_visible_or_host,
    path_is_file_visible_or_host,
};

use super::error::ValidationError;

pub(crate) fn require_directory(
    value: &str,
    required_error: ValidationError,
    missing_error: ValidationError,
    not_directory_error: ValidationError,
) -> Result<(), ValidationError> {
    if value.is_empty() {
        return Err(required_error);
    }

    if !path_is_dir_visible_or_host(value) {
        if !path_exists_visible_or_host(value) {
            return Err(missing_error);
        }
        return Err(not_directory_error);
    }

    Ok(())
}

pub(crate) fn require_executable_file(
    value: &str,
    required_error: ValidationError,
    missing_error: ValidationError,
    not_executable_error: ValidationError,
) -> Result<(), ValidationError> {
    if value.is_empty() {
        return Err(required_error);
    }

    if !path_is_executable_visible_or_host(value) {
        if !path_exists_visible_or_host(value) {
            return Err(missing_error);
        }
        return Err(not_executable_error);
    }

    Ok(())
}

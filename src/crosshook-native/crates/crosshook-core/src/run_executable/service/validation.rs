use std::path::Path;

use crate::platform::{
    normalize_flatpak_host_path, path_exists_visible_or_host_with,
    path_is_dir_visible_or_host_with, path_is_executable_visible_or_host_with,
    path_is_file_visible_or_host_with, GatewayHostPathProbe, HostPathProbe,
};
use crate::run_executable::RunExecutableValidationError;

pub fn validate_run_executable_request(
    request: &crate::run_executable::RunExecutableRequest,
) -> Result<(), RunExecutableValidationError> {
    validate_run_executable_request_with(request, &GatewayHostPathProbe)
}

/// [`validate_run_executable_request`] with the host view injected: each
/// check looks at the sandbox view and then the host.
pub(crate) fn validate_run_executable_request_with(
    request: &crate::run_executable::RunExecutableRequest,
    probe: &dyn HostPathProbe,
) -> Result<(), RunExecutableValidationError> {
    validate_executable_path(request.executable_path.trim(), probe)?;
    validate_proton_path(request.proton_path.trim(), probe)?;
    validate_optional_prefix_path(request.prefix_path.trim(), probe)?;

    Ok(())
}

fn validate_executable_path(
    path: &str,
    probe: &dyn HostPathProbe,
) -> Result<(), RunExecutableValidationError> {
    let normalized_path = normalize_flatpak_host_path(path);
    if normalized_path.is_empty() {
        return Err(RunExecutableValidationError::ExecutablePathRequired);
    }

    let path = Path::new(normalized_path.trim());
    if !path.is_absolute() {
        return Err(RunExecutableValidationError::ExecutablePathNotAbsolute);
    }
    if !path_is_file_visible_or_host_with(probe, normalized_path.trim()) {
        if !path_exists_visible_or_host_with(probe, normalized_path.trim()) {
            return Err(RunExecutableValidationError::ExecutablePathMissing);
        }
        return Err(RunExecutableValidationError::ExecutablePathNotFile);
    }
    if !is_windows_runnable_executable(path) {
        return Err(RunExecutableValidationError::ExecutablePathNotWindowsExecutable);
    }

    Ok(())
}

fn validate_proton_path(
    path: &str,
    probe: &dyn HostPathProbe,
) -> Result<(), RunExecutableValidationError> {
    let normalized_path = normalize_flatpak_host_path(path);
    if normalized_path.is_empty() {
        return Err(RunExecutableValidationError::ProtonPathRequired);
    }

    let path = Path::new(normalized_path.trim());
    if !path.is_absolute() {
        return Err(RunExecutableValidationError::ProtonPathNotAbsolute);
    }
    if !path_is_executable_visible_or_host_with(probe, normalized_path.trim()) {
        if !path_exists_visible_or_host_with(probe, normalized_path.trim()) {
            return Err(RunExecutableValidationError::ProtonPathMissing);
        }
        return Err(RunExecutableValidationError::ProtonPathNotExecutable);
    }

    Ok(())
}

fn validate_optional_prefix_path(
    path: &str,
    probe: &dyn HostPathProbe,
) -> Result<(), RunExecutableValidationError> {
    let normalized_path = normalize_flatpak_host_path(path);
    if normalized_path.is_empty() {
        return Ok(());
    }

    let path = Path::new(normalized_path.trim());
    if !path.is_absolute() {
        return Err(RunExecutableValidationError::PrefixPathNotAbsolute);
    }
    if !path_is_dir_visible_or_host_with(probe, normalized_path.trim()) {
        if !path_exists_visible_or_host_with(probe, normalized_path.trim()) {
            return Err(RunExecutableValidationError::PrefixPathMissing);
        }
        return Err(RunExecutableValidationError::PrefixPathNotDirectory);
    }

    Ok(())
}

fn is_windows_runnable_executable(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            extension.eq_ignore_ascii_case("exe") || extension.eq_ignore_ascii_case("msi")
        })
}

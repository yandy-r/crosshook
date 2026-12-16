//! YAN-1527: the strict launch gate (`validate`) rejects the gamescope
//! problems the preview (`validate_all`) reports as fatal.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use crate::launch::request::{
    validate, validate_all, validate_with_command_probe, LaunchRequest, ValidationError,
    ValidationSeverity,
};
use crate::launch::test_support::{
    native_request, proton_request, steam_request, ScopedCommandSearchPath,
};
use crate::profile::GamescopeConfig;

/// A command search dir holding an executable `gamescope` stub.
fn gamescope_bin_dir() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("gamescope");
    fs::write(&path, "#!/bin/sh\nexit 0\n").unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    dir
}

/// Enabled with a complete resolution; `allow_nested` keeps the runner's own
/// gamescope session (a warning only) out of the result.
fn valid_config() -> GamescopeConfig {
    GamescopeConfig {
        enabled: true,
        allow_nested: true,
        internal_width: Some(1280),
        internal_height: Some(720),
        ..Default::default()
    }
}

fn validate_on(request: &LaunchRequest, search_path: &Path) -> Result<(), ValidationError> {
    let _path = ScopedCommandSearchPath::new(search_path);
    validate(request)
}

/// The preview's fatal gamescope codes for `request`, under `search_path`.
fn preview_fatal_gamescope_codes(request: &LaunchRequest, search_path: &Path) -> Vec<String> {
    let _path = ScopedCommandSearchPath::new(search_path);
    validate_all(request)
        .into_iter()
        .filter(|issue| issue.severity == ValidationSeverity::Fatal)
        .filter_map(|issue| issue.code)
        .filter(|code| code.starts_with("gamescope_"))
        .collect()
}

#[test]
fn validate_accepts_a_valid_gamescope_config() {
    let bin = gamescope_bin_dir();
    let (_td, mut request) = proton_request();
    request.gamescope = valid_config();
    assert_eq!(validate_on(&request, bin.path()), Ok(()));

    let (_td, mut request) = steam_request();
    request.gamescope = valid_config();
    assert_eq!(validate_on(&request, bin.path()), Ok(()));
}

#[test]
fn validate_ignores_a_disabled_gamescope_config() {
    let empty = tempfile::tempdir().unwrap();
    let (_td, mut request) = proton_request();
    request.gamescope = GamescopeConfig {
        enabled: false,
        fullscreen: true,
        borderless: true,
        internal_width: Some(1280),
        ..Default::default()
    };
    assert_eq!(validate_on(&request, empty.path()), Ok(()));
}

#[test]
fn validate_rejects_a_missing_gamescope_binary() {
    let empty = tempfile::tempdir().unwrap();
    let (_td, mut request) = proton_request();
    request.gamescope = valid_config();
    assert_eq!(
        validate_on(&request, empty.path()),
        Err(ValidationError::GamescopeBinaryMissing)
    );
}

#[test]
fn validate_rejects_an_incomplete_resolution_pair() {
    let bin = gamescope_bin_dir();
    let (_td, mut request) = proton_request();
    request.gamescope = GamescopeConfig {
        internal_height: None,
        ..valid_config()
    };
    assert_eq!(
        validate_on(&request, bin.path()),
        Err(ValidationError::GamescopeResolutionPairIncomplete {
            pair: "internal".into()
        })
    );

    request.gamescope = GamescopeConfig {
        output_width: Some(1920),
        ..valid_config()
    };
    assert_eq!(
        validate_on(&request, bin.path()),
        Err(ValidationError::GamescopeResolutionPairIncomplete {
            pair: "output".into()
        })
    );
}

#[test]
fn validate_rejects_out_of_range_fsr_sharpness() {
    let bin = gamescope_bin_dir();
    let (_td, mut request) = proton_request();
    request.gamescope = GamescopeConfig {
        fsr_sharpness: Some(21),
        ..valid_config()
    };
    assert_eq!(
        validate_on(&request, bin.path()),
        Err(ValidationError::GamescopeFsrSharpnessOutOfRange(21))
    );
}

#[test]
fn validate_rejects_fullscreen_with_borderless() {
    let bin = gamescope_bin_dir();
    let (_td, mut request) = steam_request();
    request.gamescope = GamescopeConfig {
        fullscreen: true,
        borderless: true,
        ..valid_config()
    };
    assert_eq!(
        validate_on(&request, bin.path()),
        Err(ValidationError::GamescopeFullscreenBorderlessConflict)
    );
}

#[test]
fn validate_rejects_gamescope_for_native() {
    let bin = gamescope_bin_dir();
    let (_td, mut request) = native_request();
    request.gamescope = valid_config();
    assert_eq!(
        validate_on(&request, bin.path()),
        Err(ValidationError::GamescopeNotSupportedForMethod(
            "native".into()
        ))
    );
}

#[test]
fn trainer_only_validate_checks_the_trainer_gamescope() {
    let bin = gamescope_bin_dir();
    let (_td, mut request) = proton_request();
    request.launch_trainer_only = true;
    request.launch_game_only = false;
    request.gamescope = GamescopeConfig::default();
    request.trainer_gamescope = Some(GamescopeConfig {
        internal_height: None,
        ..valid_config()
    });
    assert_eq!(
        validate_on(&request, bin.path()),
        Err(ValidationError::GamescopeResolutionPairIncomplete {
            pair: "internal".into()
        })
    );
}

#[test]
fn validate_fails_whenever_the_preview_reports_a_fatal_gamescope_issue() {
    let bin = gamescope_bin_dir();
    let empty = tempfile::tempdir().unwrap();
    let broken = [
        GamescopeConfig {
            internal_width: None,
            ..valid_config()
        },
        GamescopeConfig {
            fsr_sharpness: Some(40),
            ..valid_config()
        },
        GamescopeConfig {
            fullscreen: true,
            borderless: true,
            ..valid_config()
        },
    ];
    for config in broken {
        let (_td, mut request) = proton_request();
        request.gamescope = config;
        for search_path in [bin.path(), empty.path()] {
            let fatal = preview_fatal_gamescope_codes(&request, search_path);
            let gate = validate_on(&request, search_path);
            assert!(!fatal.is_empty(), "{:?}", request.gamescope);
            let error = gate.expect_err("the gate must reject what the preview calls fatal");
            assert_eq!(
                error.code(),
                fatal[0],
                "first fatal issue is the gate's error"
            );
        }
    }
}

#[test]
fn validate_with_command_probe_uses_the_injected_probe() {
    let (_td, mut request) = proton_request();
    request.gamescope = valid_config();
    assert_eq!(
        validate_with_command_probe(&request, |tool| tool == "gamescope"),
        Ok(())
    );
    assert_eq!(
        validate_with_command_probe(&request, |_| false),
        Err(ValidationError::GamescopeBinaryMissing)
    );
}

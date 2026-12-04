use super::super::{SteamExternalLauncherExportError, SteamExternalLauncherExportValidationError};

#[test]
fn invalid_request_display_preserves_validation_context() {
    let error = SteamExternalLauncherExportError::InvalidRequest(
        SteamExternalLauncherExportValidationError::UnsupportedMethod("native".to_string()),
    );

    assert_eq!(
        error.to_string(),
        "External launcher export only supports steam_applaunch and proton_run, not 'native'."
    );
}

mod host_view_icon {
    use super::super::super::types::validate_with;
    use super::super::super::SteamExternalLauncherExportValidationError;
    use super::super::fixtures::make_gamescope_request;
    use crate::platform::FakeHostPathProbe;
    use crate::profile::{GamescopeConfig, TrainerLoadingMode};

    const HOST_ONLY_ICON: &str = "/crosshook-yan1877-host-only/icons/game.png";

    fn request_with_icon(icon: &str) -> super::super::super::SteamExternalLauncherExportRequest {
        let mut request = make_gamescope_request(
            GamescopeConfig::default(),
            TrainerLoadingMode::SourceDirectory,
        );
        request.launcher_icon_path = icon.to_string();
        request
    }

    #[test]
    fn launcher_icon_visible_only_on_the_host_is_accepted() {
        assert!(!std::path::Path::new(HOST_ONLY_ICON).exists());
        let probe = FakeHostPathProbe::default().with_file(HOST_ONLY_ICON);
        assert_eq!(
            validate_with(&request_with_icon(HOST_ONLY_ICON), &probe),
            Ok(())
        );
    }

    #[test]
    fn launcher_icon_missing_on_the_host_too_is_rejected() {
        assert_eq!(
            validate_with(
                &request_with_icon(HOST_ONLY_ICON),
                &FakeHostPathProbe::default()
            ),
            Err(SteamExternalLauncherExportValidationError::LauncherIconPathNotFound)
        );
    }
}

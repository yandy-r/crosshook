//! The Library's Import from Steam calls over `SteamLibraryService`.
//!
//! The scan and the import resolve the Steam client path the way Classic's
//! `useSteamImportFlow` does with the discovered default
//! (`SteamService::default_client_install_path`), and pass `None` when none is
//! found so the backend falls back to its default roots. The import sends only
//! App IDs: the service scans again and builds every profile itself, writing
//! through the shared `ProfileWriter`, whose `profiles-changed` event reloads
//! the Library. Paths stay here; the view-model only sees display fields.

use crosshook_app::services::steam_library::{
    SteamLibraryGame, SteamLibraryImportResult, SteamLibraryScanResult, SteamLibrarySkippedApp,
};
use crosshook_core::steam::SteamAppSkipReason;
use crosshook_view_model::library::steam_import::{
    SteamGame, SteamImportFailure, SteamImportResult, SteamImportedProfile, SteamScan,
    SteamSkipReason, SteamSkippedApp,
};
use crosshook_view_model::ServiceError;

use crate::bridge::call::LocalFuture;
use crate::bridge::Session;

/// The service calls the Import from Steam dialog needs.
pub trait SteamImportPort: 'static {
    /// Scans the installed Steam libraries without writing.
    fn scan(&self) -> LocalFuture<Result<SteamScan, ServiceError>>;
    /// Imports the games with these App IDs as new profiles.
    fn import(&self, app_ids: Vec<String>) -> LocalFuture<Result<SteamImportResult, ServiceError>>;
}

/// The production port over the session's `SteamLibraryService`.
#[derive(Clone)]
pub struct AppSteamImport {
    session: Session,
}

impl AppSteamImport {
    /// A port over the bootstrapped app.
    pub fn new(session: Session) -> Self {
        Self { session }
    }
}

impl SteamImportPort for AppSteamImport {
    fn scan(&self) -> LocalFuture<Result<SteamScan, ServiceError>> {
        let app = self.session.app().clone();
        let work = self.session.run(async move {
            let services = app.services();
            let path = client_path(services.steam.default_client_install_path().await);
            services.steam_library.scan(path).await.map(display_scan)
        });
        Box::pin(async move { Ok(work.await??) })
    }

    fn import(&self, app_ids: Vec<String>) -> LocalFuture<Result<SteamImportResult, ServiceError>> {
        let app = self.session.app().clone();
        let work = self.session.run(async move {
            let services = app.services();
            let path = client_path(services.steam.default_client_install_path().await);
            services
                .steam_library
                .import(app_ids, path)
                .await
                .map(display_result)
        });
        Box::pin(async move { Ok(work.await??) })
    }
}

/// A blank discovered path means "let the backend discover Steam" (Classic
/// `normalizeSteamPath`).
fn client_path(discovered: String) -> Option<String> {
    let trimmed = discovered.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

fn display_game(game: SteamLibraryGame) -> SteamGame {
    SteamGame {
        app_id: game.app_id,
        name: game.name,
        existing_profile: game.existing_profile,
        has_executable: game.executable_path.is_some(),
        has_proton: game.proton_path.is_some(),
    }
}

fn skip_reason(reason: SteamAppSkipReason) -> SteamSkipReason {
    match reason {
        SteamAppSkipReason::Tool => SteamSkipReason::Tool,
        SteamAppSkipReason::NativeLinux => SteamSkipReason::NativeLinux,
        SteamAppSkipReason::NotFullyInstalled => SteamSkipReason::NotFullyInstalled,
        SteamAppSkipReason::InvalidManifest => SteamSkipReason::InvalidManifest,
        SteamAppSkipReason::Duplicate => SteamSkipReason::Duplicate,
    }
}

fn display_skipped(app: SteamLibrarySkippedApp) -> SteamSkippedApp {
    SteamSkippedApp {
        app_id: app.app_id,
        name: app.name,
        reason: skip_reason(app.reason),
    }
}

fn display_scan(scan: SteamLibraryScanResult) -> SteamScan {
    SteamScan {
        games: scan.games.into_iter().map(display_game).collect(),
        skipped: scan.skipped.into_iter().map(display_skipped).collect(),
        diagnostics: scan.diagnostics,
    }
}

fn display_result(result: SteamLibraryImportResult) -> SteamImportResult {
    SteamImportResult {
        imported: result
            .imported
            .into_iter()
            .map(|entry| SteamImportedProfile {
                app_id: entry.app_id,
                profile_name: entry.profile_name,
            })
            .collect(),
        skipped: result.skipped.len(),
        failed: result
            .failed
            .into_iter()
            .map(|failure| SteamImportFailure {
                app_id: failure.app_id,
                error: failure.error,
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use crosshook_app::services::steam_library::{
        SteamLibraryImportFailure, SteamLibraryImportSkipReason, SteamLibraryImportSkipped,
        SteamLibraryImportedProfile,
    };

    use super::*;

    fn game(app_id: &str, exe: Option<&str>, proton: Option<&str>) -> SteamLibraryGame {
        SteamLibraryGame {
            app_id: app_id.to_owned(),
            name: format!("Game {app_id}"),
            install_dir: format!("/steam/steamapps/common/{app_id}"),
            library_path: "/steam".to_owned(),
            compatdata_path: format!("/steam/steamapps/compatdata/{app_id}"),
            proton_path: proton.map(str::to_owned),
            executable_path: exe.map(str::to_owned),
            existing_profile: None,
        }
    }

    #[test]
    fn a_scan_keeps_display_fields_and_drops_paths() {
        let mut owned = game("30", Some("/g/30.exe"), None);
        owned.existing_profile = Some("thirty".to_owned());
        let scan = display_scan(SteamLibraryScanResult {
            games: vec![game("10", None, Some("/proton")), owned],
            skipped: vec![SteamLibrarySkippedApp {
                app_id: "40".to_owned(),
                name: "Proton 9.0".to_owned(),
                reason: SteamAppSkipReason::Tool,
            }],
            diagnostics: vec!["one library unreadable".to_owned()],
        });
        assert_eq!(
            scan.games,
            [
                SteamGame {
                    app_id: "10".to_owned(),
                    name: "Game 10".to_owned(),
                    existing_profile: None,
                    has_executable: false,
                    has_proton: true,
                },
                SteamGame {
                    app_id: "30".to_owned(),
                    name: "Game 30".to_owned(),
                    existing_profile: Some("thirty".to_owned()),
                    has_executable: true,
                    has_proton: false,
                },
            ]
        );
        assert_eq!(scan.skipped[0].reason, SteamSkipReason::Tool);
        assert_eq!(scan.diagnostics, ["one library unreadable"]);
    }

    #[test]
    fn every_skip_reason_maps() {
        let pairs = [
            (SteamAppSkipReason::Tool, SteamSkipReason::Tool),
            (
                SteamAppSkipReason::NativeLinux,
                SteamSkipReason::NativeLinux,
            ),
            (
                SteamAppSkipReason::NotFullyInstalled,
                SteamSkipReason::NotFullyInstalled,
            ),
            (
                SteamAppSkipReason::InvalidManifest,
                SteamSkipReason::InvalidManifest,
            ),
            (SteamAppSkipReason::Duplicate, SteamSkipReason::Duplicate),
        ];
        for (core, view) in pairs {
            assert_eq!(skip_reason(core), view);
        }
    }

    #[test]
    fn an_import_result_counts_its_skips() {
        let result = display_result(SteamLibraryImportResult {
            imported: vec![SteamLibraryImportedProfile {
                app_id: "10".to_owned(),
                profile_name: "game-10".to_owned(),
            }],
            skipped: vec![
                SteamLibraryImportSkipped {
                    app_id: "20".to_owned(),
                    reason: SteamLibraryImportSkipReason::NotFound,
                },
                SteamLibraryImportSkipped {
                    app_id: "30".to_owned(),
                    reason: SteamLibraryImportSkipReason::AlreadyImported,
                },
            ],
            failed: vec![SteamLibraryImportFailure {
                app_id: "40".to_owned(),
                error: "profile could not be saved".to_owned(),
            }],
        });
        assert_eq!(result.imported[0].profile_name, "game-10");
        assert_eq!(result.skipped, 2);
        assert_eq!(result.failed[0].error, "profile could not be saved");
    }

    #[test]
    fn a_blank_discovered_path_lets_the_backend_discover() {
        assert_eq!(client_path("  ".to_owned()), None);
        assert_eq!(
            client_path(" /home/u/.steam/root ".to_owned()).as_deref(),
            Some("/home/u/.steam/root")
        );
    }
}

//! The editor's advisory lookups (YAN-2690) and the profile-name
//! suggestions: the production port's four hint operations over
//! `crosshook-app` and the names the editor context lists once. The trait
//! methods live with the rest of the port in the parent module; each hands
//! its future to a helper here.
//!
//! Every call runs on the app runtime through [`super::AppProfileEditor::run`]
//! and core's answers convert here, through the view-model's `From`
//! implementations (the launch module's `CsvCoverage`, the editor's `app`
//! module for the metadata lookup and the suggestion), so the view never
//! maps a core type.
//!
//! - **Install** goes through the legacy supervised install
//!   (`install_recommended` → `install_version`): the backend resolves the
//!   provider and the trusted root, the job is keyed like every Proton
//!   install, and the call waits for it. No webview owner, job stream or
//!   progress relay is involved; the banner only shows the outcome.
//! - **A failed install** is the error its banner shows, with Classic's text:
//!   `error_message ?? error_kind ?? 'Install failed'`. Its kind is never
//!   `Cancelled`: the view-model drops a cancelled answer silently, and
//!   Classic shows every failure (the legacy install cannot be cancelled by
//!   the user; app shutdown surfaces as `Cancelled` from the runtime itself).
//! - **Profile names** ([`profile_names`]) are listed once with the context,
//!   in the backend's byte-sorted order. A failed listing degrades to no
//!   suggestions with a warning; it never fails the editor context.

use crosshook_app::bootstrap::Services;
use crosshook_app::AppError;
use crosshook_core::protonup::install_root::InstallRootCandidate;
use crosshook_core::protonup::{ProtonUpInstallErrorKind, ProtonUpInstallResult};
use crosshook_view_model::launch::preview::CsvCoverage;
use crosshook_view_model::profile::editor::{ProtonSuggestion, SteamMetadataLookupResult};
use crosshook_view_model::{ServiceError, ServiceErrorKind};

use super::{AppProfileEditor, LocalFuture};

/// Classic's text when an install result names neither a message nor a kind.
pub(super) const INSTALL_FAILED: &str = "Install failed";

/// The outcome of an install result as the suggestion banner shows it:
/// `Ok` for a success, else the error whose message is Classic's
/// `error_message ?? error_kind ?? 'Install failed'`.
pub(super) fn install_outcome(result: ProtonUpInstallResult) -> Result<(), ServiceError> {
    if result.success {
        return Ok(());
    }
    // Exhaustive on purpose: a new core kind must fail to compile here.
    let kind = match result.error_kind {
        Some(ProtonUpInstallErrorKind::NetworkError) => ServiceErrorKind::Unavailable,
        None
        | Some(
            ProtonUpInstallErrorKind::DependencyMissing
            | ProtonUpInstallErrorKind::PermissionDenied
            | ProtonUpInstallErrorKind::ChecksumFailed
            | ProtonUpInstallErrorKind::InvalidPath
            | ProtonUpInstallErrorKind::AlreadyInstalled
            | ProtonUpInstallErrorKind::Cancelled
            | ProtonUpInstallErrorKind::Unknown,
        ) => ServiceErrorKind::Internal,
    };
    let message = result
        .error_message
        .or_else(|| result.error_kind.map(|kind| kind.to_string()))
        .unwrap_or_else(|| INSTALL_FAILED.to_owned());
    Err(ServiceError::new(kind, message))
}

/// The existing profile names for the Profile Name suggestions, in the
/// backend's order (byte-sorted file stems); an unreadable profiles
/// directory leaves the suggestions empty.
pub(super) async fn profile_names(services: &Services) -> Vec<String> {
    match services.profiles.list().await {
        Ok(names) => names,
        Err(error) => {
            tracing::warn!(%error, "profile names unavailable for the editor suggestions");
            Vec::new()
        }
    }
}

/// Only the backend listing can establish that there's a writable trusted root.
pub(super) fn has_writable_proton_install_root(
    roots: Result<Vec<InstallRootCandidate>, AppError>,
) -> bool {
    match roots {
        Ok(roots) => roots.iter().any(|root| root.writable),
        Err(error) => {
            tracing::warn!(%error, "Proton install roots unavailable for the profile editor");
            false
        }
    }
}

/// Whether the umu database lists `app_id` (a local CSV read).
pub(super) fn check_umu_coverage(
    editor: &AppProfileEditor,
    app_id: String,
) -> LocalFuture<Result<CsvCoverage, ServiceError>> {
    let app = editor.app.clone();
    let work = editor.run(async move {
        let coverage = app.services().umu.coverage(Some(app_id)).await?;
        Ok::<_, AppError>(coverage.into())
    });
    Box::pin(async move { Ok(work.await??) })
}

/// Steam Store details of `app_id`, cache first as Classic asks.
pub(super) fn fetch_game_metadata(
    editor: &AppProfileEditor,
    app_id: String,
) -> LocalFuture<Result<SteamMetadataLookupResult, ServiceError>> {
    let app = editor.app.clone();
    let work = editor.run(async move {
        let lookup = app
            .services()
            .steam
            .fetch_game_metadata(app_id, Some(false))
            .await?;
        Ok::<_, AppError>(lookup.into())
    });
    Box::pin(async move { Ok(work.await??) })
}

/// The community Proton suggestion for `game_name` under the resolved Steam root.
pub(super) fn proton_suggestion(
    editor: &AppProfileEditor,
    game_name: String,
    steam_client_path: crosshook_view_model::profile::editor::SteamClientPathInput,
) -> LocalFuture<Result<ProtonSuggestion, ServiceError>> {
    let app = editor.app.clone();
    let work = editor.run(async move {
        let steam_client_install_path = super::resolve_steam_client_path(steam_client_path).await?;
        let suggestion = app
            .services()
            .protonup
            .suggestion_for_game(game_name, steam_client_install_path)
            .await?;
        Ok::<_, AppError>(suggestion.into())
    });
    Box::pin(async move { Ok(work.await??) })
}

/// Installs Proton `version` into the backend's trusted install root
/// through the legacy supervised install and waits for the outcome: the
/// banner's error for a failed install, the runtime's own error for a task
/// that failed.
pub(super) fn install_proton_version(
    editor: &AppProfileEditor,
    version: String,
) -> LocalFuture<Result<(), ServiceError>> {
    let app = editor.app.clone();
    let work = editor.run(async move {
        let result = match app.services().protonup.install_recommended(version).await {
            Ok(result) => result,
            Err(error) => return Err(ServiceError::from(&error)),
        };
        install_outcome(result)
    });
    Box::pin(async move { work.await? })
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use super::*;
    use crosshook_view_model::profile::editor::{ProtonMatchStatus, SteamMetadataLookupState};

    use super::super::ProfileEditorPort;

    #[test]
    fn trusted_install_listing_requires_at_least_one_writable_root() {
        use crosshook_core::protonup::install_root::InstallRootKind;

        let root = |kind, path: &str, writable| InstallRootCandidate {
            kind,
            path: path.into(),
            writable,
            reason: None,
        };
        let read_only = root(InstallRootKind::NativeSteam, "/steam/tools", false);
        let writable = root(InstallRootKind::FlatpakSteam, "/flatpak-steam/tools", true);
        assert!(!has_writable_proton_install_root(Ok(vec![])));
        assert!(!has_writable_proton_install_root(Ok(vec![
            read_only.clone()
        ])));
        assert!(has_writable_proton_install_root(Ok(vec![writable.clone()])));
        assert!(has_writable_proton_install_root(Ok(vec![
            read_only, writable
        ])));
    }

    #[test]
    fn failed_trusted_root_listing_cannot_enable_install() {
        let error = std::io::Error::other("could not list roots");
        assert!(!has_writable_proton_install_root(Err(error.into())));
    }

    fn failure(
        kind: Option<ProtonUpInstallErrorKind>,
        message: Option<&str>,
    ) -> ProtonUpInstallResult {
        ProtonUpInstallResult {
            success: false,
            installed_path: None,
            error_kind: kind,
            error_message: message.map(str::to_owned),
        }
    }

    #[test]
    fn a_successful_install_is_ok() {
        let result = ProtonUpInstallResult {
            success: true,
            installed_path: Some("/steam/compatibilitytools.d/GE-Proton9-27".to_owned()),
            error_kind: None,
            error_message: None,
        };
        assert_eq!(install_outcome(result), Ok(()));
    }

    #[test]
    fn a_failed_install_shows_the_message_then_the_kind_then_the_fallback() {
        // The message wins, exactly as the backend fixed it.
        let error = install_outcome(failure(
            Some(ProtonUpInstallErrorKind::NetworkError),
            Some("offline mode is enabled"),
        ))
        .expect_err("failed install");
        assert_eq!(error.message, "offline mode is enabled");
        assert_eq!(error.kind, ServiceErrorKind::Unavailable);

        // Without a message, the kind in its wire form (Classic's `error_kind`).
        let error = install_outcome(failure(
            Some(ProtonUpInstallErrorKind::ChecksumFailed),
            None,
        ))
        .expect_err("failed install");
        assert_eq!(error.message, "checksum_failed");
        assert_eq!(error.kind, ServiceErrorKind::Internal);

        // Neither: Classic's fallback text.
        let error = install_outcome(failure(None, None)).expect_err("failed install");
        assert_eq!(error.message, "Install failed");
        assert_eq!(error.kind, ServiceErrorKind::Internal);
    }

    #[test]
    fn a_cancelled_install_result_is_never_a_cancelled_service_error() {
        // The view-model drops a `Cancelled` answer silently; Classic shows
        // the message, so the kind must not be `Cancelled`.
        let error = install_outcome(failure(
            Some(ProtonUpInstallErrorKind::Cancelled),
            Some("install cancelled"),
        ))
        .expect_err("failed install");
        assert_eq!(error.message, "install cancelled");
        assert_ne!(error.kind, ServiceErrorKind::Cancelled);
    }

    /// Polls one of the port's local futures while the fixture app's runtime
    /// does the work (no UI thread or runtime `block_on` is involved).
    #[allow(clippy::disallowed_methods)] // test driver waits for the app runtime, never a UI thread
    fn block_on_local<T>(future: LocalFuture<T>) -> T {
        use std::task::{Context, Poll, Waker};
        use std::time::{Duration, Instant};
        let mut future = future;
        let mut cx = Context::from_waker(Waker::noop());
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Poll::Ready(value) = std::future::Future::poll(future.as_mut(), &mut cx) {
                return value;
            }
            assert!(Instant::now() < deadline, "local future did not finish");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// The production port's hint operations against the real services on
    /// the fixture stores: offline, no community rows, and a seeded metadata
    /// cache, so nothing reaches the network or a real Steam install.
    #[test]
    #[allow(clippy::disallowed_methods)] // fixture seeds on the test thread
    fn the_production_port_runs_each_hint_on_the_app_runtime_and_converts_the_answer() {
        let fixture = crate::bridge::fixture::fixture_app().expect("fixture app");
        let port = AppProfileEditor::for_fixture(&fixture);

        // A fresh cache row answers the lookup without a live request: the
        // details come back in the view-model's shape, flagged as cached.
        let cached = crosshook_core::steam_metadata::SteamMetadataLookupResult {
            app_id: "1245620".to_owned(),
            state: crosshook_core::steam_metadata::SteamMetadataLookupState::Ready,
            app_details: Some(crosshook_core::steam_metadata::SteamAppDetails {
                name: Some("Elden Ring".to_owned()),
                short_description: None,
                header_image: None,
                genres: vec![
                    crosshook_core::steam_metadata::SteamGenre {
                        id: "1".to_owned(),
                        description: "Action".to_owned(),
                    },
                    crosshook_core::steam_metadata::SteamGenre {
                        id: "2".to_owned(),
                        description: "RPG".to_owned(),
                    },
                ],
            }),
            from_cache: false,
            is_stale: false,
        };
        let key = crosshook_core::steam_metadata::cache_key_for_app_id("1245620")
            .expect("numeric app id");
        fixture
            .app()
            .stores()
            .metadata
            .put_cache_entry(
                "https://store.steampowered.com/api/appdetails",
                &key,
                &serde_json::to_string(&cached).expect("payload"),
                None,
            )
            .expect("seed the cache");
        let lookup =
            block_on_local(port.fetch_game_metadata("1245620".to_owned())).expect("lookup");
        assert_eq!(lookup.state, SteamMetadataLookupState::Ready);
        assert_eq!(lookup.app_id, "1245620");
        assert!(lookup.from_cache && !lookup.is_stale);
        let details = lookup.app_details.expect("details");
        assert_eq!(details.name.as_deref(), Some("Elden Ring"));
        let genres: Vec<&str> = details
            .genres
            .iter()
            .map(|g| g.description.as_str())
            .collect();
        assert_eq!(genres, ["Action", "RPG"], "store order kept");

        // No community row for the game: nothing to recommend, no discovery.
        let suggestion = block_on_local(port.proton_suggestion(
            "Bench Game 0000".to_owned(),
            crosshook_view_model::profile::editor::SteamClientPathInput {
                configured_default: "/fixture/steam".to_owned(),
                ..Default::default()
            },
        ))
        .expect("suggestion");
        assert_eq!(suggestion, ProtonSuggestion::default());
        assert_eq!(suggestion.status, ProtonMatchStatus::Unknown);

        // The coverage check runs the local CSV lookup, whatever the machine has.
        block_on_local(port.check_umu_coverage("9900001".to_owned())).expect("coverage answer");

        // Offline: the legacy install refuses with Classic's text, and
        // nothing started (the fixture app still shuts down cleanly).
        let error = block_on_local(port.install_proton_version("GE-Proton9-27".to_owned()))
            .expect_err("offline install fails");
        assert_eq!(error.message, "offline mode is enabled");
        assert_eq!(error.kind, ServiceErrorKind::Unavailable);
    }

    #[test]
    #[allow(clippy::disallowed_methods)] // fixture files and the app runtime on the test thread
    fn profile_names_come_from_the_store_in_byte_order_and_degrade_when_unreadable() {
        let fixture = crate::bridge::fixture::fixture_app().expect("fixture app");
        let services = fixture.app().services().clone();
        let runtime = tokio::runtime::Runtime::new().expect("runtime");
        let names = runtime.block_on(profile_names(&services));
        assert_eq!(names, ["bench-game-0000", "bench-game-0001"]);

        // An unreadable profiles directory costs the suggestions, nothing else.
        let profiles = fixture.root().join("config/crosshook/profiles");
        std::fs::remove_dir_all(&profiles).expect("remove profiles dir");
        std::fs::write(&profiles, b"not a directory").expect("block the path");
        let names = runtime.block_on(profile_names(&services));
        assert!(names.is_empty());
    }
}

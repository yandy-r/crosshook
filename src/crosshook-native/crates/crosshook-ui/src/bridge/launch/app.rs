//! [`AppLaunch`]: the production [`LaunchPort`] and [`DepGatePort`] over `crosshook-app`.
//!
//! Requests are built the way Classic's `LaunchStateContext` builds them: the stored profile,
//! its resolved method, the default Steam client path (else the one derived from the profile's
//! compatdata), the global umu preference, and the game-only or trainer-only phase flag. The
//! builder is core's `LaunchRequest::from_profile`, which the golden test pins to Classic's
//! `buildProfileLaunchRequest`.

use crosshook_app::bootstrap::BootstrappedApp;
use crosshook_app::ipc::process::prefix_deps::complete_payload;
use crosshook_app::services::RunEvent;
use crosshook_app::AppError;
use crosshook_core::launch::{highlight_launch_preview, CommandHighlightRole, LaunchRequest};
use crosshook_core::profile::{resolve_launch_method, GameProfile};
use crosshook_core::steam::steam_client_install_path_from_compatdata;
use crosshook_view_model::launch::preview::ValidationIssue;
use crosshook_view_model::launch::{
    CommandToken, DependencyStatus, GateScope, InstallCompletion, LaunchAction, LaunchContext,
    LaunchMethod, LaunchPreview, LaunchWarning, PipelineProfile, RepairStatus, TokenTone,
    ValidationOutcome,
};
use crosshook_view_model::library::{running_snapshot, RunningSession, SessionId};
use crosshook_view_model::ServiceError;
use futures_util::stream::{self, StreamExt as _};

use super::{
    DepGatePort, DryRun, InstallFeed, InstallUpdate, LaunchPort, LaunchTarget, SessionFeed,
    StartedLaunch,
};
use crate::bridge::call::{EventSource as _, LocalFuture};
use crate::bridge::session::run_on;
use crate::bridge::streams::SessionStream;
use crate::bridge::Session;

/// The launch and dependency-gate port over the bootstrapped app.
#[derive(Clone)]
pub struct AppLaunch {
    pub(in crate::bridge) app: BootstrappedApp,
}

impl AppLaunch {
    /// A port over the session's app.
    pub fn new(session: &Session) -> Self {
        Self::from_app(session.app().clone())
    }

    /// A port over a bare app (fixture tests).
    pub(crate) fn from_app(app: BootstrappedApp) -> Self {
        Self { app }
    }

    /// The dry-run of profile `name` through `LaunchService::preview` (what
    /// Classic's `preview_launch` runs): the full request for `None` (the
    /// panel's Dry-run), else the game-only or trainer-only one.
    pub(crate) fn dry_run(
        &self,
        name: String,
        action: Option<LaunchAction>,
    ) -> LocalFuture<Result<DryRun, ServiceError>> {
        let app = self.app.clone();
        let work = run_on(&self.app, async move {
            let request = build_request(&app, name, action).await?;
            let preview = app.services().launch.preview(request).await?;
            Ok::<_, AppError>(dry_run(&preview))
        });
        Box::pin(async move { Ok(work.await??) })
    }
}

/// The launch request of profile `name`: game-only or trainer-only for `Some(action)`, the full
/// request (Classic's preview request) for `None`. Runs on the app runtime.
async fn build_request(
    app: &BootstrappedApp,
    name: String,
    action: Option<LaunchAction>,
) -> Result<LaunchRequest, AppError> {
    let services = app.services();
    let profile = services.profiles.load(name.clone()).await?;
    let settings = services.settings.load().await?;
    let steam_client = steam_client_path(app, &profile).await;
    let mut request = LaunchRequest::from_profile(
        &profile,
        resolve_launch_method(&profile),
        &steam_client,
        &name,
        settings.data.umu_preference,
    )
    .map_err(|error| AppError::validation("profile", error.to_string()))?;
    if let Some(action) = action {
        apply_phase(&mut request, action);
    }
    Ok(request)
}

/// Classic's `defaultSteamClientInstallPath || deriveSteamClientInstallPath(compatdata)`.
async fn steam_client_path(app: &BootstrappedApp, profile: &GameProfile) -> String {
    let default = app.services().steam.default_client_install_path().await;
    if default.trim().is_empty() {
        steam_client_install_path_from_compatdata(&profile.steam.compatdata_path)
    } else {
        default
    }
}

/// Sets the phase flag of a game-only or trainer-only request (Classic `applyLaunchPhase`).
pub(super) fn apply_phase(request: &mut LaunchRequest, action: LaunchAction) {
    request.launch_game_only = action == LaunchAction::Game;
    request.launch_trainer_only = action == LaunchAction::Trainer;
}

/// The panel's view of a profile.
pub(super) fn target(name: &str, profile: &GameProfile, auto_install: bool) -> LaunchTarget {
    let method = match resolve_launch_method(profile) {
        "steam_applaunch" => LaunchMethod::SteamApplaunch,
        "native" => LaunchMethod::Native,
        _ => LaunchMethod::ProtonRun,
    };
    let has_request = !profile.game.executable_path.trim().is_empty();
    LaunchTarget {
        context: LaunchContext::new(name, method, has_request),
        pipeline: PipelineProfile::from_profile(profile),
        gate: GateScope::from_profile(name, profile, auto_install),
    }
}

/// A failed validation: the issue blocks unless the service could not build the request.
pub(super) fn validation_outcome(
    result: Result<Result<(), ValidationIssue>, ServiceError>,
) -> ValidationOutcome {
    match result {
        Ok(Ok(())) => ValidationOutcome::Passed,
        Ok(Err(issue)) => ValidationOutcome::Blocked(vec![issue]),
        Err(error) => ValidationOutcome::Failed(error.to_string()),
    }
}

/// The view of a core preview: its fields and its highlighted command.
pub(super) fn dry_run(preview: &crosshook_core::launch::preview::LaunchPreview) -> DryRun {
    let command = highlight_launch_preview(preview)
        .into_iter()
        .map(|span| CommandToken {
            tone: tone(span.role),
            text: span.text,
        })
        .collect();
    DryRun {
        preview: LaunchPreview::from(preview),
        command,
    }
}

/// The modal's tone of a core highlight role (the preview highlighter emits the first five).
fn tone(role: CommandHighlightRole) -> TokenTone {
    match role {
        CommandHighlightRole::EnvKey => TokenTone::EnvKey,
        CommandHighlightRole::Value | CommandHighlightRole::Placeholder => TokenTone::Value,
        CommandHighlightRole::Binary => TokenTone::Binary,
        CommandHighlightRole::Flag => TokenTone::Flag,
        CommandHighlightRole::Comment | CommandHighlightRole::Plain => TokenTone::Comment,
    }
}

/// A session's stream as a [`SessionFeed`].
fn session_feed(stream: SessionStream) -> SessionFeed {
    SessionFeed::new(
        stream::unfold(
            stream,
            |mut s| async move { s.next().await.map(|u| (u, s)) },
        )
        .boxed_local(),
    )
}

impl LaunchPort for AppLaunch {
    fn load_target(&self, name: String) -> LocalFuture<Result<LaunchTarget, ServiceError>> {
        let app = self.app.clone();
        let work = run_on(&self.app, async move {
            let services = app.services();
            let profile = services.profiles.load(name.clone()).await?;
            let auto_install = services
                .settings
                .load()
                .await?
                .data
                .auto_install_prefix_deps;
            Ok::<_, AppError>(target(&name, &profile, auto_install))
        });
        Box::pin(async move { Ok(work.await??) })
    }

    fn offline_readiness(&self, name: String) -> LocalFuture<Result<Vec<String>, ServiceError>> {
        let app = self.app.clone();
        let work = run_on(&self.app, async move {
            app.services()
                .offline
                .check_readiness(name)
                .await
                .map(|report| report.blocking_reasons)
        });
        Box::pin(async move { Ok(work.await??) })
    }

    fn validate(&self, name: String, action: LaunchAction) -> LocalFuture<ValidationOutcome> {
        let app = self.app.clone();
        let work = run_on(&self.app, async move {
            let request = build_request(&app, name, Some(action)).await?;
            Ok::<_, AppError>(
                app.services()
                    .launch
                    .validate(request)
                    .await
                    .map_err(|issue| ValidationIssue::from(&issue)),
            )
        });
        Box::pin(async move {
            let result = match work.await {
                Ok(Ok(outcome)) => Ok(outcome),
                Ok(Err(error)) => Err(ServiceError::from(error)),
                Err(error) => Err(error),
            };
            validation_outcome(result)
        })
    }

    fn start(
        &self,
        name: String,
        action: LaunchAction,
    ) -> LocalFuture<Result<StartedLaunch, String>> {
        let app = self.app.clone();
        let work = run_on(&self.app, async move {
            let request = build_request(&app, name, Some(action))
                .await
                .map_err(|error| ServiceError::from(error).to_string())?;
            let launch = &app.services().launch;
            let started = match action {
                LaunchAction::Game => launch.start_game(request).await,
                LaunchAction::Trainer => launch.start_trainer(request).await,
            };
            started.map_err(|error| error.to_string())
        });
        Box::pin(async move {
            let session = work.await.map_err(|error| error.to_string())??;
            let warnings = session.warnings.iter().map(LaunchWarning::from).collect();
            Ok(StartedLaunch {
                session: SessionId::from(session.id),
                feed: session_feed(SessionStream::from(session.events)),
                warnings,
            })
        })
    }

    fn preview(&self, name: String) -> LocalFuture<Result<DryRun, ServiceError>> {
        self.dry_run(name, None)
    }

    fn reset_sessions(&self, name: String) -> LocalFuture<Result<usize, ServiceError>> {
        // A blank name keys the unsaved-profile sessions; never reset those from here.
        if name.trim().is_empty() {
            return Box::pin(std::future::ready(Ok(0)));
        }
        let app = self.app.clone();
        let work = run_on(&self.app, async move {
            app.services().launch.reset_sessions(&name)
        });
        Box::pin(work)
    }

    fn running_sessions(&self) -> LocalFuture<Result<(Vec<RunningSession>, u64), ServiceError>> {
        let app = self.app.clone();
        let work = run_on(&self.app, async move {
            running_snapshot(&app.services().launch.running_sessions_snapshot())
        });
        Box::pin(work)
    }
}

impl DepGatePort for AppLaunch {
    fn repair_status(
        &self,
        profile: String,
        prefix: String,
    ) -> LocalFuture<Result<RepairStatus, ServiceError>> {
        let app = self.app.clone();
        let work = run_on(&self.app, async move {
            app.services()
                .prefix_deps
                .repair_status_for(prefix, Some(profile))
                .await
                .map(|status| RepairStatus::from(&status))
        });
        Box::pin(async move { Ok(work.await??) })
    }

    fn dependency_status(
        &self,
        profile: String,
        prefix: String,
    ) -> LocalFuture<Result<Vec<DependencyStatus>, ServiceError>> {
        let app = self.app.clone();
        let work = run_on(&self.app, async move {
            app.services()
                .prefix_deps
                .dependency_status(profile, prefix)
                .await
                .map(|statuses| statuses.iter().map(DependencyStatus::from).collect())
        });
        Box::pin(async move { Ok(work.await??) })
    }

    fn start_install(
        &self,
        profile: String,
        prefix: String,
        packages: Vec<String>,
    ) -> LocalFuture<Result<InstallFeed, ServiceError>> {
        let app = self.app.clone();
        let (profile_key, prefix_key) = (profile.clone(), prefix.clone());
        let work = run_on(&self.app, async move {
            app.services()
                .prefix_deps
                .start_install(profile, prefix, packages)
                .await
        });
        Box::pin(async move {
            let run = work.await??;
            // `Finished` is the last event; the stream ends after it.
            let keys = std::rc::Rc::new((profile_key, prefix_key));
            let updates = stream::unfold(Some(run), move |run| {
                let keys = keys.clone();
                async move {
                    let mut run = run?;
                    match run.next().await? {
                        RunEvent::Log(batch) => Some((InstallUpdate::Log(batch.into()), Some(run))),
                        RunEvent::Finished(done) => {
                            let payload = complete_payload(&keys.0, &keys.1, done);
                            let completion = InstallCompletion::from(&payload);
                            Some((InstallUpdate::Completed(completion), None))
                        }
                    }
                }
            });
            Ok(InstallFeed::new(updates.boxed_local()))
        })
    }

    fn repair(
        &self,
        profile: String,
        prefix: String,
    ) -> LocalFuture<Result<RepairStatus, ServiceError>> {
        let app = self.app.clone();
        let work = run_on(&self.app, async move {
            app.services()
                .prefix_deps
                .repair_for(prefix, Some(profile))
                .await
                .map(|status| RepairStatus::from(&status))
        });
        Box::pin(async move { Ok(work.await??) })
    }
}

//! Prefix dependency service calls and the keyed activity feed.

use crosshook_app::services::prefix_deps::{
    DependencyToolStatus, RecoveryOutcome, MSG_NO_TOOL_CHECK,
};
use crosshook_core::prefix_deps::{PrefixDependencyStatus, PrefixDepsTool};
use crosshook_view_model::launch::GateScope;
use crosshook_view_model::prefix_deps::{ObservedDependency, Recovery, Snapshot};
use crosshook_view_model::ServiceError;

use super::session::run_on;
use super::{AppLaunch, DepGatePort, EventSource, LocalFuture};
use futures_util::stream::{self, LocalBoxStream, StreamExt as _};

/// Host install command for setups that already have pipx.
pub const TOOL_INSTALL_COMMAND: &str = "pipx install protontricks";

/// Wake-on-event notifications for this prefix.
pub struct PrefixActivityFeed(LocalBoxStream<'static, ()>);

impl PrefixActivityFeed {
    /// Wraps a stream of prefix changes.
    pub fn new(stream: LocalBoxStream<'static, ()>) -> Self {
        Self(stream)
    }
}

impl EventSource for PrefixActivityFeed {
    type Item = ();

    async fn next(&mut self) -> Option<()> {
        self.0.next().await
    }
}

/// Dependency operations shared with the launch gate, plus the management panel reads.
pub trait PrefixDepsPort: DepGatePort {
    /// Read the journal (with the tool a check or install runs with), cached
    /// dependency status and offline setting.
    fn snapshot(&self, scope: GateScope) -> LocalFuture<Snapshot>;

    /// Subscribe to changes of the backend's canonical prefix lock.
    fn activity(&self, prefix: String) -> LocalFuture<Result<PrefixActivityFeed, ServiceError>>;

    /// Check the installed verbs using the selected host tool.
    fn check(&self, scope: GateScope)
        -> LocalFuture<Result<Vec<ObservedDependency>, ServiceError>>;
}

impl PrefixDepsPort for AppLaunch {
    fn snapshot(&self, scope: GateScope) -> LocalFuture<Snapshot> {
        let app = self.app.clone();
        let work = run_on(&self.app, async move {
            let services = app.services();
            let deps = &services.prefix_deps;
            let (repair, packages, settings) = futures_util::join!(
                deps.repair_status_for(
                    scope.prefix_path.clone(),
                    Some(scope.profile_name.clone()),
                ),
                deps.dependency_status(scope.profile_name, scope.prefix_path),
                services.settings.load(),
            );
            let repair = repair.ok();
            let recovery = repair
                .as_ref()
                .and_then(|status| status.last_recovery.as_ref())
                .map(|recovery| match recovery.outcome {
                    RecoveryOutcome::Restored => Recovery::Restored,
                    RecoveryOutcome::Failed => Recovery::Failed(recovery.message.clone()),
                });
            let tool = repair
                .as_ref()
                .and_then(|status| status.dependency_tool.as_ref());
            Snapshot {
                tool_known: tool.is_some(),
                tool: tool.and_then(|tool| tool.tool).map(tool_label),
                tool_notice: tool.and_then(tool_notice),
                repair: repair.as_ref().map(Into::into),
                recovery,
                packages_known: packages.is_ok(),
                packages: packages
                    .map(|packages| packages.iter().map(observed_dependency).collect())
                    .unwrap_or_default(),
                offline: settings.is_ok_and(|settings| settings.data.offline_mode),
                loaded: true,
            }
        });
        Box::pin(async move {
            work.await.unwrap_or_else(|_| Snapshot {
                loaded: true,
                ..Snapshot::default()
            })
        })
    }

    fn activity(&self, prefix: String) -> LocalFuture<Result<PrefixActivityFeed, ServiceError>> {
        let app = self.app.clone();
        let work = run_on(&self.app, async move {
            app.services().prefix_deps.watch_activity(prefix).await
        });
        Box::pin(async move {
            let activity = work.await??;
            Ok(PrefixActivityFeed::new(
                stream::unfold(activity, |mut activity| async move {
                    activity.changed().await.map(|()| ((), activity))
                })
                .boxed_local(),
            ))
        })
    }

    fn check(
        &self,
        scope: GateScope,
    ) -> LocalFuture<Result<Vec<ObservedDependency>, ServiceError>> {
        let app = self.app.clone();
        let work = run_on(&self.app, async move {
            app.services()
                .prefix_deps
                .check(
                    scope.profile_name,
                    scope.prefix_path,
                    scope.required_packages,
                )
                .await
                .map(|statuses| statuses.iter().map(observed_dependency).collect())
        });
        Box::pin(async move { Ok(work.await??) })
    }
}

/// Display name of the tool that runs.
fn tool_label(tool: PrefixDepsTool) -> String {
    match tool {
        PrefixDepsTool::Winetricks => "Winetricks".to_owned(),
        PrefixDepsTool::Protontricks => "Protontricks".to_owned(),
    }
}

/// The service's fixed notice for the panel; none when no tool was found at
/// all, which the panel answers with its install help instead.
fn tool_notice(status: &DependencyToolStatus) -> Option<String> {
    status
        .message
        .clone()
        .filter(|message| message.as_str() != MSG_NO_TOOL_CHECK)
}

fn observed_dependency(row: &PrefixDependencyStatus) -> ObservedDependency {
    ObservedDependency {
        status: row.into(),
        checked_at: row
            .checked_at
            .as_deref()
            .and_then(|stamp| chrono::DateTime::parse_from_rfc3339(stamp).ok())
            .and_then(|stamp| stamp.timestamp_nanos_opt()),
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use crosshook_view_model::launch::{DependencyState, GateScope};
    use gpui::TestAppContext;

    use super::{AppLaunch, PrefixDepsPort};
    use crate::testing::{fixture_app, fixture_session};

    #[gpui::test]
    fn the_app_port_maps_the_fixture_services_into_a_snapshot(_: &mut TestAppContext) {
        let fixture = fixture_app().expect("fixture app");
        let prefix = fixture.root().display().to_string();
        let profile = "bench-game-0000";
        let profile_id = fixture
            .app()
            .stores()
            .metadata
            .lookup_profile_id(profile)
            .expect("fixture profile lookup")
            .unwrap_or_else(|| profile.to_owned());
        fixture
            .app()
            .stores()
            .metadata
            .upsert_prefix_dep_state(&profile_id, "vcrun2022", &prefix, "installed", None)
            .expect("fixture dependency state");

        let session = fixture_session(&fixture);
        let port = AppLaunch::new(&session);
        let snapshot = gpui::block_on(port.snapshot(GateScope {
            profile_name: profile.into(),
            prefix_path: prefix,
            required_packages: vec!["vcrun2022".into()],
            ..GateScope::default()
        }));
        assert!(snapshot.loaded);
        assert!(snapshot.offline, "the fixture's setting is mapped");
        assert!(snapshot.packages_known);
        assert_eq!(snapshot.packages.len(), 1);
        assert_eq!(snapshot.packages[0].status.package_name, "vcrun2022");
        assert_eq!(
            snapshot.packages[0].status.state,
            DependencyState::Installed
        );
        assert!(
            snapshot.packages[0].checked_at.is_some(),
            "the cached check timestamp is mapped"
        );
        assert!(
            snapshot.repair.is_some_and(|repair| !repair.required),
            "a prefix without a journal row is clean"
        );
        assert!(
            snapshot.tool_known,
            "the tool comes from the service's own selection"
        );
    }
}

#[cfg(test)]
mod tool_tests {
    use crosshook_app::services::prefix_deps::{
        DependencyToolStatus, ToolFallback, MSG_NO_TOOL_CHECK,
    };
    use crosshook_core::prefix_deps::PrefixDepsTool;

    use super::{tool_label, tool_notice};

    fn status(message: Option<&str>) -> DependencyToolStatus {
        DependencyToolStatus {
            tool: Some(PrefixDepsTool::Winetricks),
            from_settings: false,
            fallback: Some(ToolFallback::ProtontricksPrefixMismatch),
            message: message.map(str::to_owned),
        }
    }

    #[test]
    fn the_fallback_notice_reaches_the_panel_but_not_the_no_tool_text() {
        assert_eq!(
            tool_notice(&status(Some("winetricks runs"))).as_deref(),
            Some("winetricks runs")
        );
        assert_eq!(tool_notice(&status(Some(MSG_NO_TOOL_CHECK))), None);
        assert_eq!(tool_notice(&status(None)), None);
        assert_eq!(tool_label(PrefixDepsTool::Protontricks), "Protontricks");
    }
}

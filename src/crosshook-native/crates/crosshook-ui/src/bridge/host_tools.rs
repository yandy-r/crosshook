//! Host Tools page port (M4-05, YAN-791) over `crosshook-app`'s onboarding
//! and host-tools services.
//!
//! [`HostToolsPort`] reads the persisted readiness snapshot with its
//! capabilities (no host probe unless the capability map needs the umu
//! path), runs the no-cache live probe the page falls back to when nothing
//! can be persisted, and probes one tool's version and path (the
//! `host-tool-details` job). The shared readiness probe itself is the nag
//! board's ([`super::NagsPort::load`]), so the page and the banners run one
//! `host-readiness` job between them.
//!
//! Every call runs on the app runtime ([`run_on`]); the clock is read there
//! too, never on a UI update. Probe output (a version line, a path) is
//! untrusted host text: it is flattened to one bounded line here, once, and
//! a path is offered for copying only when the shown text is the exact path.

use chrono::{DateTime, Utc};
use crosshook_app::bootstrap::BootstrappedApp;
use crosshook_app::services::onboarding::CachedHostReadinessSnapshot;
use crosshook_core::onboarding::{derive_capabilities, HostToolDetails, ReadinessCheckResult};
use crosshook_view_model::host_tools::{
    relative_day_label, CapabilityTile, HostToolsSnapshot, ToolDetails, STALE_AFTER_HOURS,
};
use crosshook_view_model::ServiceError;
use crosshook_widgets::text::one_line;

use super::call::LocalFuture;
use super::session::run_on;
use super::Session;

/// Longest version or path line shown.
pub const MAX_DETAIL_LINE: usize = 240;

/// The service calls the Host Tools page needs. Every future resolves off
/// the UI thread's critical path.
pub trait HostToolsPort: 'static {
    /// The persisted snapshot and its capabilities; `None` when nothing is
    /// persisted (or the metadata store is unavailable).
    fn cached(&self) -> LocalFuture<Result<Option<HostToolsSnapshot>, ServiceError>>;
    /// One live probe that does not depend on the snapshot cache.
    fn live(&self) -> LocalFuture<Result<HostToolsSnapshot, ServiceError>>;
    /// One tool's version and path.
    fn details(&self, tool_id: String) -> LocalFuture<Result<ToolDetails, ServiceError>>;
}

/// The production port.
#[derive(Clone)]
pub struct AppHostTools {
    app: BootstrappedApp,
}

impl AppHostTools {
    /// A port over the session's app.
    pub fn new(session: &Session) -> Self {
        Self {
            app: session.app().clone(),
        }
    }
}

impl HostToolsPort for AppHostTools {
    fn cached(&self) -> LocalFuture<Result<Option<HostToolsSnapshot>, ServiceError>> {
        let service = self.app.services().onboarding.clone();
        let work = run_on(&self.app, async move {
            let Some(cached) = service.cached_host_readiness_snapshot().await? else {
                return Ok::<_, crosshook_app::AppError>(None);
            };
            // With a snapshot cached, this derives from it without a probe.
            let capabilities = service.capabilities().await?;
            Ok(Some(from_cached(
                &cached,
                capabilities.iter().map(Into::into).collect(),
                Utc::now(),
            )))
        });
        Box::pin(async move { Ok(work.await??) })
    }

    fn live(&self) -> LocalFuture<Result<HostToolsSnapshot, ServiceError>> {
        let service = self.app.services().onboarding.clone();
        let work = run_on(&self.app, async move {
            let result = service.check_generalized_readiness().await?;
            Ok::<_, crosshook_app::AppError>(from_live(&result))
        });
        Box::pin(async move { Ok(work.await??) })
    }

    fn details(&self, tool_id: String) -> LocalFuture<Result<ToolDetails, ServiceError>> {
        let service = self.app.services().host_tools.clone();
        let work = run_on(
            &self.app,
            async move { service.tool_details(tool_id).await },
        );
        Box::pin(async move { Ok(details(&work.await??)) })
    }
}

/// "Last checked" text and staleness of a persisted RFC3339 stamp at `now`
/// (Classic `formatRelativeTime` and `isSnapshotStale`): an unreadable
/// stamp is shown as Classic shows it and counts as stale.
pub(crate) fn age(checked_at: &str, now: DateTime<Utc>) -> (String, bool) {
    match DateTime::parse_from_rfc3339(checked_at.trim()) {
        Ok(stamp) => {
            let elapsed = now.signed_duration_since(stamp.with_timezone(&Utc));
            (
                relative_day_label(elapsed.num_days()),
                elapsed > chrono::Duration::hours(STALE_AFTER_HOURS),
            )
        }
        Err(_) => ("Invalid date".to_owned(), true),
    }
}

fn from_cached(
    cached: &CachedHostReadinessSnapshot,
    capabilities: Vec<CapabilityTile>,
    now: DateTime<Utc>,
) -> HostToolsSnapshot {
    let (last_checked, stale) = age(&cached.checked_at, now);
    HostToolsSnapshot {
        tools: cached.tool_checks.iter().map(Into::into).collect(),
        detected_distro_family: cached.detected_distro_family.clone(),
        capabilities,
        last_checked,
        stale,
    }
}

/// A live probe, checked now; its capabilities derive from the same result
/// (pure, no second probe).
fn from_live(result: &ReadinessCheckResult) -> HostToolsSnapshot {
    HostToolsSnapshot {
        tools: result.tool_checks.iter().map(Into::into).collect(),
        detected_distro_family: result.detected_distro_family.clone(),
        capabilities: derive_capabilities(result).iter().map(Into::into).collect(),
        last_checked: relative_day_label(0),
        stale: false,
    }
}

fn shown(text: Option<&str>) -> Option<String> {
    text.map(|text| one_line(text, MAX_DETAIL_LINE))
        .filter(|text| !text.is_empty())
}

/// Probe output flattened for display; the path is copyable only when the
/// display is the exact path.
pub(crate) fn details(probe: &HostToolDetails) -> ToolDetails {
    let path = shown(probe.resolved_path.as_deref());
    let copy_path = path
        .clone()
        .filter(|path| Some(path.as_str()) == probe.resolved_path.as_deref());
    ToolDetails {
        version: shown(probe.tool_version.as_deref()),
        path,
        copy_path,
    }
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone as _;

    use super::*;

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 3, 12, 0, 0).unwrap()
    }

    #[test]
    fn age_is_classic_relative_days_and_stale_after_a_day() {
        assert_eq!(
            age("2026-12-03T11:00:00+00:00", now()),
            ("today".to_owned(), false)
        );
        assert_eq!(
            age("2026-12-02T13:00:00Z", now()),
            ("today".to_owned(), false)
        );
        assert_eq!(
            age("2026-12-02T11:00:00Z", now()),
            ("yesterday".to_owned(), true)
        );
        assert_eq!(
            age("2026-11-19T12:00:00Z", now()),
            ("2 weeks ago".to_owned(), true)
        );
        assert_eq!(age("not a date", now()), ("Invalid date".to_owned(), true));
    }

    #[test]
    fn details_flatten_probe_output_and_copy_only_an_exact_path() {
        let plain = details(&HostToolDetails {
            tool_id: "gamescope".to_owned(),
            tool_version: Some("3.14.2".to_owned()),
            resolved_path: Some("~/bin/gamescope".to_owned()),
        });
        assert_eq!(plain.version.as_deref(), Some("3.14.2"));
        assert_eq!(plain.copy_path.as_deref(), Some("~/bin/gamescope"));

        let odd = details(&HostToolDetails {
            tool_id: "x".to_owned(),
            tool_version: Some("  ".to_owned()),
            resolved_path: Some("/usr/bin/x\n; rm -rf ~".to_owned()),
        });
        assert_eq!(odd.version, None);
        assert_eq!(odd.path.as_deref(), Some("/usr/bin/x ; rm -rf ~"));
        assert_eq!(odd.copy_path, None);
        assert!(details(&HostToolDetails {
            tool_id: "x".to_owned(),
            tool_version: None,
            resolved_path: None,
        })
        .is_empty());
    }
}

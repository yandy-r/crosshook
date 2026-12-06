//! Advanced Settings calls over the app runtime and the existing startup report.

use chrono::{DateTime, Local};
use crosshook_app::bootstrap::{BootstrappedApp, JobState};
use crosshook_app::services::background::{BackgroundProtectionState, XdgBackgroundPortal};
use crosshook_app::AppError;
use crosshook_core::metadata::UmuGameIdCacheCounts;
use crosshook_core::umu_database::CsvCoverage;
use crosshook_view_model::settings::runtime_services::{
    BackgroundProtection, CacheCounts, Coverage, DatabaseStatus, Effect, Intent, RefreshResult,
    Snapshot,
};
use crosshook_view_model::{ServiceError, ServiceErrorKind};

use super::{LocalFuture, Session};

/// Runs one Advanced Settings effect on the app runtime.
pub fn run(session: &Session, effect: Effect) -> LocalFuture<Intent> {
    let app = session.app().clone();
    match effect {
        Effect::Load(id) => {
            let work = session.run(snapshot(app));
            Box::pin(async move { Intent::Loaded(id, work.await) })
        }
        Effect::Refresh => {
            let work = session.run(async move {
                let status = app.services().umu.refresh().await?;
                Ok::<_, AppError>(RefreshResult {
                    refreshed: status.refreshed,
                    checked_at: format_time(Local::now()),
                })
            });
            Box::pin(async move {
                Intent::Refreshed(
                    work.await
                        .and_then(|value| value.map_err(ServiceError::from)),
                )
            })
        }
        Effect::Clear(counts) => {
            let work = session.run(async move {
                app.services()
                    .umu
                    .clear_confirmed_gameid_cache(UmuGameIdCacheCounts {
                        hits: counts.hits,
                        misses: counts.misses,
                        errors: counts.errors,
                    })
                    .await
            });
            Box::pin(async move {
                Intent::Cleared(
                    work.await
                        .and_then(|value| value.map_err(ServiceError::from)),
                )
            })
        }
        Effect::Check { request, selected } => {
            let work = session.run(async move {
                let rows = app
                    .services()
                    .umu
                    .profile_coverage(&app.services().profiles, selected)
                    .await?;
                Ok::<_, AppError>(
                    rows.into_iter()
                        .map(|(name, status)| (name, coverage(status)))
                        .collect(),
                )
            });
            Box::pin(async move {
                Intent::Checked(
                    request,
                    work.await
                        .and_then(|value| value.map_err(ServiceError::from)),
                )
            })
        }
        Effect::RetryBackground => {
            let work = session.run(async move {
                app.services()
                    .background
                    .retry(&XdgBackgroundPortal, app.events())
                    .await
            });
            Box::pin(async move {
                Intent::BackgroundRetried(work.await.and_then(|retried| {
                    retried.then_some(()).ok_or_else(|| {
                        ServiceError::new(
                            ServiceErrorKind::Conflict,
                            "The background permission request cannot be retried.",
                        )
                    })
                }))
            })
        }
    }
}

async fn snapshot(app: BootstrappedApp) -> Snapshot {
    let umu = &app.services().umu;
    let (database, cache, profiles) = tokio::join!(
        umu.database_snapshot(),
        umu.gameid_cache_counts(),
        app.services().profiles.list()
    );

    let startup = app.startup().jobs_snapshot();
    let (background, can_retry_background) = app.services().background.status();
    let background = if background == BackgroundProtectionState::Pending
        && matches!(
            startup.background_portal,
            JobState::Failed { .. } | JobState::Skipped { .. }
        ) {
        BackgroundProtection::Unavailable
    } else {
        protection(background)
    };
    let (profiles, profile_error) = match profiles {
        Ok(profiles) => (profiles, None),
        _ => (
            Vec::new(),
            Some("Saved profiles could not be listed.".to_owned()),
        ),
    };
    Snapshot {
        background,
        can_retry_background,
        startup_refreshing: matches!(startup.umu_refresh, JobState::Pending | JobState::Running),
        startup_checked_at: match &startup.umu_refresh {
            JobState::Complete { data } => data
                .cached_at
                .as_deref()
                .and_then(|date| DateTime::parse_from_rfc3339(date).ok())
                .map(|date| format_time(date.with_timezone(&Local))),
            _ => None,
        },
        startup_refresh_error: match startup.umu_refresh {
            JobState::Failed { message } => Some(message),
            _ => None,
        },
        database: database.ok().flatten().map(|status| DatabaseStatus {
            updated_at: format_time(DateTime::<Local>::from(status.updated_at)),
            downloaded: status.downloaded,
            entries: status.entries,
        }),
        cache: cache.ok().map(|counts| CacheCounts {
            hits: counts.hits,
            misses: counts.misses,
            errors: counts.errors,
        }),
        profiles,
        profile_error,
    }
}

pub(super) fn format_time(date: DateTime<Local>) -> String {
    date.format("%Y-%m-%d %H:%M %Z").to_string()
}

pub(crate) fn protection(state: BackgroundProtectionState) -> BackgroundProtection {
    match state {
        BackgroundProtectionState::Pending => BackgroundProtection::Pending,
        BackgroundProtectionState::Available => BackgroundProtection::Granted,
        BackgroundProtectionState::Degraded => BackgroundProtection::Denied,
        BackgroundProtectionState::Unavailable => BackgroundProtection::Unavailable,
        BackgroundProtectionState::NotApplicable => BackgroundProtection::NotApplicable,
    }
}

fn coverage(state: CsvCoverage) -> Coverage {
    match state {
        CsvCoverage::Found => Coverage::Found,
        CsvCoverage::Missing => Coverage::Missing,
        CsvCoverage::Unknown => Coverage::Unknown,
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use super::*;
    use crate::{screens::background_protection::indicator, testing};
    use crosshook_app::services::background::{
        BackgroundGrantHolder, BackgroundPortal, BackgroundRequestError, BackgroundRequestResult,
    };
    use crosshook_widgets::theme::Theme;
    use gpui::{AppContext as _, Context, Render, TestAppContext, Window};

    struct FakePortal(bool);

    impl BackgroundPortal for FakePortal {
        fn supported(&self) -> bool {
            self.0
        }

        async fn request(&self, _: &str, _: bool) -> BackgroundRequestResult {
            unreachable!("the test feeds holder results without D-Bus")
        }
    }

    struct Status(BackgroundProtection);

    impl Render for Status {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl gpui::IntoElement {
            indicator("protection", self.0, Theme::global(cx), cx)
        }
    }

    #[gpui::test]
    fn background_protection_status_renders_each_holder_state(cx: &mut TestAppContext) {
        use BackgroundRequestError::{PortalDenied, Transport};

        let native = BackgroundGrantHolder::for_portal(&FakePortal(false));
        let pending = BackgroundGrantHolder::for_portal(&FakePortal(true));
        let denied = BackgroundGrantHolder::for_portal(&FakePortal(true));
        denied.store_result(Err(PortalDenied));
        let granted = BackgroundGrantHolder::for_portal(&FakePortal(true));
        granted.store_result(Ok(Box::new(())));
        let unavailable = BackgroundGrantHolder::for_portal(&FakePortal(true));
        unavailable.store_result(Err(Transport("fake portal".to_owned())));

        let (sim, view) = testing::open(cx, |_, cx| {
            cx.new(|_| Status(BackgroundProtection::Pending))
        })
        .unwrap();
        for (holder, label) in [
            (native, "Not applicable"),
            (pending, "Pending"),
            (denied, "Denied"),
            (granted, "Granted"),
            (unavailable, "Unavailable"),
        ] {
            view.update(cx, |view, cx| {
                view.0 = protection(holder.protection_state());
                cx.notify();
            });
            sim.render(cx);
            let status = sim.find(cx, "protection");
            assert_eq!(status.role(), Some(gpui::Role::Status)); // allow: ui-region test assertion
            assert_eq!(
                status.label(),
                Some(format!("Background protection: {label}").as_str())
            );
        }
    }
}

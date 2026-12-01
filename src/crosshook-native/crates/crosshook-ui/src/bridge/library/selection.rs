//! Off-thread inspector and activity reads through the existing app services.

use chrono::{DateTime, Local};
use crosshook_view_model::library::selection::{
    Details, Effect, History, Intent, LaunchRow, Readiness, Selection,
};
use crosshook_view_model::ServiceError;

use crate::bridge::call::LocalFuture;
use crate::bridge::hero::{AppHero, HeroPort};
use crate::bridge::{EffectRunner, Session};

pub(super) struct SelectionEffects(pub Session);

impl EffectRunner<Selection> for SelectionEffects {
    fn run(&self, effect: Effect) -> LocalFuture<Option<Intent>> {
        match effect {
            Effect::LoadReadiness => self.load_readiness(),
            Effect::LoadDetails { name, token } => {
                let port = AppHero::new(self.0.clone());
                let profile = port.load_profile(name.clone());
                let health = port.load_health(name);
                Box::pin(async move {
                    let (profile, health) = futures_util::future::join(profile, health).await;
                    Some(Intent::DetailsLoaded(
                        token,
                        Box::new(Details { profile, health }),
                    ))
                })
            }
            Effect::LoadHistory { name, token } => {
                let app = self.0.app().clone();
                let work = self.0.run(async move {
                    let rows = app
                        .services()
                        .launch
                        .launch_history(name, Some(140))
                        .await?;
                    let today = Local::now().date_naive();
                    let rows = rows
                        .into_iter()
                        .map(|row| {
                            let started = DateTime::parse_from_rfc3339(&row.started_at)
                                .ok()
                                .map(|time| time.with_timezone(&Local));
                            LaunchRow {
                                local_date: started.as_ref().map(DateTime::date_naive),
                                started: started.map_or(row.started_at, |time| {
                                    time.format("%x %R").to_string()
                                }),
                                finished: row.finished_at.map(display_time),
                                status: row.status,
                                method: row.launch_method,
                            }
                        })
                        .collect();
                    Ok::<_, crosshook_app::AppError>(History::new(today, rows))
                });
                Box::pin(async move {
                    let history = work
                        .await
                        .and_then(|result| result.map_err(ServiceError::from));
                    Some(Intent::HistoryLoaded(token, history))
                })
            }
        }
    }
}

fn display_time(iso: String) -> String {
    DateTime::parse_from_rfc3339(&iso).map_or(iso, |time| {
        time.with_timezone(&Local).format("%x %R").to_string()
    })
}

impl SelectionEffects {
    fn load_readiness(&self) -> LocalFuture<Option<Intent>> {
        let app = self.0.app().clone();
        let work = self.0.run(async move {
            app.services()
                .onboarding
                .check_generalized_readiness()
                .await
                .map(|result| Readiness {
                    total: result.tool_checks.len(),
                    critical_failures: result.critical_failures,
                    warnings: result.warnings,
                })
        });
        Box::pin(async move {
            let readiness = work
                .await
                .and_then(|result| result.map_err(ServiceError::from));
            Some(Intent::ReadinessLoaded(readiness))
        })
    }
}

//! Manage Launchers effects over `crosshook_app::LauncherExportService`:
//! list with stale flags, re-export by slug and delete by slug, on the app
//! runtime.
//!
//! Every call targets the host home and Steam client the way Classic's
//! Settings page does: the detected Steam client install path, and the home
//! derived from it (`derive_target_home_path`; core falls back to `$HOME`).
//! A batch runs its slugs one after another and reports each.
//!
//! Errors reaching the page are path-free: validation and "no owning
//! profile" keep their fixed texts, anything else becomes a fixed sentence
//! and the detail goes to the log. Delete skip reasons name paths, so only
//! their count is reported.

use std::path::{Path, PathBuf};

use crosshook_app::presenter::sanitize_display_path_with_home;
use crosshook_app::services::launcher_export::derive_target_home_path;
use crosshook_core::export::{LauncherDeleteResult, LauncherInfo};
use crosshook_view_model::settings::launchers::{
    BatchReport, LauncherRow, LaunchersEffect, LaunchersIntent, LaunchersModel,
};
use crosshook_view_model::{ServiceError, ServiceErrorKind};

use super::super::call::LocalFuture;
use super::super::effects::EffectRunner;
use super::super::Session;

/// The production runner of [`LaunchersModel`] effects.
pub struct LauncherEffects {
    session: Session,
    home: Option<PathBuf>,
}

impl LauncherEffects {
    /// A runner over `session`'s launcher export service; `HOME` is read
    /// once here for display paths.
    pub fn runner(session: Session) -> std::rc::Rc<dyn EffectRunner<LaunchersModel>> {
        std::rc::Rc::new(Self {
            session,
            home: std::env::var_os("HOME").map(PathBuf::from),
        })
    }
}

impl EffectRunner<LaunchersModel> for LauncherEffects {
    fn run(&self, effect: LaunchersEffect) -> LocalFuture<Option<LaunchersIntent>> {
        let app = self.session.app().clone();
        let home = self.home.clone();
        match effect {
            LaunchersEffect::List => {
                let work = self.session.run(async move {
                    let services = app.services();
                    let steam = services.steam.default_client_install_path().await;
                    let target = derive_target_home_path(&steam);
                    services.launcher_export.list(target, steam).await
                });
                Box::pin(async move {
                    let rows = work.await.map(|list| {
                        list.iter()
                            .map(|info| map_row(info, home.as_deref()))
                            .collect()
                    });
                    Some(LaunchersIntent::Listed(rows))
                })
            }
            LaunchersEffect::Reexport(slugs) => {
                let work = self.session.run(async move {
                    let services = app.services();
                    let steam = services.steam.default_client_install_path().await;
                    let target = derive_target_home_path(&steam);
                    let mut report = BatchReport::default();
                    for slug in slugs {
                        let result = services
                            .launcher_export
                            .reexport_by_slug(slug.clone(), target.clone(), steam.clone())
                            .await;
                        match result {
                            Ok(_) => report.done.push(slug),
                            Err(error) => {
                                let error = page_error(
                                    ServiceError::from(&error),
                                    "Could not re-export the launcher.",
                                );
                                report.failed.push((slug, error));
                            }
                        }
                    }
                    report
                });
                Box::pin(
                    async move { Some(LaunchersIntent::Finished(report_or_cancel(work.await))) },
                )
            }
            LaunchersEffect::Delete(slugs) => {
                let work = self.session.run(async move {
                    let services = app.services();
                    let steam = services.steam.default_client_install_path().await;
                    let target = derive_target_home_path(&steam);
                    let mut report = BatchReport::default();
                    for slug in slugs {
                        let result = services
                            .launcher_export
                            .delete_by_slug(slug.clone(), target.clone(), steam.clone())
                            .await;
                        match result {
                            Ok(deleted) => {
                                report.kept_files += kept_files(&deleted);
                                report.done.push(slug);
                            }
                            Err(error) => {
                                let error = page_error(
                                    ServiceError::from(&error),
                                    "Could not delete the launcher files.",
                                );
                                report.failed.push((slug, error));
                            }
                        }
                    }
                    report
                });
                Box::pin(
                    async move { Some(LaunchersIntent::Finished(report_or_cancel(work.await))) },
                )
            }
        }
    }
}

/// The batch's report; a batch cut short by shutdown reports nothing done.
fn report_or_cancel(result: Result<BatchReport, ServiceError>) -> BatchReport {
    result.unwrap_or_else(|error| {
        tracing::warn!(%error, "launcher batch did not finish");
        BatchReport::default()
    })
}

/// The page row for `info`, with home-redacted paths of the files that exist.
pub(crate) fn map_row(info: &LauncherInfo, home: Option<&Path>) -> LauncherRow {
    let shown = |exists: bool, path: &str| {
        exists.then(|| sanitize_display_path_with_home(Path::new(path), home))
    };
    LauncherRow {
        slug: info.launcher_slug.clone(),
        display_name: if info.display_name.trim().is_empty() {
            info.launcher_slug.clone()
        } else {
            info.display_name.clone()
        },
        script: shown(info.script_exists, &info.script_path),
        desktop_entry: shown(info.desktop_entry_exists, &info.desktop_entry_path),
        is_stale: info.is_stale,
    }
}

/// Files a delete kept (a skip reason names a path, so only count them).
pub(crate) fn kept_files(result: &LauncherDeleteResult) -> usize {
    [
        &result.script_skipped_reason,
        &result.desktop_entry_skipped_reason,
    ]
    .into_iter()
    .filter(|reason| reason.as_deref().is_some_and(|r| !r.trim().is_empty()))
    .count()
}

/// A path-free error for the page: validation and missing-owner texts are
/// fixed sentences already; anything else is `fallback`, logged in full.
pub(crate) fn page_error(error: ServiceError, fallback: &'static str) -> ServiceError {
    match error.kind {
        ServiceErrorKind::Validation { .. } => error,
        ServiceErrorKind::NotFound => ServiceError::new(
            ServiceErrorKind::NotFound,
            "No profile owns this launcher, so it cannot be re-exported.",
        ),
        kind => {
            tracing::warn!(%error, "launcher operation failed");
            ServiceError::new(kind, fallback)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_redact_home_and_hide_missing_files() {
        let info = LauncherInfo {
            display_name: String::new(),
            launcher_slug: "elden-ring".into(),
            script_path: "/home/u/.local/share/crosshook/launchers/elden-ring-trainer.sh".into(),
            desktop_entry_path: "/home/u/.local/share/applications/x.desktop".into(),
            script_exists: true,
            desktop_entry_exists: false,
            is_stale: true,
        };
        let row = map_row(&info, Some(Path::new("/home/u")));
        assert_eq!(row.display_name, "elden-ring");
        assert_eq!(
            row.script.as_deref(),
            Some("$HOME/.local/share/crosshook/launchers/elden-ring-trainer.sh")
        );
        assert_eq!(row.desktop_entry, None);
        assert!(row.is_stale);
    }

    #[test]
    fn only_non_empty_skip_reasons_count_as_kept() {
        let result = LauncherDeleteResult {
            script_skipped_reason: Some("Missing CrossHook watermark in: /x".into()),
            desktop_entry_skipped_reason: Some("  ".into()),
            ..LauncherDeleteResult::default()
        };
        assert_eq!(kept_files(&result), 1);
    }

    #[test]
    fn page_errors_never_carry_io_detail() {
        let io = ServiceError::new(ServiceErrorKind::Io, "Permission denied: /home/u/secret");
        let error = page_error(io, "Could not delete the launcher files.");
        assert_eq!(error.message, "Could not delete the launcher files.");
        assert_eq!(error.kind, ServiceErrorKind::Io);

        let missing = ServiceError::new(
            ServiceErrorKind::NotFound,
            "No profile found for launcher slug 'x'",
        );
        assert_eq!(page_error(missing, "x").kind, ServiceErrorKind::NotFound);

        let invalid = ServiceError::validation(
            "request",
            "External launcher export requires a trainer path.",
        );
        assert_eq!(
            page_error(invalid, "x").message,
            "External launcher export requires a trainer path."
        );
    }
}

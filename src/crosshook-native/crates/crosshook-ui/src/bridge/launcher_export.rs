//! Launcher export effects for the profile workspace (M4-08) over
//! `crosshook_app::LauncherExportService`, on the app runtime.
//!
//! Every request is built in `crosshook-app` from the saved profile and the
//! typed launcher name (`profile_launcher`), against the detected Steam
//! client and the home derived from it (core falls back to `$HOME`). Paths
//! shown to the user are home-redacted; errors keep the service's path-free
//! validation texts and become fixed sentences otherwise. The clipboard
//! copy and the save dialog are the workspace's (they need gpui); this
//! runner writes the picked file through `save_preview`, which normalizes
//! the path and refuses CrossHook's own folders.

use std::path::{Path, PathBuf};

use crosshook_app::bootstrap::BootstrappedApp;
use crosshook_app::presenter::sanitize_display_path_with_home;
use crosshook_app::services::launcher_export::{
    derive_target_home_path, PreviewFile as AppPreviewFile, ProfileLauncher,
    AUTOMATIC_LAUNCHER_SUFFIX,
};
use crosshook_app::{AppError, LauncherExportService};
use crosshook_view_model::profile::launcher_export::{
    Deleted, ExportContext, Exported, LauncherExportEffect, LauncherExportIntent,
    LauncherExportModel, LauncherStatus, Preview, PreviewFile,
};
use crosshook_view_model::{ServiceError, ServiceErrorKind};

use super::call::LocalFuture;
use super::effects::EffectRunner;
use super::session::run_on;
use super::settings::kept_files;
use super::Session;

/// The production runner of [`LauncherExportModel`] service effects.
pub struct AppLauncherExport {
    app: BootstrappedApp,
    home: Option<PathBuf>,
    /// `(steam client, target home)` instead of the detected ones (tests).
    paths: Option<(String, String)>,
}

impl AppLauncherExport {
    /// A runner over the session's app; `HOME` is read once for display paths.
    pub fn new(session: &Session) -> Self {
        Self::over(session.app().clone())
    }

    /// A runner over a test fixture's app that exports under `home` (no
    /// Steam client), never the real user's folders.
    #[cfg(feature = "test-support")]
    pub fn for_fixture_at(fixture: &super::fixture::FixtureApp, home: &Path) -> Self {
        let mut runner = Self::over(fixture.app().clone());
        runner.paths = Some((String::new(), home.to_string_lossy().into_owned()));
        runner
    }

    fn over(app: BootstrappedApp) -> Self {
        Self {
            app,
            home: std::env::var_os("HOME").map(PathBuf::from),
            paths: None,
        }
    }

    fn run<T: Send + 'static>(
        &self,
        work: impl std::future::Future<Output = T> + Send + 'static,
    ) -> LocalFuture<Result<T, ServiceError>> {
        let spawned = run_on(&self.app, work);
        Box::pin(spawned)
    }
}

/// The Steam client (the discovered default install path) and the launcher
/// home derived from it, or the fixed `paths`.
async fn host_paths(app: &BootstrappedApp, paths: Option<(String, String)>) -> (String, String) {
    if let Some(paths) = paths {
        return paths;
    }
    let steam = app.services().steam.default_client_install_path().await;
    let home = derive_target_home_path(&steam);
    (steam, home)
}

/// The service's profile launcher for `profile` and `name`.
async fn profile_launcher(
    app: &BootstrappedApp,
    paths: Option<(String, String)>,
    profile: String,
    name: Option<String>,
) -> Result<Option<ProfileLauncher>, AppError> {
    let (steam, home) = host_paths(app, paths).await;
    app.services()
        .launcher_export
        .profile_launcher(profile, name, steam, home)
        .await
}

/// [`profile_launcher`] for a request that is exported or previewed (the
/// preview can be saved): a settings load failure is an error instead of
/// the `Auto` fallback.
async fn profile_launcher_for_export(
    app: &BootstrappedApp,
    paths: Option<(String, String)>,
    profile: String,
    name: String,
) -> Result<Option<ProfileLauncher>, AppError> {
    let (steam, home) = host_paths(app, paths).await;
    app.services()
        .launcher_export
        .profile_launcher_for_export(profile, Some(name), steam, home)
        .await
}

fn service(app: &BootstrappedApp) -> LauncherExportService {
    app.services().launcher_export.clone()
}

/// A path-free error: validation and conflict texts are fixed sentences
/// already; anything else is `fallback`, logged in full.
fn flatten<T>(
    result: Result<Result<T, AppError>, ServiceError>,
    fallback: &'static str,
) -> Result<T, ServiceError> {
    result?.map_err(|error| shown_error(ServiceError::from(&error), fallback))
}

fn shown_error(error: ServiceError, fallback: &'static str) -> ServiceError {
    match error.kind {
        ServiceErrorKind::Validation { .. } | ServiceErrorKind::Conflict => error,
        kind => {
            tracing::warn!(%error, "launcher export failed");
            ServiceError::new(kind, fallback)
        }
    }
}

/// A launcher request that needs a profile that exports.
fn exporting(launcher: Option<ProfileLauncher>) -> Result<ProfileLauncher, AppError> {
    launcher.ok_or_else(|| {
        AppError::validation(
            "method",
            "This profile's launch method has no launcher export.",
        )
    })
}

impl EffectRunner<LauncherExportModel> for AppLauncherExport {
    fn run(&self, effect: LauncherExportEffect) -> LocalFuture<Option<LauncherExportIntent>> {
        use LauncherExportEffect as E;
        use LauncherExportIntent as I;
        let app = self.app.clone();
        let home = self.home.clone();
        let paths = self.paths.clone();
        match effect {
            E::Load {
                load,
                profile,
                name,
            } => {
                let asked_name = name.clone();
                let work = self.run(async move {
                    let Some(launcher) = profile_launcher(&app, paths, profile, name).await? else {
                        return Ok(None);
                    };
                    let info = service(&app).check_exists(launcher.request.clone()).await?;
                    Ok(Some(context(launcher, &info)))
                });
                Box::pin(async move {
                    Some(I::Loaded {
                        load,
                        name: asked_name,
                        result: flatten(work.await, "Could not read the launcher files."),
                    })
                })
            }
            E::Export { profile, name } => {
                let work = self.run(async move {
                    let launcher =
                        exporting(profile_launcher_for_export(&app, paths, profile, name).await?)?;
                    let service = service(&app);
                    service.validate(launcher.request.clone()).await?;
                    service.export(launcher.request).await
                });
                Box::pin(async move {
                    let result =
                        flatten(work.await, "Could not write the launcher files.").map(|done| {
                            Exported {
                                display_name: done.display_name,
                                slug: done.launcher_slug,
                                script: shown(&done.script_path, home.as_deref()),
                                desktop_entry: shown(&done.desktop_entry_path, home.as_deref()),
                            }
                        });
                    Some(I::Exported(result))
                })
            }
            E::Preview { profile, name } => {
                let display_name = format!("{}{AUTOMATIC_LAUNCHER_SUFFIX}", name.trim());
                let work = self.run(async move {
                    // The preview text can be saved to a file, so it is built
                    // like an export: no guessed umu preference.
                    let launcher =
                        exporting(profile_launcher_for_export(&app, paths, profile, name).await?)?;
                    let service = service(&app);
                    let info = service.check_exists(launcher.request.clone()).await?;
                    let script = service
                        .preview_script_with_body(launcher.request.clone())
                        .await?;
                    let desktop = service.preview_desktop(launcher.request).await?;
                    Ok((info.launcher_slug, script, desktop))
                });
                Box::pin(async move {
                    let result = flatten(work.await, "Could not generate the preview.").map(
                        |(slug, script, desktop_entry)| Preview {
                            display_name,
                            slug,
                            script: script.with_placement(),
                            script_body: script.body,
                            desktop_entry,
                        },
                    );
                    Some(I::Previewed(result))
                })
            }
            E::Delete { slug } => {
                let work = self.run(async move {
                    let (steam, home) = host_paths(&app, paths).await;
                    service(&app).delete_by_slug(slug, home, steam).await
                });
                Box::pin(async move {
                    let result =
                        flatten(work.await, "Could not delete the launcher files.").map(|done| {
                            Deleted {
                                deleted_any: done.script_deleted || done.desktop_entry_deleted,
                                kept: kept_files(&done),
                            }
                        });
                    Some(I::Deleted(result))
                })
            }
            E::WriteFile {
                file,
                path,
                contents,
                replace,
            } => {
                let work = self.run(async move {
                    service(&app)
                        .save_preview(app_file(file), path, contents, replace)
                        .await
                });
                Box::pin(
                    async move { Some(I::Saved(flatten(work.await, "Could not write the file."))) },
                )
            }
            // The workspace runs these itself (gpui clipboard and dialogs).
            E::Copy { .. } | E::ChooseSave { .. } => Box::pin(async { None }),
        }
    }
}

fn app_file(file: PreviewFile) -> AppPreviewFile {
    match file {
        PreviewFile::Script => AppPreviewFile::Script,
        PreviewFile::DesktopEntry => AppPreviewFile::DesktopEntry,
    }
}

fn shown(path: &str, home: Option<&Path>) -> String {
    sanitize_display_path_with_home(Path::new(path), home)
}

/// The view-model context for `launcher` and the files `info` found.
fn context(
    launcher: ProfileLauncher,
    info: &crosshook_core::export::LauncherInfo,
) -> ExportContext {
    ExportContext {
        default_name: launcher.default_name,
        icon_path: launcher.request.launcher_icon_path,
        facts: launcher
            .facts
            .into_iter()
            .map(|(label, value)| (label.to_owned(), value))
            .collect(),
        can_export: launcher.can_export,
        status: LauncherStatus {
            slug: info.launcher_slug.clone(),
            script_exists: info.script_exists,
            desktop_entry_exists: info.desktop_entry_exists,
            is_stale: info.is_stale,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_files_map_one_to_one() {
        assert_eq!(app_file(PreviewFile::Script), AppPreviewFile::Script);
        assert_eq!(
            app_file(PreviewFile::DesktopEntry),
            AppPreviewFile::DesktopEntry
        );
        assert_eq!(
            PreviewFile::DesktopEntry.extension(),
            AppPreviewFile::DesktopEntry.extension()
        );
    }

    #[test]
    fn validation_texts_pass_through_and_native_profiles_refuse_export() {
        let error = flatten::<()>(
            Ok(Err(AppError::validation(
                "request",
                "External launcher export requires a trainer path.",
            ))),
            "x",
        )
        .unwrap_err();
        assert_eq!(
            error.kind,
            ServiceErrorKind::Validation { field: "request" }
        );
        assert_eq!(
            error.message,
            "External launcher export requires a trainer path."
        );
        // A missing folder or profile is this flow's fixed sentence.
        let missing = shown_error(
            ServiceError::new(
                ServiceErrorKind::NotFound,
                "could not find the folder for the file",
            ),
            "Could not write the file.",
        );
        assert_eq!(missing.message, "Could not write the file.");
        let refused = exporting(None).unwrap_err();
        assert_eq!(
            refused.kind(),
            crosshook_app::AppErrorKind::Validation { field: "method" }
        );
    }
}

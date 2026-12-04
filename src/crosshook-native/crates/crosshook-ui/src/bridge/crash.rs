//! Crash reporting I/O for the native UI: the panic hook's file sink, the
//! notice for an unacknowledged crash, Dismiss, and the native sections of
//! the diagnostics export.

use std::future::Future;
use std::path::PathBuf;

use crosshook_app::crash_log::{redact_home_paths, CrashLogDir};
use crosshook_app::presenter::sanitize_display_path_with_home;
use crosshook_app::services::{DiagnosticAttachment, DiagnosticsRequest, ExportFile};
use crosshook_core::logging::recent_lines;
use crosshook_view_model::{ServiceError, ServiceErrorKind};

use super::session::Session;
use crate::crash::{self, renderer_summary, session_summary, CrashContext, CrashNotice, CrashSink};
use crate::platform::renderer::RendererPlan;

/// Writes reports to the crash log directory; `None` when the data
/// directory could not be resolved (the hook then uses stderr only).
struct FileSink {
    dir: Option<CrashLogDir>,
    /// `HOME`, read once at install so the hook does no env lookups.
    home: String,
}

impl CrashSink for FileSink {
    fn recent_lines(&self) -> Vec<String> {
        recent_lines()
    }

    fn redact(&self, text: &str) -> String {
        redact_home_paths(text, &self.home)
    }

    fn persist(&self, report: &str) -> Result<String, String> {
        let dir = self
            .dir
            .as_ref()
            .ok_or_else(|| "no log directory".to_owned())?;
        let path = dir.write_now(report).map_err(|error| error.to_string())?;
        Ok(display(&path, &self.home))
    }

    fn stderr(&self, text: &str) {
        use std::io::Write as _;
        let _ = writeln!(std::io::stderr().lock(), "{text}");
    }
}

fn display(path: &std::path::Path, home: &str) -> String {
    sanitize_display_path_with_home(path, Some(std::path::Path::new(home)))
}

/// Installs the panic hook for this session and returns the notice for a
/// crash the user has not acknowledged yet. Call after [`super::start`] and
/// before the event loop.
pub fn install_crash_reporting(session: &Session) -> Option<CrashNotice> {
    let dir = CrashLogDir::resolve();
    let notice = dir.as_ref().and_then(pending_notice);
    let context = CrashContext::new(
        renderer_summary(session.plan()),
        session_summary(
            |key| std::env::var(key).ok(),
            crosshook_core::platform::is_flatpak(),
        ),
    );
    let home = std::env::var("HOME").unwrap_or_default();
    crash::install(context, FileSink { dir, home });
    notice
}

/// The notice for `dir`'s unacknowledged crash, if any.
fn pending_notice(dir: &CrashLogDir) -> Option<CrashNotice> {
    let pending = dir.pending()?;
    Some(CrashNotice {
        report: pending.report,
        log_path: pending.log_path,
    })
}

/// Dismiss: deletes the marker for the notice's log on a tokio worker
/// (never the UI thread). A newer crash's marker is kept.
pub fn acknowledge_crash(session: &Session, log_path: PathBuf) {
    let Some(dir) = CrashLogDir::resolve() else {
        return;
    };
    session.handle().spawn_blocking(move || {
        if let Err(error) = dir.acknowledge(&log_path) {
            tracing::warn!(%error, "the crash notice marker could not be removed");
        }
    });
}

/// The native UI's sections of the diagnostics export: the renderer plan
/// and adapter (`renderer.txt`) and the recent log lines (`ui.log`). Crash
/// logs are added by the diagnostics service itself.
fn native_attachments(
    plan: &RendererPlan,
    adapter: Option<&str>,
    adapters: &[String],
    lines: &[String],
) -> Vec<DiagnosticAttachment> {
    let mut renderer = format!(
        "{}adapter: {}\n",
        renderer_summary(plan),
        adapter.unwrap_or("not selected yet")
    );
    // gpui's enumeration in its preference order, then the probe Phase A
    // decided from (M5-03).
    if adapters.is_empty() {
        renderer.push_str("adapters enumerated: none recorded\n");
    }
    for listed in adapters {
        renderer.push_str(&format!("adapter enumerated: {listed}\n"));
    }
    renderer.push_str("\n[gpu environment]\n");
    renderer.push_str(&plan.gpu.report);
    let mut ui_log = lines.join("\n");
    if !ui_log.is_empty() {
        ui_log.push('\n');
    }
    vec![
        DiagnosticAttachment {
            name: "renderer.txt".to_owned(),
            contents: renderer.into_bytes(),
        },
        DiagnosticAttachment {
            name: "ui.log".to_owned(),
            contents: ui_log.into_bytes(),
        },
    ]
}

/// A finished diagnostics export: the archive path and its display form
/// (home redacted).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportedBundle {
    /// Absolute archive path.
    pub path: PathBuf,
    /// The path with the home directory redacted.
    pub display: String,
    /// Counts of what the bundle holds, as one line.
    pub summary: String,
}

/// Exports a diagnostic bundle with the native UI sections (renderer and
/// adapter, recent UI log lines, and `native.txt`: build, toolkit pin, scale
/// factor, session, Flatpak runtime and the Steam Deck flag) to `file` (the
/// save dialog's pick; `replace` when the chooser authorized overwriting).
/// Host reads (`/.flatpak-info`, the Deck probe) run on a blocking worker of
/// the app runtime, never the UI thread. The Settings screen (M3-09) calls
/// this.
pub fn export_diagnostics(
    session: &Session,
    redact_paths: bool,
    file: PathBuf,
    replace: bool,
) -> impl Future<Output = Result<ExportedBundle, ServiceError>> + Send + 'static {
    let app = session.app().clone();
    let mut attachments = native_attachments(
        session.plan(),
        crash::recorded_adapter().as_deref(),
        &crate::platform::logging::enumerated_adapters(),
        &recent_lines(),
    );
    let gamepads = super::gamepad::diagnostic_attachment();
    let scale_factor = crash::recorded_scale_factor();
    let handle = session.handle().clone();
    async move {
        attachments.push(gamepads.map_err(|_| {
            ServiceError::new(
                ServiceErrorKind::Internal,
                "could not serialize gamepad diagnostics",
            )
        })?);
        let export = handle.spawn(async move {
            let host = tokio::task::spawn_blocking(move || host_summary(scale_factor))
                .await
                .unwrap_or_else(|_| "host facts unavailable: the probe stopped\n".to_owned());
            attachments.push(DiagnosticAttachment {
                name: "native.txt".to_owned(),
                contents: host.into_bytes(),
            });
            app.services()
                .diagnostics
                .export(DiagnosticsRequest {
                    redact_paths,
                    output_dir: None,
                    attachments,
                    output_file: Some(ExportFile {
                        path: file,
                        replace,
                    }),
                })
                .await
        });
        match export.await {
            Ok(Ok(export)) => Ok(ExportedBundle {
                summary: format!(
                    "{} profiles, {} log files, {} Proton installs",
                    export.summary.profile_count,
                    export.summary.log_file_count,
                    export.summary.proton_install_count
                ),
                path: export.archive_path,
                display: export.display_path,
            }),
            Ok(Err(error)) => Err(ServiceError::from(error)),
            Err(error) if error.is_cancelled() => Err(ServiceError::new(
                ServiceErrorKind::Cancelled,
                "the diagnostics export was cancelled",
            )),
            Err(_) => Err(ServiceError::new(
                ServiceErrorKind::Internal,
                "the diagnostics export stopped unexpectedly",
            )),
        }
    }
}

/// `native.txt` plus the session lines (blocking host reads).
#[allow(clippy::disallowed_methods)] // runs on a tokio blocking worker, never a UI thread
fn host_summary(scale_factor: Option<f32>) -> String {
    let flatpak = crosshook_core::platform::is_flatpak();
    let runtime = if flatpak {
        std::fs::read_to_string("/.flatpak-info")
            .ok()
            .and_then(|info| crash::flatpak_runtime(&info))
    } else {
        None
    };
    let facts = crash::NativeFacts {
        version: crash::VERSION,
        git_rev: crash::GIT_REV,
        toolkit: crash::TOOLKIT,
        scale_factor,
        flatpak_runtime: runtime,
        steam_deck: crosshook_core::platform::is_steam_deck(),
    };
    let mut text = crash::native_summary(&facts);
    text.push_str(&session_summary(|key| std::env::var(key).ok(), flatpak));
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::renderer::{Renderer, RequestSource};

    #[test]
    fn crash_notice_appears_after_a_crash_and_dismiss_clears_it() {
        let temp = tempfile::tempdir().unwrap();
        let dir = CrashLogDir::at(temp.path());
        assert_eq!(pending_notice(&dir), None);

        let sink = FileSink {
            dir: Some(dir.clone()),
            home: "/home/tester".to_owned(),
        };
        let report = sink.redact("panicked at /home/tester/x.rs");
        let shown = sink.persist(&report).unwrap();
        assert!(!shown.is_empty());

        let notice = pending_notice(&dir).expect("notice on the next start");
        assert_eq!(notice.report.as_deref(), Some("panicked at $HOME/x.rs"));
        dir.acknowledge(&notice.log_path).unwrap();
        assert_eq!(pending_notice(&dir), None);
    }

    #[test]
    fn crash_sink_without_a_directory_reports_an_error() {
        let sink = FileSink {
            dir: None,
            home: String::new(),
        };
        assert!(sink.persist("report").is_err());
    }

    #[test]
    fn crash_native_attachments_hold_the_renderer_and_ui_log() {
        let plan = RendererPlan {
            renderer: Renderer::Gl,
            requested: Renderer::Auto,
            request_source: RequestSource::Default,
            source: RequestSource::Default,
            reason: crate::platform::renderer::DecisionReason::Preferred,
            gpu: Default::default(),
            notice_shown: None,
            attempted: None,
            fallback_reason: None,
            applied: Vec::new(),
            originals: Vec::new(),
            kept_explicit: Vec::new(),
            warnings: Vec::new(),
        };
        let adapters =
            ["GPU (vendor=0x1002, device=0x7550, backend=Vulkan, type=DiscreteGpu)".to_owned()];
        let attachments = native_attachments(
            &plan,
            Some("adapter=\"GPU\""),
            &adapters,
            &["a".into(), "b".into()],
        );
        let names: Vec<&str> = attachments.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["renderer.txt", "ui.log"]);
        let renderer = String::from_utf8(attachments[0].contents.clone()).unwrap();
        assert!(renderer.contains("renderer: gl"));
        assert!(renderer.contains("adapter: adapter=\"GPU\""));
        assert!(renderer.contains("reason: it is the preferred GPU path"));
        assert!(renderer.contains("adapter enumerated: GPU (vendor=0x1002"));
        assert!(renderer.contains("[gpu environment]\n"));
        assert_eq!(attachments[1].contents, b"a\nb\n");
    }
}

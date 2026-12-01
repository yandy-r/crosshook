//! Crash reporting I/O for the native UI: the panic hook's file sink, the
//! notice for an unacknowledged crash, Dismiss, and the native sections of
//! the diagnostics export.

use std::future::Future;
use std::path::PathBuf;

use crosshook_app::crash_log::{redact_home_paths, CrashLogDir};
use crosshook_app::presenter::sanitize_display_path_with_home;
use crosshook_app::services::{DiagnosticAttachment, DiagnosticsRequest};
use crosshook_core::logging::recent_lines;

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
    lines: &[String],
) -> Vec<DiagnosticAttachment> {
    let renderer = format!(
        "{}adapter: {}\n",
        renderer_summary(plan),
        adapter.unwrap_or("not selected yet")
    );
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

/// Exports a diagnostic bundle with the native UI sections; resolves to the
/// archive's display path (home redacted) or a user-safe error message.
/// Runs on the app runtime. The settings screen (M3-09) calls this.
pub fn export_diagnostics(
    session: &Session,
    redact_paths: bool,
    output_dir: Option<PathBuf>,
) -> impl Future<Output = Result<String, String>> + Send + 'static {
    let app = session.app().clone();
    let attachments = native_attachments(
        session.plan(),
        crash::recorded_adapter().as_deref(),
        &recent_lines(),
    );
    let handle = session.handle().clone();
    async move {
        let export = handle.spawn(async move {
            app.services()
                .diagnostics
                .export(DiagnosticsRequest {
                    redact_paths,
                    output_dir,
                    attachments,
                })
                .await
        });
        match export.await {
            Ok(Ok(export)) => Ok(export.display_path),
            Ok(Err(error)) => Err(error.to_string()),
            Err(_) => Err("the diagnostics export stopped unexpectedly".to_owned()),
        }
    }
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
            source: RequestSource::Default,
            attempted: None,
            fallback_reason: None,
            applied: Vec::new(),
            originals: Vec::new(),
            kept_explicit: Vec::new(),
            warnings: Vec::new(),
        };
        let attachments =
            native_attachments(&plan, Some("adapter=\"GPU\""), &["a".into(), "b".into()]);
        let names: Vec<&str> = attachments.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["renderer.txt", "ui.log"]);
        let renderer = String::from_utf8(attachments[0].contents.clone()).unwrap();
        assert!(renderer.contains("renderer: gl"));
        assert!(renderer.contains("adapter: adapter=\"GPU\""));
        assert_eq!(attachments[1].contents, b"a\nb\n");
    }
}

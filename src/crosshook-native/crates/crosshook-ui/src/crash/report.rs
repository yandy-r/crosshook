//! Crash report text. Pure: every input is passed in.

use std::fmt::Write as _;
use std::panic::PanicHookInfo;

use crate::platform::renderer::{DecisionReason, RendererPlan};

/// Longest panic message kept (an `assert_eq!` on a large value can be huge).
const MAX_MESSAGE_BYTES: usize = 16 * 1024;
/// Longest backtrace kept; with the 200 log lines the report stays well
/// under the 1 MiB the notice and the export read back.
const MAX_BACKTRACE_BYTES: usize = 256 * 1024;

/// `text` cut to `max` bytes at a character boundary, marked when cut.
fn bounded(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_owned();
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{} [truncated]", &text[..end])
}

/// The panic itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PanicDetails {
    /// Panicking thread's name, or `unnamed`.
    pub thread: String,
    /// The panic message (`<non-string payload>` when it is not text).
    pub message: String,
    /// `file:line:column`, or `unknown`.
    pub location: String,
}

impl PanicDetails {
    /// Reads the details from a panic hook's info.
    pub fn from_hook(info: &PanicHookInfo<'_>) -> Self {
        let payload = info.payload();
        let message = payload
            .downcast_ref::<&str>()
            .map(|text| (*text).to_owned())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "<non-string payload>".to_owned());
        Self {
            thread: std::thread::current()
                .name()
                .unwrap_or("unnamed")
                .to_owned(),
            message,
            location: info.location().map_or_else(
                || "unknown".to_owned(),
                |at| format!("{}:{}:{}", at.file(), at.line(), at.column()),
            ),
        }
    }
}

/// Everything a crash report contains.
#[derive(Debug, Clone)]
pub struct ReportFacts<'a> {
    pub version: &'a str,
    pub git_rev: &'a str,
    pub toolkit: &'a str,
    /// [`renderer_summary`] lines.
    pub renderer: &'a str,
    /// The adapter line recorded when the window opened.
    pub adapter: Option<String>,
    /// `crate::crash::session_summary` lines.
    pub session: &'a str,
    pub panic: PanicDetails,
    pub backtrace: String,
    /// Recent log lines, oldest first.
    pub recent_lines: Vec<String>,
}

/// The crash report text (not yet redacted).
pub fn render_report(facts: &ReportFacts<'_>) -> String {
    let mut out = String::with_capacity(16 * 1024);
    // Writing to a `String` cannot fail.
    let _ = writeln!(out, "CrossHook native UI crash report");
    let _ = writeln!(out, "version: {}", facts.version);
    let _ = writeln!(out, "git revision: {}", facts.git_rev);
    let _ = writeln!(out, "toolkit: {}", facts.toolkit);
    let _ = writeln!(out, "\n[renderer]\n{}", facts.renderer.trim_end());
    let _ = writeln!(
        out,
        "adapter: {}",
        facts.adapter.as_deref().unwrap_or("not selected yet")
    );
    let _ = writeln!(out, "\n[session]\n{}", facts.session.trim_end());
    let _ = writeln!(out, "\n[panic]");
    let _ = writeln!(out, "thread: {}", facts.panic.thread);
    let _ = writeln!(
        out,
        "message: {}",
        bounded(&facts.panic.message, MAX_MESSAGE_BYTES)
    );
    let _ = writeln!(out, "location: {}", facts.panic.location);
    let _ = writeln!(
        out,
        "\n[backtrace]\n{}",
        bounded(facts.backtrace.trim_end(), MAX_BACKTRACE_BYTES)
    );
    let _ = writeln!(out, "\n[recent log lines: {}]", facts.recent_lines.len());
    for line in &facts.recent_lines {
        let _ = writeln!(out, "{line}");
    }
    out
}

/// The renderer plan as `key: value` lines (crash reports and the
/// diagnostics export).
pub fn renderer_summary(plan: &RendererPlan) -> String {
    let none = |items: &[&str]| {
        if items.is_empty() {
            "none".to_owned()
        } else {
            items.join(", ")
        }
    };
    let mut out = String::new();
    let _ = writeln!(out, "renderer: {}", plan.renderer);
    let _ = writeln!(out, "source: {}", plan.source.as_str());
    let _ = writeln!(out, "reason: {}", plan.reason.describe());
    let _ = writeln!(
        out,
        "crash marker triggered the fallback: {}",
        if matches!(plan.reason, DecisionReason::PreviousCrash { .. }) {
            "yes"
        } else {
            "no"
        }
    );
    if let Some(attempted) = plan.attempted {
        let _ = writeln!(out, "fallback attempted: {attempted}");
    }
    let _ = writeln!(
        out,
        "fallback reason: {}",
        plan.fallback_reason.as_deref().unwrap_or("none")
    );
    let _ = writeln!(out, "loader variables set: {}", none(&plan.applied));
    let _ = writeln!(out, "loader variables kept: {}", none(&plan.kept_explicit));
    for warning in &plan.warnings {
        let _ = writeln!(out, "warning: {warning}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::renderer::{Renderer, RequestSource};

    fn plan() -> RendererPlan {
        RendererPlan {
            renderer: Renderer::Auto,
            requested: Renderer::Auto,
            request_source: RequestSource::Default,
            source: RequestSource::Default,
            reason: crate::platform::renderer::DecisionReason::Preferred,
            gpu: Default::default(),
            notice_shown: None,
            attempted: Some(Renderer::Vulkan),
            fallback_reason: Some("window failed".to_owned()),
            applied: vec!["VK_ICD_FILENAMES"],
            originals: Vec::new(),
            kept_explicit: Vec::new(),
            warnings: vec!["driver missing".to_owned()],
        }
    }

    #[test]
    fn crash_bounded_cuts_at_a_character_boundary() {
        assert_eq!(bounded("short", 10), "short");
        assert_eq!(bounded("ééé", 3), "é [truncated]");
    }

    #[test]
    fn crash_renderer_summary_lists_the_plan() {
        let summary = renderer_summary(&plan());
        for expected in [
            "renderer: auto",
            "reason: it is the preferred GPU path",
            "crash marker triggered the fallback: no",
            "fallback attempted: vulkan",
            "fallback reason: window failed",
            "loader variables set: VK_ICD_FILENAMES",
            "loader variables kept: none",
            "warning: driver missing",
        ] {
            assert!(summary.contains(expected), "{expected} in {summary}");
        }
    }

    #[test]
    fn crash_report_has_every_section_in_order() {
        let facts = ReportFacts {
            version: "1.2.3",
            git_rev: "abc123",
            toolkit: "gpui-pre 0.3.14, gpui-kit 0.11.0",
            renderer: "renderer: auto\n",
            adapter: Some("adapter=\"Test\"".to_owned()),
            session: "type: wayland\n",
            panic: PanicDetails {
                thread: "main".to_owned(),
                message: "boom".to_owned(),
                location: "src/x.rs:1:2".to_owned(),
            },
            backtrace: "0: frame".to_owned(),
            recent_lines: vec!["one".to_owned(), "two".to_owned()],
        };
        let report = render_report(&facts);
        let order = [
            "version: 1.2.3",
            "git revision: abc123",
            "toolkit: gpui-pre 0.3.14",
            "[renderer]\nrenderer: auto",
            "adapter: adapter=\"Test\"",
            "[session]\ntype: wayland",
            "thread: main",
            "message: boom",
            "location: src/x.rs:1:2",
            "[backtrace]\n0: frame",
            "[recent log lines: 2]\none\ntwo",
        ];
        let mut from = 0;
        for part in order {
            let at = report[from..]
                .find(part)
                .unwrap_or_else(|| panic!("{part:?} missing or out of order in {report}"));
            from += at + part.len();
        }
    }
}

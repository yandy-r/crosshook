//! The diagnostic report modal (Classic `LaunchPanelFeedback.tsx`, diagnostic branch): the
//! report of the launch's last session, with Show Details and Copy Report.
//!
//! Report text comes from the game's log, so every line is flattened and bounded before it
//! is drawn; the text is selectable. Copy Report writes the report as JSON through the
//! clipboard seam, only when activated.

use std::cell::Cell;
use std::rc::Rc;

use crosshook_view_model::launch::preview::Severity;
use crosshook_view_model::launch::DiagnosticReport;
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::overlay::{
    DialogRole, DismissPolicy, ModalCx, ModalId, ModalSpec, Overlays,
};
use crosshook_widgets::text::one_line;
use crosshook_widgets::theme::styles::{self, ButtonVariant, TextRole};
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    div, AnyElement, App, InteractiveElement as _, IntoElement as _, ParentElement as _,
    Styled as _, Window,
};

use crate::platform::clipboard::Clipboard;
use crate::screens::profiles::dialogs;

/// Button suffixes (`overlay.<id>.<suffix>`).
pub const DETAILS: &str = "details";
pub const COPY: &str = "copy";
pub const CLOSE: &str = "close";

/// Longest line of report text drawn.
const MAX_LINE: usize = 400;

/// Opens the report; `None` when the overlay stack is full.
pub fn open(
    report: DiagnosticReport,
    clipboard: Rc<dyn Clipboard>,
    overlays: &Overlays,
    cx: &mut App,
) -> Option<ModalId> {
    let expanded = Rc::new(Cell::new(false));
    let copied = Rc::new(Cell::new(false));
    let report = Rc::new(report);
    let spec = ModalSpec::new("Launch diagnostic report")
        .role(DialogRole::Dialog)
        .dismiss(DismissPolicy::DIALOG)
        .description(&report.summary)
        .initial_focus(CLOSE);
    let weak = overlays.downgrade();
    let content =
        move |mcx: &ModalCx, focus: &mut FocusLayer, window: &mut Window, cx: &mut App| {
            let theme = Theme::global(cx).clone();
            let mut buttons = Vec::new();
            if report.has_details() {
                let expanded = expanded.clone();
                let label = if expanded.get() {
                    "Show Less"
                } else {
                    "Show Details"
                };
                buttons.push(dialogs::button(
                    mcx,
                    focus,
                    DETAILS,
                    label,
                    ButtonVariant::Secondary,
                    true,
                    move |window, _| {
                        expanded.set(!expanded.get());
                        window.refresh();
                    },
                    window,
                    cx,
                ));
            }
            {
                let (copied, clipboard, report) =
                    (copied.clone(), clipboard.clone(), report.clone());
                let label = if copied.get() {
                    "Copied!"
                } else {
                    "Copy Report"
                };
                buttons.push(dialogs::button(
                    mcx,
                    focus,
                    COPY,
                    label,
                    ButtonVariant::Secondary,
                    true,
                    move |window, cx| {
                        clipboard.write_text(&report.copy_text, cx);
                        copied.set(true);
                        window.refresh();
                    },
                    window,
                    cx,
                ));
            }
            {
                let (weak, id) = (weak.clone(), mcx.id);
                buttons.push(dialogs::button(
                    mcx,
                    focus,
                    CLOSE,
                    "Close",
                    ButtonVariant::Primary,
                    true,
                    move |_, cx| {
                        if let Some(overlays) = weak.upgrade() {
                            overlays.close(id, cx);
                        }
                    },
                    window,
                    cx,
                ));
            }
            dialogs::frame(
                &theme,
                "Launch diagnostic report",
                body(&theme, &report, expanded.get()),
                buttons,
            )
        };
    overlays.open_modal(spec, content, cx)
}

fn tone(severity: Severity) -> ColorToken {
    match severity {
        Severity::Fatal => ColorToken::Danger,
        Severity::Warning => ColorToken::Warning,
        Severity::Info => ColorToken::TextMuted,
    }
}

fn label(severity: Severity) -> &'static str {
    match severity {
        Severity::Fatal => "fatal",
        Severity::Warning => "warning",
        Severity::Info => "info",
    }
}

fn line(theme: &Theme, role: TextRole, text: &str) -> AnyElement {
    styles::text(theme, role)
        .apply(div())
        .child(one_line(text, MAX_LINE))
        .into_any_element()
}

/// One badge-and-title row with its help line.
fn item(theme: &Theme, severity: Severity, title: &str, help: &str) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(2.0))
        .child(
            div()
                .flex()
                .gap(theme.spacing(8.0))
                .child(
                    styles::text(theme, TextRole::Caption)
                        .apply(div())
                        .text_color(theme.color(tone(severity)))
                        .child(label(severity)),
                )
                .child(
                    styles::text(theme, TextRole::Body)
                        .apply(div())
                        .min_w_0()
                        .child(one_line(title, MAX_LINE)),
                ),
        )
        .child(line(theme, TextRole::Muted, help))
        .into_any_element()
}

/// The report's rows: header, exit, matches and, when expanded, exit details and suggestions.
pub fn body(theme: &Theme, report: &DiagnosticReport, expanded: bool) -> Vec<AnyElement> {
    let mut rows = vec![
        div()
            .flex()
            .gap(theme.spacing(8.0))
            .debug_selector(|| "launch.diagnostic.summary".into())
            .child(
                styles::text(theme, TextRole::Caption)
                    .apply(div())
                    .text_color(theme.color(tone(report.severity)))
                    .child(report.severity_label()),
            )
            .child(
                styles::text(theme, TextRole::Body)
                    .apply(div())
                    .child(one_line(&report.summary, MAX_LINE)),
            )
            .into_any_element(),
        line(theme, TextRole::Muted, &report.exit_description),
    ];
    rows.extend(
        report
            .shown_matches(expanded)
            .into_iter()
            .map(|m| item(theme, m.severity, &m.summary, &m.suggestion)),
    );
    if expanded {
        rows.push(line(
            theme,
            TextRole::Muted,
            &format!("Exit mode: {}", report.failure_mode),
        ));
        let or_na = |v: Option<i32>| v.map_or_else(|| "n/a".to_owned(), |v| v.to_string());
        rows.push(line(
            theme,
            TextRole::Muted,
            &format!(
                "Exit code: {} | Signal: {}",
                or_na(report.exit_code),
                or_na(report.signal)
            ),
        ));
        rows.extend(
            report
                .suggestions
                .iter()
                .map(|s| item(theme, s.severity, &s.title, &s.description)),
        );
    }
    rows
}

/// A report for tests.
#[cfg(test)]
pub fn sample_report(summary: &str) -> DiagnosticReport {
    use crosshook_view_model::launch::{DiagnosticMatch, DiagnosticSuggestion};
    DiagnosticReport {
        severity: Severity::Fatal,
        summary: summary.to_owned(),
        exit_description: "The process was killed by SIGSEGV.".into(),
        failure_mode: "segfault".into(),
        exit_code: None,
        signal: Some(11),
        pattern_matches: vec![DiagnosticMatch {
            severity: Severity::Fatal,
            summary: "Missing DirectX runtime".into(),
            suggestion: "Install d3dx9 in the prefix.".into(),
        }],
        suggestions: vec![DiagnosticSuggestion {
            severity: Severity::Info,
            title: "Check the log".into(),
            description: "Open the launch log for details.".into(),
        }],
        copy_text: format!("{{\n  \"summary\": \"{summary}\"\n}}"),
    }
}

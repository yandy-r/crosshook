//! The post-exit diagnostic report of a launch session, as the report modal shows it
//! (Classic `LaunchPanelFeedback.tsx`, diagnostic branch).
//!
//! The service sanitizes the report before publishing it. The modal shows the summary, the
//! exit description, exit mode, code and signal, the pattern matches (fatal first, three
//! until expanded) and the suggestions; "Copy Report" copies `copy_text`, the report as
//! pretty JSON (Classic `JSON.stringify(report, null, 2)`), only when the user asks.
//!
//! Runtime-only.

use super::preview::Severity;

/// One known failure pattern found in the log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiagnosticMatch {
    /// Severity.
    pub severity: Severity,
    /// One-line summary.
    pub summary: String,
    /// What to do.
    pub suggestion: String,
}

/// One suggestion of the report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiagnosticSuggestion {
    /// Severity.
    pub severity: Severity,
    /// Title.
    pub title: String,
    /// Description.
    pub description: String,
}

/// A session's post-exit diagnostic report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiagnosticReport {
    /// Overall severity.
    pub severity: Severity,
    /// One-line summary.
    pub summary: String,
    /// What the exit means.
    pub exit_description: String,
    /// Exit classification (`clean_exit`, `crash`, …).
    pub failure_mode: String,
    /// Exit code, when it exited normally.
    pub exit_code: Option<i32>,
    /// Terminating signal, when killed by one.
    pub signal: Option<i32>,
    /// Pattern matches, in report order.
    pub pattern_matches: Vec<DiagnosticMatch>,
    /// Suggestions, in report order.
    pub suggestions: Vec<DiagnosticSuggestion>,
    /// The report as pretty JSON, copied on request.
    pub copy_text: String,
}

/// How many pattern matches show before "Show Details".
pub const COLLAPSED_MATCHES: usize = 3;

impl DiagnosticReport {
    /// The pattern matches sorted fatal, warning, info (stable within a severity), the first
    /// [`COLLAPSED_MATCHES`] unless `expanded` (Classic `sortPatternMatchesBySeverity`).
    #[must_use]
    pub fn shown_matches(&self, expanded: bool) -> Vec<&DiagnosticMatch> {
        let mut sorted: Vec<&DiagnosticMatch> = self.pattern_matches.iter().collect();
        sorted.sort_by_key(|m| m.severity);
        if !expanded {
            sorted.truncate(COLLAPSED_MATCHES);
        }
        sorted
    }

    /// Whether "Show Details" has anything to add (Classic's condition).
    #[must_use]
    pub fn has_details(&self) -> bool {
        self.pattern_matches.len() > COLLAPSED_MATCHES || !self.suggestions.is_empty()
    }

    /// The badge label of the report (`Fatal`, `Warning`, `Info`).
    #[must_use]
    pub fn severity_label(&self) -> &'static str {
        match self.severity {
            Severity::Fatal => "Fatal",
            Severity::Warning => "Warning",
            Severity::Info => "Info",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matched(severity: Severity, summary: &str) -> DiagnosticMatch {
        DiagnosticMatch {
            severity,
            summary: summary.into(),
            suggestion: String::new(),
        }
    }

    fn report(matches: Vec<DiagnosticMatch>, suggestions: usize) -> DiagnosticReport {
        DiagnosticReport {
            severity: Severity::Fatal,
            summary: "The game crashed.".into(),
            exit_description: "Segmentation fault".into(),
            failure_mode: "crash".into(),
            exit_code: None,
            signal: Some(11),
            pattern_matches: matches,
            suggestions: (0..suggestions)
                .map(|i| DiagnosticSuggestion {
                    severity: Severity::Info,
                    title: format!("tip {i}"),
                    description: String::new(),
                })
                .collect(),
            copy_text: "{}".into(),
        }
    }

    #[test]
    fn matches_sort_fatal_first_and_collapse_to_three() {
        let r = report(
            vec![
                matched(Severity::Info, "i1"),
                matched(Severity::Fatal, "f1"),
                matched(Severity::Warning, "w1"),
                matched(Severity::Fatal, "f2"),
            ],
            0,
        );
        let shown: Vec<&str> = r
            .shown_matches(false)
            .iter()
            .map(|m| m.summary.as_str())
            .collect();
        assert_eq!(shown, ["f1", "f2", "w1"]);
        assert_eq!(r.shown_matches(true).len(), 4);
        assert!(r.has_details());
        assert_eq!(r.severity_label(), "Fatal");
    }

    #[test]
    fn details_exist_only_with_more_matches_or_suggestions() {
        assert!(!report(vec![matched(Severity::Warning, "w")], 0).has_details());
        assert!(report(vec![], 1).has_details());
    }
}

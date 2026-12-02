//! The review stage's readiness display model: the snapshot flattened, bounded and grouped once,
//! so a frame only draws it.
//!
//! The text comes from the readiness catalog, which a user file can replace, so every piece is
//! flattened and bounded here, never per frame. The wizard rebuilds the model when the
//! readiness view changes (the intents that change it: opening, a probe starting or answering,
//! the cache loading) and shares it with the modal through an `Rc`, so a frame clones a pointer
//! and not the snapshot. At most [`MAX_ROWS`] checks, tools and caveat items are kept; the rest
//! are counted for a "more not shown" line.
//!
//! Copy command is offered only for a command that is plain printable ASCII and that the
//! sanitizer leaves unchanged ([`copyable`]), so what is copied is exactly what is shown.

use crosshook_view_model::onboarding::{
    group_tools, has_install_help, severity_badge, summary_line, tool_badge, BadgeTone,
    DeckCaveats, HostToolRow, ReadinessCheck, ReadinessView, ToolBadge, UmuGuidance,
};
use crosshook_widgets::text::{one_line, visible};

/// Longest tool name, category or distro label drawn.
pub(super) const MAX_LABEL: usize = 80;
/// Longest check message, remediation or error line drawn.
pub(super) const MAX_LINE: usize = 240;
/// Longest alternatives, description or caveat line drawn.
pub(super) const MAX_TEXT: usize = 400;
/// Longest install command drawn and copied. A command that does not fit (or is changed by the
/// text sanitizer) is shown cut and cannot be copied.
pub(super) const MAX_COMMAND: usize = 2000;
/// Most checks, tools and caveat items drawn; the rest are counted, not drawn.
pub(super) const MAX_ROWS: usize = 200;

/// What Copy command copies for `command`: the command itself, only when it is non-blank
/// printable ASCII (a space is allowed) and the sanitizer leaves it unchanged (no cut). A
/// lookalike character (a no-break space, a Cyrillic letter) would pass the sanitizer but
/// read differently from what a shell runs, so it is refused too.
#[must_use]
pub(super) fn copyable(command: &str) -> Option<&str> {
    let plain = command.chars().all(|c| c.is_ascii_graphic() || c == ' ');
    (plain && !command.trim().is_empty() && visible(command, MAX_COMMAND) == command)
        .then_some(command)
}

/// Splits `rows` into the first [`MAX_ROWS`] and the number left out.
fn capped<T>(rows: impl IntoIterator<Item = T>) -> (Vec<T>, usize) {
    let mut rows: Vec<T> = rows.into_iter().collect();
    let hidden = rows.len().saturating_sub(MAX_ROWS);
    rows.truncate(MAX_ROWS);
    (rows, hidden)
}

/// An install command as drawn, and what Copy copies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Command {
    /// The line shown: `Family: command` or the command.
    pub line: String,
    /// The text Copy command writes; `None` when the command may not be copied.
    pub copy: Option<String>,
}

impl Command {
    fn new(command: &str, family: Option<&str>) -> Self {
        let line = visible(command, MAX_COMMAND);
        let family = family
            .map(|family| one_line(family, MAX_LABEL))
            .filter(|family| !family.is_empty());
        Self {
            line: match family {
                Some(family) => format!("{family}: {line}"),
                None => line,
            },
            copy: copyable(command).map(str::to_owned),
        }
    }
}

/// One system check row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CheckLine {
    pub glyph: &'static str,
    pub tone: BadgeTone,
    pub message: String,
    pub remediation: Option<String>,
}

impl CheckLine {
    fn new(check: &ReadinessCheck) -> Self {
        let (glyph, tone) = severity_badge(check.severity);
        Self {
            glyph,
            tone,
            message: one_line(&check.message, MAX_LINE),
            remediation: check
                .remediation
                .as_deref()
                .map(|text| one_line(text, MAX_LINE))
                .filter(|text| !text.is_empty()),
        }
    }
}

/// The Install help of one tool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Help {
    pub command: Option<Command>,
    pub alternatives: Option<String>,
    /// The documentation link, handed to the allow-listed opener when pressed.
    pub docs: Option<String>,
}

/// One host tool row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ToolLine {
    /// The row's position among the drawn tools, in group order. It names the row's controls
    /// (`tool.<index>.help`), so two tools sharing an id never share a control.
    pub index: usize,
    /// The catalog's tool id, which says which tool an open Install help belongs to.
    pub id: String,
    /// The sanitized display name.
    pub name: String,
    pub badge: ToolBadge,
    /// Install help, for a tool that has any ([`has_install_help`]).
    pub help: Option<Help>,
}

impl ToolLine {
    fn new(index: usize, tool: &HostToolRow) -> Self {
        let help = has_install_help(tool).then(|| Help {
            command: tool
                .install_command
                .as_deref()
                .map(|command| Command::new(command, tool.install_distro_family.as_deref())),
            alternatives: tool
                .alternatives
                .as_deref()
                .map(|text| one_line(text, MAX_TEXT))
                .filter(|text| !text.is_empty()),
            docs: tool
                .docs_url
                .as_deref()
                .filter(|url| !url.trim().is_empty())
                .map(str::to_owned),
        });
        Self {
            index,
            id: tool.tool_id.clone(),
            name: one_line(&tool.display_name, MAX_LABEL),
            badge: tool_badge(tool),
            help,
        }
    }
}

/// One category of tools.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Group {
    pub label: String,
    pub tools: Vec<ToolLine>,
}

/// umu-launcher install guidance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Umu {
    pub description: String,
    pub command: Option<Command>,
    pub docs: Option<String>,
}

impl Umu {
    fn new(guidance: &UmuGuidance) -> Self {
        Self {
            description: one_line(&guidance.description, MAX_TEXT),
            command: guidance
                .install_command
                .as_deref()
                .map(|command| Command::new(command, None)),
            docs: guidance
                .docs_url
                .as_deref()
                .filter(|url| !url.trim().is_empty())
                .map(str::to_owned),
        }
    }
}

/// Steam Deck gaming-mode caveats.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Deck {
    pub description: String,
    pub items: Vec<String>,
    pub items_hidden: usize,
    pub docs: Option<String>,
}

impl Deck {
    fn new(caveats: &DeckCaveats) -> Self {
        let (items, items_hidden) = capped(
            caveats
                .items
                .iter()
                .map(|item| one_line(item, MAX_TEXT))
                .filter(|item| !item.is_empty()),
        );
        Self {
            description: one_line(&caveats.description, MAX_TEXT),
            items,
            items_hidden,
            docs: caveats
                .docs_url
                .as_deref()
                .filter(|url| !url.trim().is_empty())
                .map(str::to_owned),
        }
    }
}

/// Everything the review stage draws from the readiness view.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct Display {
    /// A snapshot (live or cached) is shown.
    pub has_snapshot: bool,
    /// A probe is running.
    pub running: bool,
    /// The sentence under System Checks, when a snapshot is shown.
    pub summary: Option<String>,
    pub checks: Vec<CheckLine>,
    pub checks_hidden: usize,
    /// The note shown with a stale snapshot.
    pub stale_note: Option<&'static str>,
    /// Why the last probe failed, flattened.
    pub error: Option<String>,
    /// The detected host distro family, flattened; empty when unknown.
    pub distro: String,
    pub groups: Vec<Group>,
    pub tools_hidden: usize,
    pub umu: Option<Umu>,
    pub deck: Option<Deck>,
}

impl Display {
    pub(super) fn new(readiness: &ReadinessView<'_>) -> Self {
        let Some(snapshot) = readiness.snapshot else {
            return Self {
                running: readiness.is_running,
                stale_note: readiness.stale_note,
                error: readiness.error.map(|error| one_line(error, MAX_LINE)),
                ..Self::default()
            };
        };
        let (checks, checks_hidden) = capped(snapshot.checks.iter().map(CheckLine::new));
        let mut index = 0;
        let mut left = MAX_ROWS;
        let groups: Vec<Group> = group_tools(&snapshot.tools)
            .into_iter()
            .filter_map(|group| {
                let tools: Vec<ToolLine> = group
                    .tools
                    .into_iter()
                    .take(left)
                    .map(|tool| {
                        index += 1;
                        ToolLine::new(index - 1, tool)
                    })
                    .collect();
                left -= tools.len();
                (!tools.is_empty()).then(|| Group {
                    label: one_line(&group.label, MAX_LABEL),
                    tools,
                })
            })
            .collect();
        Self {
            has_snapshot: true,
            running: readiness.is_running,
            summary: Some(summary_line(snapshot)),
            checks,
            checks_hidden,
            stale_note: readiness.stale_note,
            error: readiness.error.map(|error| one_line(error, MAX_LINE)),
            distro: one_line(&snapshot.detected_distro_family, MAX_LABEL),
            tools_hidden: snapshot.tools.len().saturating_sub(index),
            groups,
            umu: snapshot.umu_guidance.as_ref().map(Umu::new),
            deck: snapshot.deck_caveats.as_ref().map(Deck::new),
        }
    }
}

/// The "{n} more not shown" line.
pub(super) fn more_not_shown(hidden: usize) -> String {
    format!("{hidden} more not shown")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crosshook_view_model::onboarding::{CheckSeverity, ReadinessSnapshot};

    fn tool(id: &str, category: &str) -> HostToolRow {
        HostToolRow {
            tool_id: id.to_owned(),
            display_name: format!("Tool {id}"),
            category: category.to_owned(),
            is_available: true,
            is_required: false,
            install_distro_family: None,
            install_command: None,
            alternatives: None,
            docs_url: None,
        }
    }

    fn view(snapshot: Option<&ReadinessSnapshot>) -> ReadinessView<'_> {
        ReadinessView {
            snapshot,
            source: None,
            is_running: false,
            is_stale: false,
            stale_note: None,
            error: None,
            last_checked: None,
        }
    }

    #[test]
    fn copy_wants_plain_printable_ascii_the_sanitizer_leaves_alone() {
        assert_eq!(
            copyable("sudo pacman -S gamescope"),
            Some("sudo pacman -S gamescope")
        );
        for refused in [
            "",
            "   ",
            "line one\nline two",
            "sudo \u{202e}pacman",
            "sudo\u{a0}pacman -S gamescope",
            "sudo pacman -S g\u{0430}mescope",
            "caf\u{e9}",
        ] {
            assert_eq!(copyable(refused), None, "{refused:?}");
        }
        assert!(copyable(&"x".repeat(MAX_COMMAND)).is_some());
        assert_eq!(copyable(&"x".repeat(MAX_COMMAND + 1)), None, "cut");
    }

    #[test]
    fn more_than_the_cap_of_tools_and_checks_is_counted_not_kept() {
        let snapshot = ReadinessSnapshot {
            checks: (0..MAX_ROWS + 7)
                .map(|n| ReadinessCheck {
                    field: String::new(),
                    path: String::new(),
                    message: format!("check {n}"),
                    severity: CheckSeverity::Info,
                    remediation: None,
                })
                .collect(),
            tools: (0..MAX_ROWS + 3)
                .map(|n| {
                    tool(
                        &format!("t{n}"),
                        if n % 2 == 0 { "runtime" } else { "overlay" },
                    )
                })
                .collect(),
            ..ReadinessSnapshot::default()
        };
        let display = Display::new(&view(Some(&snapshot)));
        assert_eq!(display.checks.len(), MAX_ROWS);
        assert_eq!(display.checks_hidden, 7);
        let drawn: usize = display.groups.iter().map(|group| group.tools.len()).sum();
        assert_eq!((drawn, display.tools_hidden), (MAX_ROWS, 3));
        let indexes: Vec<usize> = display
            .groups
            .iter()
            .flat_map(|group| group.tools.iter().map(|tool| tool.index))
            .collect();
        assert_eq!(
            indexes,
            (0..MAX_ROWS).collect::<Vec<_>>(),
            "unique, in drawn order"
        );
        assert_eq!(more_not_shown(3), "3 more not shown");
    }

    #[test]
    fn tools_sharing_an_id_keep_distinct_indexes() {
        let snapshot = ReadinessSnapshot {
            tools: vec![tool("dup", "runtime"), tool("dup", "runtime")],
            ..ReadinessSnapshot::default()
        };
        let display = Display::new(&view(Some(&snapshot)));
        let tools = &display.groups[0].tools;
        assert_eq!((tools[0].index, tools[1].index), (0, 1));
        assert_eq!(tools[0].id, tools[1].id);
    }

    #[test]
    fn text_is_flattened_and_bounded_once() {
        let mut hostile = tool("x", "runtime");
        hostile.display_name = format!("Bad\u{202e}\nname{}", "n".repeat(500));
        hostile.install_command = Some("sudo \u{a0}pacman".to_owned());
        hostile.install_distro_family = Some("Ar\tch".to_owned());
        hostile.alternatives = Some(format!("a\nb{}", "z".repeat(900)));
        let snapshot = ReadinessSnapshot {
            tools: vec![hostile],
            ..ReadinessSnapshot::default()
        };
        let display = Display::new(&view(Some(&snapshot)));
        let line = &display.groups[0].tools[0];
        assert!(!line.name.contains(['\n', '\u{202e}']));
        assert!(
            line.name.chars().count() <= MAX_LABEL + 1,
            "cut with an ellipsis"
        );
        let help = line.help.as_ref().expect("a tool with a command has help");
        let command = help.command.as_ref().expect("the command");
        assert_eq!(command.copy, None, "a no-break space is not copyable");
        assert!(command.line.starts_with("Ar ch: "));
        assert!(help
            .alternatives
            .as_ref()
            .is_some_and(|text| text.chars().count() <= MAX_TEXT + 1));
    }

    #[test]
    fn without_a_snapshot_only_the_probe_state_is_kept() {
        let mut running = view(None);
        running.is_running = true;
        let display = Display::new(&running);
        assert!(display.running && !display.has_snapshot && display.summary.is_none());
        let mut failed = view(None);
        failed.error = Some("boom\nline");
        assert_eq!(Display::new(&failed).error.as_deref(), Some("boom line"));
    }
}

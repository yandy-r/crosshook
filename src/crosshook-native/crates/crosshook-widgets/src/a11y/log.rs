//! The accessible node of a log view (the launch console): a `Role::Log` node whose children are
//! synthetic rows for the lines on screen.
//!
//! A console holds thousands of lines but draws only the visible window (a `uniform_list`), so
//! only those lines get nodes. Each row's id is its line's key, so scrolling keeps the rows that
//! stay on screen as the same nodes, and each row reports its position in the whole log ("line
//! 512 of 2,000"). The log is not a live region by default: a flood of game output would drown
//! the screen reader. Announce the events that matter (launch started, exited) through
//! [`super::Announcer`] instead.

use std::collections::HashMap;

use gpui::{accesskit, SharedString, StatefulInteractiveElement};

use crate::text::one_line;

/// The longest row text reported, in characters. Game output is untrusted and unbounded.
pub const MAX_ROW_CHARS: usize = 500;

/// Converts a prepaint rectangle to the device-pixel window coordinates AccessKit expects.
#[cfg(any(test, feature = "gallery"))]
pub(crate) fn rect_from_bounds(bounds: gpui::Bounds<gpui::Pixels>, scale: f32) -> accesskit::Rect {
    let scale = f64::from(scale);
    accesskit::Rect {
        x0: f64::from(bounds.origin.x.as_f32()) * scale,
        y0: f64::from(bounds.origin.y.as_f32()) * scale,
        x1: f64::from((bounds.origin.x + bounds.size.width).as_f32()) * scale,
        y1: f64::from((bounds.origin.y + bounds.size.height).as_f32()) * scale,
    }
}

/// One visible line of a log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogRow {
    /// The line's identity, stable while it exists (a ring's sequence number): its node's id.
    pub key: u64,
    /// Its 0-based position among the lines the log shows (after filtering).
    pub index: usize,
    pub text: SharedString,
}

/// The accessible description of a log view's visible window.
#[derive(Debug, Clone, PartialEq)]
pub struct LogA11y {
    pub label: SharedString,
    /// The visible rows, top to bottom.
    pub rows: Vec<LogRow>,
    /// Lines in the whole log, not just the visible ones.
    pub total: usize,
    pub live: Option<accesskit::Live>,
    /// Window bounds by stable row key, measured during the virtual list's prepaint.
    row_bounds: HashMap<u64, accesskit::Rect>,
}

impl LogA11y {
    pub fn new(label: impl Into<SharedString>, rows: Vec<LogRow>, total: usize) -> Self {
        Self {
            label: label.into(),
            rows,
            total,
            live: None,
            row_bounds: HashMap::new(),
        }
    }

    /// Gives visible rows their measured window bounds, exposing AT-SPI Component for flat review.
    #[must_use]
    pub fn with_row_bounds(
        mut self,
        bounds: impl IntoIterator<Item = (u64, accesskit::Rect)>,
    ) -> Self {
        self.row_bounds = bounds.into_iter().collect();
        self
    }

    /// Makes the log a live region, for a short log whose every line matters.
    #[must_use]
    pub fn live(mut self, live: accesskit::Live) -> Self {
        self.live = Some(live);
        self
    }

    /// The row nodes, by key.
    pub(crate) fn row_nodes(&self) -> Vec<(u64, accesskit::Node)> {
        let mut seen = std::collections::HashSet::new();
        self.rows
            .iter()
            // A line listed twice would give two nodes one id; the first wins.
            .filter(|row| seen.insert(row.key))
            .map(|row| {
                let mut node = accesskit::Node::new(accesskit::Role::Label);
                // A label's accessible name is its value (AccessKit, AT-SPI).
                node.set_value(one_line(&row.text, MAX_ROW_CHARS));
                let position = row.index.saturating_add(1);
                node.set_position_in_set(position);
                node.set_size_of_set(self.total.max(position));
                if let Some(bounds) = self.row_bounds.get(&row.key) {
                    node.set_bounds(*bounds);
                }
                (row.key, node)
            })
            .collect()
    }

    /// Writes the live setting to the log's node and adds its rows. The element's
    /// `a11y_synthetic_children` and the test recorder both call it.
    pub(crate) fn write(
        &self,
        parent: &mut accesskit::Node,
        mut push_child: impl FnMut(u64, accesskit::Node),
    ) {
        if let Some(live) = self.live {
            parent.set_live(live);
        }
        for (line, node) in self.row_nodes() {
            push_child(line, node);
        }
    }

    /// Makes `element` the log's node. gpui's `uniform_list` has no accessibility support, so
    /// pass the `div` with an id that wraps the list. It takes the element's one
    /// `a11y_synthetic_children` slot.
    pub fn apply<E: StatefulInteractiveElement>(self, element: E) -> E {
        let label = self.label.clone();
        Self::apply_deferred(element, label, move || self)
    }

    /// Like [`Self::apply`], but builds the rows with `rows` when the element's node is written,
    /// after its children (the list) are prepainted. A virtual list learns which lines are on
    /// screen during its own prepaint, so a log view reads its rows here, never from the frame
    /// before.
    pub fn apply_deferred<E: StatefulInteractiveElement>(
        element: E,
        label: impl Into<SharedString>,
        rows: impl FnOnce() -> Self + 'static,
    ) -> E {
        element
            .role(accesskit::Role::Log)
            .aria_label(label)
            .a11y_synthetic_children(move |builder| {
                let log = rows();
                let mut nodes = Vec::new();
                log.write(builder.parent_node(), |key, node| nodes.push((key, node)));
                for (key, node) in nodes {
                    let id = builder.synthetic_node_id(key);
                    builder.push_child(id, node);
                }
            })
    }
}

#[cfg(test)]
mod tests {
    use gpui::{accesskit, div, Element as _, InteractiveElement as _};

    use super::{LogA11y, LogRow, MAX_ROW_CHARS};

    fn rows(lines: std::ops::Range<u64>) -> Vec<LogRow> {
        lines
            .map(|line| LogRow {
                key: line + 1_000,
                index: line as usize,
                text: format!("line {line}").into(),
            })
            .collect()
    }

    #[test]
    fn the_log_node_is_named_and_has_the_log_role() {
        let element = LogA11y::new("Launch log", rows(0..3), 3).apply(div().id("console"));
        assert_eq!(element.a11y_role(), Some(accesskit::Role::Log));
        let mut node = accesskit::Node::new(accesskit::Role::Log);
        element.write_a11y_info(&mut node);
        assert_eq!(node.label(), Some("Launch log"));
    }

    #[test]
    fn each_visible_line_is_a_row_keyed_by_its_key() {
        let log = LogA11y::new("Launch log", rows(510..513), 2_000);
        let nodes = log.row_nodes();
        let keys: Vec<u64> = nodes.iter().map(|(key, _)| *key).collect();
        assert_eq!(keys, [1_510, 1_511, 1_512]);
        let (_, first) = &nodes[0];
        assert_eq!(first.role(), accesskit::Role::Label);
        assert_eq!(first.value(), Some("line 510"));
        assert_eq!(first.position_in_set(), Some(511));
        assert_eq!(first.size_of_set(), Some(2_000));
    }

    #[test]
    fn row_text_is_one_bounded_line() {
        let long = format!(
            "\u{1b}[31merror\u{1b}[0m\n{}",
            "x".repeat(MAX_ROW_CHARS * 2)
        );
        let log = LogA11y::new(
            "Launch log",
            vec![LogRow {
                key: 0,
                index: 0,
                text: long.into(),
            }],
            1,
        );
        let label = log.row_nodes()[0].1.value().unwrap_or_default().to_owned();
        assert!(!label.contains('\n') && !label.contains('\u{1b}'));
        assert!(label.chars().count() <= MAX_ROW_CHARS + 1);
    }

    #[test]
    fn a_repeated_key_gets_one_row_and_the_last_position_does_not_overflow() {
        let row = |key, index| LogRow {
            key,
            index,
            text: "x".into(),
        };
        let log = LogA11y::new(
            "Launch log",
            vec![row(3, 0), row(3, 1), row(9, usize::MAX)],
            4,
        );
        let nodes = log.row_nodes();
        let keys: Vec<u64> = nodes.iter().map(|(key, _)| *key).collect();
        assert_eq!(keys, [3, 9]);
        assert_eq!(nodes[1].1.position_in_set(), Some(usize::MAX));
    }

    #[test]
    fn a_log_is_not_live_unless_asked() {
        let log = LogA11y::new("Launch log", Vec::new(), 0);
        assert_eq!(log.live, None);
        assert_eq!(
            log.live(accesskit::Live::Polite).live,
            Some(accesskit::Live::Polite)
        );
    }
}

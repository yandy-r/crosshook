//! Collapsible unified diffs and virtual rows shared by history hosts.

use std::collections::BTreeSet;
use std::rc::Rc;

use crosshook_widgets::r#virtual::ItemContext;
use crosshook_widgets::text::visible;
use crosshook_widgets::theme::fonts::MONO_FAMILY;
use crosshook_widgets::theme::{ColorToken, Theme};
use gpui::{
    div, Div, ElementId, InteractiveElement as _, ParentElement as _, Stateful, Styled as _,
};

use super::row;
use crate::bridge::profile_history::{FieldChange, UnifiedDiff};

/// A compact mapping from virtual row to original line. Each cut stores the
/// first visible row after the hunk header and the total lines skipped there.
#[derive(Default)]
pub(super) struct VisibleHunks {
    collapsed: Rc<BTreeSet<usize>>,
    cuts: Rc<[(usize, usize)]>,
}

impl VisibleHunks {
    pub fn toggle(&mut self, diff: &UnifiedDiff, header: usize) {
        let collapsed = Rc::make_mut(&mut self.collapsed);
        if !collapsed.remove(&header) {
            collapsed.insert(header);
        }
        let mut skipped = 0;
        self.cuts = self
            .collapsed
            .iter()
            .map(|&start| {
                let next = diff.hunk_headers.partition_point(|&index| index <= start);
                let end = diff
                    .hunk_headers
                    .get(next)
                    .copied()
                    .unwrap_or(diff.lines.len());
                let visible = start + 1 - skipped;
                skipped += end - start - 1;
                (visible, skipped)
            })
            .collect::<Vec<_>>()
            .into();
    }

    pub fn count(&self, diff: &UnifiedDiff) -> usize {
        diff.lines.len() - self.cuts.last().map_or(0, |cut| cut.1)
    }

    pub fn indexer(&self) -> impl Fn(usize) -> usize + use<> {
        let cuts = self.cuts.clone();
        move |row| {
            let count = cuts.partition_point(|&(visible, _)| visible <= row);
            row + cuts.get(count.wrapping_sub(1)).map_or(0, |cut| cut.1)
        }
    }

    pub fn collapsed_snapshot(&self) -> Rc<BTreeSet<usize>> {
        self.collapsed.clone()
    }
}

pub(super) fn unified_row(
    text: &str,
    header: bool,
    collapsed: bool,
    item: ItemContext,
    count: usize,
    theme: &Theme,
) -> Stateful<Div> {
    let color = match text {
        _ if header || text.starts_with("--- ") || text.starts_with("+++ ") => {
            ColorToken::TextMuted
        }
        _ if text.starts_with('+') => ColorToken::Success,
        _ if text.starts_with('-') => ColorToken::Danger,
        _ => ColorToken::Text,
    };
    let line = visible(text, 2048);
    let label = if header {
        format!("{} {line}", if collapsed { "Expand" } else { "Collapse" })
    } else {
        line
    };
    row::list_item(
        ElementId::NamedInteger("config-history.unified-line".into(), item.index as u64),
        item,
        count,
        label.clone(),
    )
    .w_full()
    .truncate()
    .px(theme.spacing(6.))
    .font_family(MONO_FAMILY)
    .text_color(theme.color(color))
    .child(label)
}

pub(super) fn semantic_row(
    field: &FieldChange,
    item: ItemContext,
    count: usize,
    theme: &Theme,
) -> Stateful<Div> {
    let heading = format!("{} · {}", field.kind, visible(&field.path, 300));
    let before = format!(
        "Before {}",
        visible(field.before.as_deref().unwrap_or("—"), 2048)
    );
    let after = format!(
        "After {}",
        visible(field.after.as_deref().unwrap_or("—"), 2048)
    );
    row::list_item(
        ElementId::NamedInteger("config-history.field".into(), item.index as u64),
        item,
        count,
        format!("{heading}. {before}. {after}"),
    )
    .flex()
    .flex_col()
    .w_full()
    .min_w_0()
    .px(theme.spacing(6.))
    .debug_selector(|| "config-history.semantic-row".to_owned())
    .child(div().whitespace_normal().child(heading))
    .child(div().whitespace_normal().child(before))
    .child(div().whitespace_normal().child(after))
}

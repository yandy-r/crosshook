//! The cleanup history (Classic "Cleanup History"): the audit rows the
//! metadata database keeps, newest first. Read-only text.

use crosshook_view_model::settings::prefix_storage::{History, HistoryKind, HistoryRow};
use crosshook_widgets::theme::styles::{self, TextRole};
use crosshook_widgets::theme::Theme;
use gpui::{div, AnyElement, IntoElement as _, ParentElement as _, SharedString, Styled as _};

use super::{bytes, danger, muted};
use crate::format::{format_timestamp, FormatLocale};

pub(super) fn block(theme: &Theme, locale: &FormatLocale, history: &History) -> AnyElement {
    let mut block = div().flex().flex_col().gap(theme.spacing(4.0)).child(
        styles::text(theme, TextRole::Eyebrow)
            .apply(div())
            .child("CLEANUP HISTORY"),
    );
    block = match history {
        History::NotLoaded | History::Loading => block.child(muted(theme, "Loading history…")),
        History::Unavailable => block.child(muted(
            theme,
            "History unavailable: the metadata database is offline.",
        )),
        History::Failed(message) => block.child(danger(
            theme,
            format!("History could not be read: {message}"),
        )),
        History::Rows(rows) if rows.is_empty() => {
            block.child(muted(theme, "No cleanup history recorded yet."))
        }
        History::Rows(rows) => rows
            .iter()
            .fold(block, |block, row| block.child(line(theme, locale, row))),
    };
    block.into_any_element()
}

/// One row as text: date, result, what, and bytes or reason.
pub(super) fn describe(locale: &FormatLocale, row: &HistoryRow) -> String {
    let when = format_timestamp(Some(&row.created_at), locale);
    match row.kind {
        HistoryKind::Summary => format!("{when} · cleanup freed {}", bytes(row.bytes)),
        HistoryKind::Target(kind) => {
            let mut text = format!(
                "{when} · {} · {} · {}",
                row.result,
                kind.label(),
                row.display
            );
            if let Some(reason) = &row.reason {
                text.push_str(&format!(" ({reason})"));
            }
            text
        }
    }
}

fn line(theme: &Theme, locale: &FormatLocale, row: &HistoryRow) -> AnyElement {
    styles::text(theme, TextRole::Caption)
        .apply(div())
        .child(SharedString::from(describe(locale, row)))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use crosshook_view_model::settings::prefix_storage::CleanupKind;

    use super::*;

    #[test]
    fn rows_show_date_paths_and_bytes() {
        let locale = FormatLocale::parse("en-US");
        let summary = HistoryRow {
            created_at: "not-a-date".into(),
            kind: HistoryKind::Summary,
            display: String::new(),
            result: "deleted".into(),
            reason: None,
            bytes: 2048,
        };
        assert_eq!(
            describe(&locale, &summary),
            "not-a-date · cleanup freed 2.00 KiB"
        );
        let skipped = HistoryRow {
            kind: HistoryKind::Target(CleanupKind::OrphanPrefix),
            display: "~/p".into(),
            result: "skipped".into(),
            reason: Some("changed since scan".into()),
            ..summary
        };
        assert_eq!(
            describe(&locale, &skipped),
            "not-a-date · skipped · Orphan prefix · ~/p (changed since scan)"
        );
    }
}

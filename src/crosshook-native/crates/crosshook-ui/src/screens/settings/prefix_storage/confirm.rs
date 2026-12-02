//! The cleanup confirmation: a destructive confirm dialog (focus opens on
//! Cancel; Confirm arms after a short delay) whose detail text lists every
//! selected path with its kind and size, then the total. Nothing is deleted
//! until the user confirms explicitly.

use crosshook_view_model::settings::prefix_storage::CleanupConfirm;
use crosshook_widgets::overlay::ConfirmSpec;

use crate::format::format_bytes;

/// The Confirm button's label.
pub const CONFIRM_LABEL: &str = "Delete";

/// Longest path shown per line (characters); longer paths keep their end.
const PATH_CHARS: usize = 180;

/// The dialog for `confirm`.
pub fn spec(confirm: &CleanupConfirm) -> ConfirmSpec {
    let count = confirm.targets.len();
    let noun = if count == 1 { "item" } else { "items" };
    let mut body = format!(
        "This permanently deletes {count} {noun} ({}). This cannot be undone.",
        format_bytes(confirm.total_bytes as f64)
    );
    if !confirm.records_history {
        body.push_str(
            " The metadata database is unavailable, so this cleanup will not be recorded in the history.",
        );
    }
    ConfirmSpec::destructive(&format!("Delete {count} {noun}?"), &body, CONFIRM_LABEL)
        .details(&details(confirm))
}

/// Every target as `• path (kind, size)`, then the total.
pub fn details(confirm: &CleanupConfirm) -> String {
    let mut lines: Vec<String> = confirm
        .targets
        .iter()
        .map(|target| {
            format!(
                "• {} ({}, {})",
                shorten(&target.display),
                target.kind.label(),
                format_bytes(target.bytes as f64)
            )
        })
        .collect();
    lines.push(format!(
        "Total: {}",
        format_bytes(confirm.total_bytes as f64)
    ));
    lines.join("  ")
}

/// Keeps the last [`PATH_CHARS`] characters (the distinguishing end).
fn shorten(path: &str) -> String {
    let count = path.chars().count();
    if count <= PATH_CHARS {
        return path.to_owned();
    }
    let tail: String = path.chars().skip(count - (PATH_CHARS - 1)).collect();
    format!("…{tail}")
}

#[cfg(test)]
mod tests {
    use crosshook_view_model::settings::prefix_storage::{
        CleanupKind, CleanupTarget, MAX_CLEANUP_TARGETS,
    };

    use super::*;

    fn target(i: usize, len: usize) -> CleanupTarget {
        let display = format!("~/{}/{i:02}", "p".repeat(len));
        CleanupTarget {
            kind: CleanupKind::OrphanPrefix,
            prefix_path: display.clone(),
            target_path: display.clone(),
            display,
            bytes: 1024 * 1024,
        }
    }

    #[test]
    fn the_confirm_is_destructive_and_lists_every_path_and_the_total() {
        // The largest cleanup with the longest paths still fits in full.
        let targets: Vec<CleanupTarget> =
            (0..MAX_CLEANUP_TARGETS).map(|i| target(i, 400)).collect();
        let confirm = CleanupConfirm {
            total_bytes: targets.iter().map(|t| t.bytes).sum(),
            targets,
            records_history: false,
            seq: 1,
        };
        let spec = spec(&confirm);
        assert!(spec.destructive);
        assert_eq!(spec.confirm_label, CONFIRM_LABEL);
        let details = spec.details.expect("details");
        for i in 0..MAX_CLEANUP_TARGETS {
            assert!(
                details.contains(&format!("/{i:02} (Orphan prefix, 1.00 MiB)")),
                "{i}"
            );
        }
        assert!(details.ends_with("Total: 18.0 MiB"), "{details}");
        assert!(spec.body.contains("will not be recorded"));
    }
}

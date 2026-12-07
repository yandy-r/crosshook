//! Which bus changes held behind a "Keep my changes" write still need the
//! machine once that write lands.
//!
//! The profile writer persists and publishes under one lock, so the bus
//! delivers changes in write order, and the merge write's own event carries
//! its save id as the write origin. A change delivered before that echo was
//! written before the merge took the lock: the merge read it and the file the
//! view adopts already holds it. Replaying it would raise a conflict the user
//! already resolved. A change delivered after the echo landed after the merge
//! and is replayed, so a competing write still raises its conflict.

use super::events::{ExternalChange, ProfileChangeKind};
use super::state::{RevisionHash, SaveId};

/// Returns the changes from `deferred` (in bus order, held while
/// "Keep my changes" write `write` ran) that the machine must still see.
///
/// - `committed` is the revision the write left, or `None` when it did not
///   land (failed or refused): then nothing is covered and every change is
///   returned.
/// - With the write's own echo in `deferred`, the content changes before it
///   are covered; the echo (the machine recognises it by
///   id) and everything after it are returned.
/// - Without the echo, it is still on its way, so every change in `deferred`
///   came before it: its content changes are covered.
/// - A change whose revision equals `committed` holds the merged file and is
///   covered wherever it sits.
///
/// Never covered: a resync (it may stand for changes after the merge), a
/// broadcast without a profile name, a delete and a rename.
#[must_use]
pub fn uncovered_after_keep_mine(
    deferred: Vec<ExternalChange>,
    write: SaveId,
    committed: Option<&RevisionHash>,
) -> Vec<ExternalChange> {
    let Some(committed) = committed else {
        return deferred;
    };
    let echo_at = deferred
        .iter()
        .position(|change| change.origin_save_id == Some(write));
    deferred
        .into_iter()
        .enumerate()
        .filter(|(index, change)| {
            // Without the echo, it is still on its way: everything came before it.
            let before_merge = echo_at.is_none_or(|echo_at| *index < echo_at);
            let holds_merge =
                change.origin_save_id != Some(write) && change.revision.as_ref() == Some(committed);
            !((before_merge || holds_merge) && is_content_change(change))
        })
        .map(|(_, change)| change)
        .collect()
}

/// Whether `change` rewrote one named profile's contents: the kind of change
/// a merge reads. The machine itself ignores changes to other profiles.
fn is_content_change(change: &ExternalChange) -> bool {
    change.profile_name.is_some()
        && matches!(
            change.reason,
            ProfileChangeKind::Saved
                | ProfileChangeKind::PresetApplied
                | ProfileChangeKind::RolledBack
                | ProfileChangeKind::Imported
                | ProfileChangeKind::Migrated
        )
}

#[cfg(test)]
mod tests;

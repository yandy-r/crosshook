//! Saved resizable panes (`[ui.panes.<pane_id>] = { size, collapsed }`): read with the other
//! `[ui]` preferences in Phase A, written back by [`super::PrefsWriter`].
//!
//! The shell's inspector and console drawer are not panes here: they keep
//! `[ui].inspector_width` / `console_drawer_height` as the shell layout.
//!
//! Hosts save only committed changes (drag end, keyboard step), never every drag frame. Each
//! write updates only `size` and `collapsed` of an existing entry, so keys a later build added
//! to it are kept. A new pane is not added once [`UI_PANES_MAX`] entries are saved (warned,
//! without ids or values); the session keeps its in-memory size until exit.

use std::collections::BTreeMap;

use crosshook_core::settings::{clamp_pane_size, AppSettingsData, PanePrefs, UI_PANES_MAX};

/// A pane's saved size and collapsed state; the UI-owned mirror of the settings entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PaneState {
    /// Size along the split axis, in logical pixels.
    pub size: u32,
    /// Whether the pane is collapsed.
    pub collapsed: bool,
}

impl From<&PanePrefs> for PaneState {
    fn from(prefs: &PanePrefs) -> Self {
        Self {
            size: prefs.size,
            collapsed: prefs.collapsed,
        }
    }
}

/// The saved panes in `settings` (already validated and clamped when settings load).
pub(super) fn pane_prefs(settings: &AppSettingsData) -> BTreeMap<String, PaneState> {
    settings
        .ui
        .panes
        .iter()
        .map(|(id, prefs)| (id.clone(), PaneState::from(prefs)))
        .collect()
}

/// Merges `batch` into the saved panes: an existing entry gets the new `size` and `collapsed`
/// (its other keys stay), a new id is added only while fewer than [`UI_PANES_MAX`] are saved.
/// Returns how many new ids were refused.
pub(super) fn merge_batch(
    panes: &mut BTreeMap<String, PanePrefs>,
    batch: BTreeMap<String, PaneState>,
) -> usize {
    let mut refused = 0;
    for (id, state) in batch {
        let size = clamp_pane_size(state.size);
        if let Some(entry) = panes.get_mut(&id) {
            entry.size = size;
            entry.collapsed = state.collapsed;
        } else if panes.len() < UI_PANES_MAX {
            panes.insert(id, PanePrefs::new(size, state.collapsed));
        } else {
            refused += 1;
        }
    }
    if refused != 0 {
        tracing::warn!(
            refused,
            limit = UI_PANES_MAX,
            "saved pane limit reached; new pane sizes apply until exit but are not saved"
        );
    }
    refused
}

#[cfg(test)]
mod tests;

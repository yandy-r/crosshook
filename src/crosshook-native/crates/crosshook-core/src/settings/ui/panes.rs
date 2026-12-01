use std::collections::BTreeMap;
use std::fmt;

/// Minimum saved size of a resizable pane, in logical pixels.
pub const UI_PANE_SIZE_MIN: u32 = 1;
/// Maximum saved size of a resizable pane, in logical pixels.
pub const UI_PANE_SIZE_MAX: u32 = 16384;
/// Maximum byte length of a pane identifier (`[ui.panes.<id>]`).
pub const UI_PANE_ID_MAX_BYTES: usize = 64;
/// Maximum number of saved panes; a hand-edited file cannot grow the table unbounded.
pub const UI_PANES_MAX: usize = 64;

/// Clamp a saved pane size to its supported range.
pub fn clamp_pane_size(n: u32) -> u32 {
    n.clamp(UI_PANE_SIZE_MIN, UI_PANE_SIZE_MAX)
}

/// Whether `id` may name a saved pane: 1 to [`UI_PANE_ID_MAX_BYTES`] bytes of
/// `[a-z0-9_.-]`.
pub fn is_valid_pane_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= UI_PANE_ID_MAX_BYTES
        && id
            .bytes()
            .all(|byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'.' | b'-'))
}

/// Saved state of one resizable pane, persisted as
/// `[ui.panes.<pane_id>] = { size, collapsed }` in `settings.toml`.
///
/// `size` is the pane's primary-axis size in logical pixels; the widget
/// re-applies its own minimum and maximum when it restores the value.
///
/// Persistence & usability:
/// - **Storage**: user-editable preference (TOML settings), written only by
///   the native UI after a committed resize (drag end or keyboard step).
/// - **Migration**: none. A missing `[ui.panes]` table or pane entry means the
///   split's own default size. The shell inspector and console drawer keep
///   `[ui].inspector_width` / `[ui].console_drawer_height` and are not
///   migrated here. Older builds keep `[ui.panes]` verbatim through the `[ui]`
///   unknown-key passthrough (`UiSettings::extra`), nested tables included;
///   keys this build does not know inside an entry are kept in
///   [`PanePrefs::extra`] and written back, so a later build's additions
///   survive a save by this one.
/// - **Offline**: not applicable (local file only).
/// - **Degraded**: a failed write is logged and the session keeps its
///   in-memory sizes; an unreadable entry falls back to the split default.
/// - **Visibility**: hand-editable. On load, out-of-range sizes are clamped to
///   [`UI_PANE_SIZE_MIN`]..=[`UI_PANE_SIZE_MAX`], and invalid ids, malformed
///   entries and entries over [`UI_PANES_MAX`] are dropped, each with a
///   warning that names the key but never the value.
#[derive(Clone, PartialEq, serde::Serialize)]
pub struct PanePrefs {
    /// Pane size along the split axis, in logical pixels.
    pub size: u32,
    /// Whether the pane is collapsed.
    pub collapsed: bool,
    /// Unknown keys of this entry, preserved verbatim (written after `size`
    /// and `collapsed`).
    #[serde(flatten)]
    pub extra: toml::Table,
}

impl PanePrefs {
    /// An entry with no unknown keys.
    pub fn new(size: u32, collapsed: bool) -> Self {
        Self {
            size,
            collapsed,
            extra: toml::Table::new(),
        }
    }
}

/// Prints the unknown keys' count only: their values are untrusted text.
impl fmt::Debug for PanePrefs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PanePrefs")
            .field("size", &self.size)
            .field("collapsed", &self.collapsed)
            .field("extra", &self.extra.len())
            .finish()
    }
}

/// Clamp sizes, drop invalid ids and cap the entry count, returning whether anything changed.
pub(super) fn normalize_panes(panes: &mut BTreeMap<String, PanePrefs>) -> bool {
    let before = panes.len();
    panes.retain(|id, _| is_valid_pane_id(id));
    let mut changed = panes.len() != before;
    if panes.len() > UI_PANES_MAX {
        let dropped = panes.len() - UI_PANES_MAX;
        *panes = std::mem::take(panes)
            .into_iter()
            .take(UI_PANES_MAX)
            .collect();
        tracing::warn!(
            key = "panes",
            reason = "too_many_entries",
            dropped,
            "dropping [ui] panes over the limit"
        );
        changed = true;
    }
    for prefs in panes.values_mut() {
        let size = clamp_pane_size(prefs.size);
        changed |= size != prefs.size;
        prefs.size = size;
    }
    changed
}

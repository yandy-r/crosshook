use std::collections::BTreeMap;

use super::*;

fn state(size: u32, collapsed: bool) -> PaneState {
    PaneState { size, collapsed }
}

#[test]
fn merging_updates_size_and_collapsed_only_and_keeps_unknown_entry_keys() {
    let mut entry = PanePrefs::new(100, false);
    entry.extra.insert("future".into(), "kept".into());
    let mut panes = BTreeMap::from([("editor".to_owned(), entry)]);
    let refused = merge_batch(
        &mut panes,
        BTreeMap::from([
            ("editor".to_owned(), state(300, true)),
            ("log".to_owned(), state(u32::MAX, false)),
        ]),
    );
    assert_eq!(refused, 0);
    let editor = &panes["editor"];
    assert_eq!((editor.size, editor.collapsed), (300, true));
    assert_eq!(editor.extra.get("future"), Some(&"kept".into()));
    assert_eq!(
        panes["log"],
        PanePrefs::new(clamp_pane_size(u32::MAX), false)
    );
}

#[test]
fn a_full_pane_map_refuses_new_ids_but_updates_saved_ones() {
    let mut panes: BTreeMap<String, PanePrefs> = (0..UI_PANES_MAX)
        .map(|n| (format!("pane-{n:03}"), PanePrefs::new(100, false)))
        .collect();
    let before: Vec<String> = panes.keys().cloned().collect();
    let refused = merge_batch(
        &mut panes,
        BTreeMap::from([
            // Sorts first: a cap applied after inserting would evict `pane-063` instead.
            ("aaa-new".to_owned(), state(400, false)),
            ("pane-005".to_owned(), state(250, true)),
        ]),
    );
    assert_eq!(refused, 1);
    assert_eq!(panes.keys().cloned().collect::<Vec<_>>(), before);
    assert_eq!(panes["pane-005"], PanePrefs::new(250, true));
}

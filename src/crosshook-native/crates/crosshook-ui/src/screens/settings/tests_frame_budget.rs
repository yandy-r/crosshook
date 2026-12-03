//! Frame-budget gate for the prefix storage scan (YAN-905): applying a large
//! scan result, re-sorting it and selecting cleanup targets stays within the
//! 16 ms per-update test budget of `bridge::stall` (every reduce the effect
//! runner drives is timed, and this crate's tests panic above the budget).

use crosshook_view_model::settings::prefix_storage::SizeOrder;
use crosshook_view_model::settings::SettingsSection;
use gpui::TestAppContext;

use super::prefix_storage::{target_focus_id, SCAN_ID, SORT_ID};
use super::tests::{open, page, press};

/// Prefixes in the synthetic scan, well above a large library.
const PREFIXES: usize = 2_000;

#[gpui::test]
fn a_large_prefix_storage_scan_stays_within_the_frame_budget(cx: &mut TestAppContext) {
    let (view, cx, log) = open(cx, SettingsSection::StorageHealth);
    log.borrow_mut().extra_prefixes = PREFIXES;

    press(&view, cx, SCAN_ID);
    let screen = page(&view, cx);
    let rows = screen.read_with(cx, |s, _| {
        s.storage_model()
            .scan()
            .map(|scan| (scan.prefixes.len(), scan.targets.len()))
    });
    assert_eq!(rows, Some((PREFIXES + 2, PREFIXES + 2)));

    press(&view, cx, SORT_ID);
    press(&view, cx, SORT_ID);
    let order = screen.read_with(cx, |s, _| s.storage_model().size_order());
    assert_eq!(order, SizeOrder::LargestFirst, "two presses sort back");

    for index in 0..10 {
        press(&view, cx, target_focus_id(index));
    }
    let selected = screen.read_with(cx, |s, _| s.storage_model().selected_targets().len());
    assert_eq!(selected, 10);
}

//! The live table in a window narrower than [`table::MIN_TABLE_WIDTH`] (YAN-3244): it scrolls
//! sideways, and focus on a header off to the right scrolls the table to show it.

use crosshook_widgets::focus::FocusId;

use super::*;

/// The g7 display pass's window: narrower than the table.
const NARROW: (f32, f32) = (960., 1600.);

fn side_offset(o: &Opened, cx: &mut TestAppContext) -> (f32, f32) {
    o.harness.read_with(cx, |h, cx| {
        let handle = h.screen.read(cx).live_table().side_scroll().clone();
        (
            f32::from(handle.offset().x),
            f32::from(handle.max_offset().x),
        )
    })
}

#[gpui::test]
fn focus_on_an_off_screen_header_scrolls_the_narrow_table_to_it(cx: &mut TestAppContext) {
    let o = open_at(cx, startup(vec![report("a", Status::Broken, 1)]), NARROW);
    let (offset, max) = side_offset(&o, cx);
    assert_eq!(offset, 0.0);
    assert!(max > 0.0, "the table is wider than a 960 px window");
    let offline = FocusId::from(format!(
        "{TABLE_ID}.sort.{}",
        table::column_of(SortField::OfflineScore)
    ));
    let harness = o.harness.clone();
    cx.update_window(o.sim.window(), move |_, window, cx| {
        harness.update(cx, |h, cx| {
            assert!(h.focus.focus(&offline, window, cx));
        });
    })
    .unwrap();
    o.sim.render(cx);
    assert!(side_offset(&o, cx).0 < 0.0, "the table scrolled to Offline");
    let side = o.sim.drawn(cx, "health.table.side").expect("table drawn");
    let header = o
        .sim
        .drawn(cx, "health.table.sort.8")
        .expect("header drawn");
    assert!(
        header.left() >= side.left() && header.right() <= side.right(),
        "Offline {header:?} is inside the table box {side:?}"
    );
}

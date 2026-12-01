//! The form gallery snapshot: where every primitive's focus stops land, and how big they are,
//! under the default theme and in controller mode (larger touch targets, full-height select
//! list). A layout regression shows up as a diff in `tests/snapshots/form_gallery.txt`.

use std::fmt::Write as _;

use gpui::{Entity, TestAppContext, VisualTestContext};

use super::{keys, open, redraw};
use crate::form::gallery::FormGallery;
use crate::theme::{Theme, ThemeOptions};

const SNAPSHOT: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/snapshots/form_gallery.txt"
);

fn dump(title: &str, view: &Entity<FormGallery>, cx: &mut VisualTestContext, out: &mut String) {
    writeln!(out, "# {title}").unwrap();
    view.read_with(cx, |v, _| {
        for item in v.focus.registry().frame().items.iter() {
            let r = item.rect;
            writeln!(
                out,
                "{:<16} {:?} {:>6.1} {:>6.1} {:>6.1}x{:<6.1}",
                item.id.as_str(),
                item.a11y.role,
                r.x,
                r.y,
                r.width,
                r.height
            )
            .unwrap();
        }
    });
    if let Some(list) = cx.debug_bounds("select-list:method") {
        writeln!(out, "select-list:method {:.1}", f32::from(list.size.height)).unwrap();
    }
}

#[gpui::test]
fn gallery_snapshot_matches(cx: &mut TestAppContext) {
    let (view, cx) = open(cx, FormGallery::new);
    let mut out = String::new();
    dump("default", &view, cx, &mut out);
    cx.update(|_, cx| {
        let options = ThemeOptions {
            controller_mode: true,
            ..ThemeOptions::default()
        };
        Theme::set_global(Theme::new(options), cx);
    });
    redraw(&view, cx);
    dump("controller-mode", &view, cx, &mut out);
    keys(cx, "tab tab enter");
    dump("controller-mode, select open", &view, cx, &mut out);

    if std::env::var_os("UPDATE_FORM_SNAPSHOTS").is_some() {
        std::fs::write(SNAPSHOT, &out).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(SNAPSHOT)
        .expect("missing snapshot; run with UPDATE_FORM_SNAPSHOTS=1 and review it");
    assert!(
        expected == out,
        "form gallery snapshot changed; review the diff and rerun with UPDATE_FORM_SNAPSHOTS=1\n{out}"
    );
}

//! The split snapshot: where the panes and the handle land, the handle's focus stop and its line
//! colour, under the default theme, high contrast and controller mode, for a horizontal split
//! sizing its first pane and a vertical one sizing its second. A layout or token regression
//! shows up as a diff in `tests/snapshots/split_gallery.txt` (regenerate with
//! `UPDATE_SPLIT_SNAPSHOTS=1`).

use std::fmt::Write as _;

use gpui::{Entity, Rgba, TestAppContext, VisualTestContext};

use super::{open, rect, Harness, LIMITS};
use crate::split::view::line_color;
use crate::split::{Axis, SizedPane, SplitModel};
use crate::theme::{Contrast, Theme, ThemeOptions};

const SNAPSHOT: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/snapshots/split_gallery.txt"
);

fn hex(color: Rgba) -> String {
    let byte = |c: f32| (c * 255.0).round() as u8;
    format!(
        "#{:02x}{:02x}{:02x}{:02x}",
        byte(color.r),
        byte(color.g),
        byte(color.b),
        byte(color.a)
    )
}

fn dump(title: &str, view: &Entity<Harness>, cx: &mut VisualTestContext, out: &mut String) {
    writeln!(out, "# {title}").unwrap();
    for selector in ["split-first:demo", "split-handle:demo", "split-second:demo"] {
        match rect(cx, selector) {
            Some([x, y, w, h]) => {
                writeln!(out, "{selector:<18} {x:>6.1} {y:>6.1} {w:>6.1}x{h:<6.1}").unwrap();
            }
            None => writeln!(out, "{selector:<18} not drawn").unwrap(),
        }
    }
    view.read_with(cx, |h, _| {
        for item in h.focus.registry().frame().items.iter() {
            let r = item.rect;
            writeln!(
                out,
                "{:<18} {:?} {:>6.1} {:>6.1} {:>6.1}x{:<6.1}",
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
    let (rest, active) = cx.update(|_, cx| {
        let theme = Theme::global(cx);
        (
            Rgba::from(line_color(theme, false)),
            Rgba::from(line_color(theme, true)),
        )
    });
    writeln!(out, "line {} dragging {}", hex(rest), hex(active)).unwrap();
}

fn set_theme(view: &Entity<Harness>, cx: &mut VisualTestContext, options: ThemeOptions) {
    cx.update(|_, cx| Theme::set_global(Theme::new(options), cx));
    view.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    // The second frame draws the focus registry the first one filled.
    view.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
}

fn themes(axis: &str, view: &Entity<Harness>, cx: &mut VisualTestContext, out: &mut String) {
    let variants = [
        ("default", ThemeOptions::default()),
        (
            "high contrast",
            ThemeOptions {
                contrast: Contrast::High,
                ..ThemeOptions::default()
            },
        ),
        (
            "controller mode",
            ThemeOptions {
                controller_mode: true,
                ..ThemeOptions::default()
            },
        ),
    ];
    for (name, options) in variants {
        set_theme(view, cx, options);
        dump(&format!("{axis}, {name}"), view, cx, out);
    }
}

#[gpui::test]
fn split_snapshot_matches(cx: &mut TestAppContext) {
    let (view, cx) = open(
        cx,
        Axis::Horizontal,
        SizedPane::First,
        SplitModel::new(LIMITS),
    );
    let mut out = String::new();
    themes("horizontal, first sized", &view, cx, &mut out);
    view.update(cx, |h, _| {
        h.axis = Axis::Vertical;
        h.sized = SizedPane::Second;
    });
    themes("vertical, second sized", &view, cx, &mut out);

    if std::env::var_os("UPDATE_SPLIT_SNAPSHOTS").is_some() {
        std::fs::write(SNAPSHOT, &out).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(SNAPSHOT)
        .expect("missing snapshot; run with UPDATE_SPLIT_SNAPSHOTS=1 and review it");
    assert!(
        expected == out,
        "split snapshot changed; review the diff and rerun with UPDATE_SPLIT_SNAPSHOTS=1\n{out}"
    );
}

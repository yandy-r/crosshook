//! The field's snapshot: where the focus stops land and how big they are, the field's accessible
//! role and the input box colours, under the default theme, high contrast and controller mode. A
//! layout or theme regression shows up as a diff in `tests/snapshots/multiline_field.txt`.

use std::fmt::Write as _;

use gpui::{Entity, TestAppContext, VisualTestContext};

use super::{keys, open, Setup, View};
use crate::a11y::snapshot;
use crate::theme::styles;
use crate::theme::{Contrast, Theme, ThemeOptions};

const SNAPSHOT: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/snapshots/multiline_field.txt"
);

fn dump(title: &str, view: &Entity<View>, cx: &mut VisualTestContext, out: &mut String) {
    writeln!(out, "# {title}").unwrap();
    view.read_with(cx, |v, _| {
        for item in v.focus.registry().frame().items.iter() {
            let r = item.rect;
            writeln!(
                out,
                "{:<8} {:?} {:>6.1} {:>6.1} {:>6.1}x{:<6.1}",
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
    let (update, keys) = cx.update(|_, cx| snapshot::tree(cx));
    if let Some((_, id)) = keys.iter().find(|(key, _)| key == "notes") {
        let role = update
            .nodes
            .iter()
            .find(|(node_id, _)| node_id == id)
            .map(|(_, node)| node.role());
        writeln!(out, "a11y notes {role:?}").unwrap();
    }
    let style = cx.update(|_, cx| styles::input(&crate::form::theme(cx)));
    writeln!(
        out,
        "input border {} focused {} invalid {} text {}",
        hex(style.border),
        hex(style.border_focused),
        hex(style.border_invalid),
        hex(style.foreground)
    )
    .unwrap();
    for selector in [
        "field-help:notes",
        "field-error:notes",
        "multiline-count:notes",
    ] {
        if let Some(bounds) = cx.debug_bounds(selector) {
            writeln!(
                out,
                "{selector} {:.1} {:.1}",
                f32::from(bounds.origin.y),
                f32::from(bounds.size.height)
            )
            .unwrap();
        }
    }
}

/// A colour as `#rrggbbaa`.
fn hex(color: gpui::Hsla) -> String {
    let rgba = gpui::Rgba::from(color);
    let byte = |v: f32| (v * 255.0).round() as u8;
    format!(
        "#{:02x}{:02x}{:02x}{:02x}",
        byte(rgba.r),
        byte(rgba.g),
        byte(rgba.b),
        byte(rgba.a)
    )
}

fn retheme(options: ThemeOptions, view: &Entity<View>, cx: &mut VisualTestContext) {
    cx.update(|_, cx| Theme::set_global(Theme::new(options), cx));
    view.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
}

#[gpui::test]
fn field_snapshot_matches(cx: &mut TestAppContext) {
    let setup = Setup {
        max_length: Some(200),
        ..Setup::default()
    };
    let (view, cx) = open(cx, "One\nTwo", setup);
    let mut out = String::new();
    dump("default", &view, cx, &mut out);
    keys(cx, "tab tab");
    dump("default, focused", &view, cx, &mut out);
    view.update(cx, |v, cx| {
        v.setup.error = Some("Required");
        cx.notify();
    });
    cx.run_until_parked();
    dump("default, error", &view, cx, &mut out);
    retheme(
        ThemeOptions {
            contrast: Contrast::High,
            ..ThemeOptions::default()
        },
        &view,
        cx,
    );
    dump("high-contrast, error", &view, cx, &mut out);
    retheme(
        ThemeOptions {
            controller_mode: true,
            ..ThemeOptions::default()
        },
        &view,
        cx,
    );
    dump("controller-mode, error", &view, cx, &mut out);

    if std::env::var_os("UPDATE_MULTILINE_SNAPSHOTS").is_some() {
        std::fs::write(SNAPSHOT, &out).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(SNAPSHOT)
        .expect("missing snapshot; run with UPDATE_MULTILINE_SNAPSHOTS=1 and review it");
    assert!(
        expected == out,
        "multiline field snapshot changed; review the diff and rerun with \
         UPDATE_MULTILINE_SNAPSHOTS=1\n{out}"
    );
}

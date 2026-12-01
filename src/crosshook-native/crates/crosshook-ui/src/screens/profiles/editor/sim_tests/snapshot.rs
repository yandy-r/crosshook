//! The committed text/style snapshot of the tinted section tabs at the Deck
//! (1280x800) and desk (1440x900) sizes, without art, with automatic art and
//! with a custom file. It records what the view-model computed, what was
//! painted and the pre-blur texture behind it; pixels are not compared here.

use std::fmt::Write as _;

use crosshook_view_model::profile::backdrop::{
    contrast_ratio, Rgb, MIN_BODY_RATIO, MIN_LARGE_RATIO,
};
use crosshook_view_model::profile::editor::EditorSection;
use crosshook_widgets::theme::Theme;
use gpui::{px, size, AppContext as _, TestAppContext};
use gpui_kit::test::TestQueryExt;

use super::super::art::quantized_backdrop_width;
use super::support::{harness, profile, Harness, Script, APP_ID};

const SIZES: [(f32, f32, &str); 2] = [(1280.0, 800.0, "deck"), (1440.0, 900.0, "desk")];
const SNAPSHOT: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/snapshots/profile_subtabs.txt"
);

fn hex(r: u8, g: u8, b: u8) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// The tab labels with the selected one marked, from the painted a11y nodes.
fn tabs_line(h: &Harness, cx: &mut TestAppContext) -> String {
    let tabs = cx
        .update_window(h.window, |_, window, _| {
            window.find_all_by_role(gpui::Role::Tab)
        })
        .expect("window");
    tabs.iter()
        .map(|tab| {
            let mark = if tab.selected() == Some(true) {
                "[selected]"
            } else {
                ""
            };
            format!("{}{mark}", tab.label().expect("tab label"))
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The style probe of the tinted tabs, or `backdrop none` without art.
fn backdrop_line(h: &Harness, cx: &mut TestAppContext) -> String {
    let (style, texture) = h.view.read_with(cx, |view, cx| {
        (
            view.backdrop_style(Theme::global(cx)),
            view.backdrop_image().map(|image| image.size(0)),
        )
    });
    let Some(style) = style else {
        assert!(h.drawn(cx, "profile-editor.backdrop").is_none());
        assert!(h.drawn(cx, "profile-editor.backdrop-image").is_none());
        return "backdrop none".to_owned();
    };
    let frame = h
        .drawn(cx, "profile-editor.backdrop")
        .expect("backdrop drawn");
    let image = h
        .drawn(cx, "profile-editor.backdrop-image")
        .expect("pre-blur drawn");
    assert!(h.drawn(cx, "profile-editor.backdrop-scrim").is_some());
    assert_eq!(
        (frame.size.width, frame.origin),
        (image.size.width, image.origin)
    );
    for contrast in [style.row, style.active] {
        assert!(
            contrast.body_ratio >= MIN_BODY_RATIO && contrast.large_ratio >= MIN_LARGE_RATIO,
            "{contrast:?}"
        );
    }
    let accent = Rgb::new(style.accent.r, style.accent.g, style.accent.b);
    assert!(contrast_ratio(accent, style.active.composite) >= MIN_LARGE_RATIO);
    let texture = texture.expect("backdrop texture");
    let row = style.row;
    format!(
        "backdrop drawn width={} texture={}x{} scrim={} alpha={:.2} composite={} body={:.2} large={:.2} active_bg={} accent={}",
        f32::from(frame.size.width).round(),
        texture.width.0,
        texture.height.0,
        hex(row.scrim.r, row.scrim.g, row.scrim.b),
        row.alpha,
        hex(row.composite.r, row.composite.g, row.composite.b),
        row.body_ratio,
        row.large_ratio,
        hex(style.active.composite.r, style.active.composite.g, style.active.composite.b),
        hex(style.accent.r, style.accent.g, style.accent.b),
    )
}

fn theme_line(cx: &mut TestAppContext) -> String {
    cx.update(|cx| {
        let options = Theme::global(cx).options();
        format!(
            "# contrast={:?} reduced_motion={} controller_mode={} density={:?} ui_scale={:.2} window_scale=1.00\n",
            options.contrast,
            options.reduced_motion,
            options.controller_mode,
            options.density,
            options.ui_scale
        )
    })
}

#[gpui::test]
fn sub_tab_snapshot_matches_at_deck_and_desk_sizes(cx: &mut TestAppContext) {
    let mut text = String::from(
        "# profile editor sub-tabs: text/style snapshot from the headless simulator (not pixels)\n\
         # bounds are whole window pixels; text-metric-dependent bounds are not recorded\n",
    );
    let mut header = false;
    for (art, profile) in [
        ("none", profile("", "")),
        ("auto", profile(APP_ID, "")),
        ("custom", profile(APP_ID, "/art/cover.png")),
    ] {
        for (width, height, size_name) in SIZES {
            let h = harness(cx, Script::new(profile.clone()));
            cx.simulate_window_scale_factor_change(h.window, 1.0);
            cx.simulate_window_resize(h.window, size(px(width), px(height)));
            if !header {
                text.push_str(&theme_line(cx));
                header = true;
            }
            h.open(cx);
            let wanted = quantized_backdrop_width(width * h.scale(cx));
            h.settle(cx, |cx| {
                h.read(cx, |view| {
                    view.backdrop_image().map_or(art == "none", |image| {
                        image.size(0).width.0 as f32 == wanted
                    })
                })
            });
            for &section in EditorSection::ALL {
                h.select(cx, section);
                writeln!(
                    text,
                    "## art={art} {width}x{height} {size_name} selected={}",
                    section.label()
                )
                .unwrap();
                if section == EditorSection::Identity {
                    writeln!(text, "{}", backdrop_line(&h, cx)).unwrap();
                }
                writeln!(text, "tabs {}", tabs_line(&h, cx)).unwrap();
            }
        }
    }
    if std::env::var_os("UPDATE_PROFILE_SNAPSHOTS").is_some() {
        #[allow(clippy::disallowed_methods)] // test driver writes the approved snapshot
        std::fs::write(SNAPSHOT, &text).expect("write snapshot"); // allow: ui-layering snapshot test fixture
    }
    #[allow(clippy::disallowed_methods)] // test driver reads the approved snapshot
    let approved =
        std::fs::read_to_string(SNAPSHOT) // allow: ui-layering snapshot test fixture
            .expect("missing snapshot; run with UPDATE_PROFILE_SNAPSHOTS=1 and review it");
    assert_eq!(
        text, approved,
        "sub-tab snapshot changed; review and rerun with UPDATE_PROFILE_SNAPSHOTS=1"
    );
}

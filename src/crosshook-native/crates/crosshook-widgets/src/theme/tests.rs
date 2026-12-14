use std::fmt::Write as _;
use std::time::Duration;

use gpui::{px, size, Rgba};

use super::styles::{self, ButtonSize, ButtonVariant, SurfaceKind, TextRole, Tone};
use super::tokens::BLOCKS;
use super::value::{mix_srgb, rgba8, Block, Condition};
use super::*;

const SNAPSHOT: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/snapshots/theme_gallery.txt"
);

fn hex(c: Rgba) -> String {
    let b = |v: f32| (v * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}{:02x}", b(c.r), b(c.g), b(c.b), b(c.a))
}

fn tokens(high_contrast: bool, controller_mode: bool, viewport: Option<(f32, f32)>) -> TokenValues {
    TokenValues::resolve(&Conditions {
        high_contrast,
        controller_mode,
        viewport,
    })
}

#[test]
fn default_and_high_contrast_values_match_variables_css() {
    let base = tokens(false, false, None);
    assert_eq!(hex(base.color(ColorToken::Bg)), "#181a24ff");
    assert_eq!(hex(base.color(ColorToken::AccentStrong)), "#6ba3d9ff");
    assert_eq!(hex(base.color(ColorToken::Border)), "#e0e0e01f");
    let hc = tokens(true, false, None);
    assert_eq!(hex(hc.color(ColorToken::Bg)), "#0b0c12ff");
    assert_eq!(hex(hc.color(ColorToken::AccentStrong)), "#f97316ff");
    // Tokens high contrast does not override keep their default.
    assert_eq!(
        hc.color(ColorToken::DiffAdd),
        base.color(ColorToken::DiffAdd)
    );
}

#[test]
fn var_references_follow_the_overridden_token() {
    let base = tokens(false, false, None);
    assert_eq!(
        base.color(ColorToken::Info),
        base.color(ColorToken::DiffMeta)
    );
    assert_eq!(
        base.color(ColorToken::NotConfiguredText),
        base.color(ColorToken::TextSubtle)
    );
    // color-mix reads the high-contrast border, as the browser does.
    let hc = tokens(true, false, None);
    let expected = mix_srgb(
        hc.color(ColorToken::Success),
        0.35,
        hc.color(ColorToken::BorderStrong),
    );
    assert_eq!(hc.color(ColorToken::PipelineConnectorSuccess), expected);
    assert_eq!(
        base.length(LengthToken::LibraryGridGap),
        base.length(LengthToken::GridGap)
    );
}

#[test]
fn color_mix_premultiplies_alpha() {
    let opaque = rgba8(255, 0, 0, 1.0);
    let clear = rgba8(0, 0, 255, 0.0);
    let mixed = mix_srgb(opaque, 0.5, clear);
    assert_eq!(hex(mixed), "#ff000080");
}

#[test]
fn cascade_uses_specificity_before_source_order() {
    let touch = |hc, cm, viewport| tokens(hc, cm, viewport).length(LengthToken::TouchTargetMin);
    let short = Some((1600.0, 700.0));
    assert_eq!(touch(false, false, None), 48.0);
    assert_eq!(touch(false, false, short), 44.0);
    // `:root[data-…controller-mode]` (0,2,0) beats `@media (max-height) :root` (0,1,0).
    assert_eq!(touch(false, true, None), 56.0);
    // …and the controller-mode max-height block (0,2,0, later) beats both.
    assert_eq!(touch(false, true, short), 50.0);
}

#[test]
fn breakpoints_follow_the_viewport() {
    let padding = |viewport| tokens(false, false, viewport).length(LengthToken::PagePadding);
    assert_eq!(padding(None), 32.0);
    assert_eq!(padding(Some((1360.0, 900.0))), 20.0);
    assert_eq!(padding(Some((900.0, 900.0))), 16.0);
    assert_eq!(padding(Some((800.0, 700.0))), 14.0);
}

const UNCONDITIONAL: Condition = Condition {
    high_contrast: false,
    controller_mode: false,
    max_width: None,
    max_height: None,
};

/// Sorted token indices, failing on a token declared twice in block `index`.
fn unique(tokens: impl Iterator<Item = usize>, what: &str, index: usize) -> Vec<usize> {
    let mut seen: Vec<usize> = tokens.collect();
    seen.sort_unstable();
    let declared = seen.len();
    seen.dedup();
    assert_eq!(
        seen.len(),
        declared,
        "block {index} declares a {what} token twice"
    );
    seen
}

/// The token indices `block` declares, by kind.
fn declared(block: &Block, index: usize) -> [Vec<usize>; 4] {
    [
        unique(
            block.colors.iter().map(|&(t, _)| t as usize),
            "colour",
            index,
        ),
        unique(
            block.lengths.iter().map(|&(t, _)| t as usize),
            "length",
            index,
        ),
        unique(
            block.durations.iter().map(|&(t, _)| t as usize),
            "duration",
            index,
        ),
        unique(
            block.shadows.iter().map(|&(t, _)| t as usize),
            "shadow",
            index,
        ),
    ]
}

/// `tokens.rs` is hand-maintained: its first block is the unconditional `:root` defaults and
/// declares every token once, and every later block is conditional and overrides something.
#[test]
fn blocks_are_well_formed() {
    let (root, overrides) = BLOCKS.split_first().expect("BLOCKS has a :root block");
    assert_eq!(root.when, UNCONDITIONAL, "the first block must be :root");
    let all = [
        ColorToken::ALL.len(),
        LengthToken::ALL.len(),
        DurationToken::ALL.len(),
        ShadowToken::ALL.len(),
    ];
    for (kind, (declared, count)) in declared(root, 0).iter().zip(all).enumerate() {
        assert_eq!(
            *declared,
            (0..count).collect::<Vec<_>>(),
            ":root misses tokens of kind {kind}"
        );
    }
    for (i, block) in overrides.iter().enumerate() {
        assert_ne!(block.when, UNCONDITIONAL, "block {} repeats :root", i + 1);
        assert!(
            declared(block, i + 1).iter().any(|d| !d.is_empty()),
            "block {} overrides nothing",
            i + 1
        );
    }
}

/// No window, plus every width × height pair taken from the blocks' breakpoints (each limit and
/// one pixel past it, and a large size), so every reachable combination of blocks is resolved.
fn breakpoint_viewports() -> Vec<Option<(f32, f32)>> {
    let sizes = |limit: fn(&Block) -> Option<u32>| {
        let mut sizes: Vec<u32> = BLOCKS
            .iter()
            .filter_map(limit)
            .flat_map(|l| [l, l + 1])
            .chain([4096])
            .collect();
        sizes.sort_unstable();
        sizes.dedup();
        sizes
    };
    let (widths, heights) = (sizes(|b| b.when.max_width), sizes(|b| b.when.max_height));
    let mut viewports = vec![None];
    for &w in &widths {
        for &h in &heights {
            viewports.push(Some((w as f32, h as f32)));
        }
    }
    viewports
}

/// Resolution debug-asserts on a `Var` cycle or a token without a `:root` value, so this fails
/// on either under any combination of blocks.
#[test]
fn every_token_resolves_under_every_condition() {
    for hc in [false, true] {
        for cm in [false, true] {
            for viewport in breakpoint_viewports() {
                let t = tokens(hc, cm, viewport);
                for token in ColorToken::ALL {
                    let c = t.color(token);
                    assert!(
                        [c.r, c.g, c.b, c.a].iter().all(|v| (0.0..=1.0).contains(v)),
                        "{token:?}"
                    );
                }
                for token in LengthToken::ALL {
                    assert!(t.length(token).is_finite(), "{token:?}");
                }
            }
        }
    }
}

#[test]
fn modifiers_scale_spacing_and_motion() {
    let base = Theme::default();
    let compact = Theme::new(ThemeOptions {
        density: Density::Compact,
        ..ThemeOptions::default()
    });
    assert_eq!(compact.length(LengthToken::PanelPadding), px(20.0 * 0.85));
    // Density never shrinks touch targets.
    assert_eq!(
        compact.length(LengthToken::TouchTargetMin),
        base.length(LengthToken::TouchTargetMin)
    );
    let scaled = Theme::new(ThemeOptions {
        ui_scale: 1.5,
        ..ThemeOptions::default()
    });
    assert_eq!(scaled.length(LengthToken::RadiusLg), px(30.0));
    assert_eq!(scaled.text_size(TextSize::Lg), px(24.0));
    let reduced = Theme::new(ThemeOptions {
        reduced_motion: true,
        ..ThemeOptions::default()
    });
    assert_eq!(
        reduced.duration(DurationToken::TransitionStandard),
        Duration::ZERO
    );
    assert_eq!(
        base.duration(DurationToken::TransitionStandard),
        Duration::from_millis(220)
    );
    for bad in [f32::NAN, 0.0, -1.0, f32::INFINITY] {
        let theme = Theme::new(ThemeOptions {
            ui_scale: bad,
            ..ThemeOptions::default()
        });
        assert_eq!(theme.scaled(10.0), px(10.0), "ui_scale {bad}");
    }
}

#[test]
fn controller_mode_widens_the_focus_ring() {
    let controller = Theme::new(ThemeOptions {
        controller_mode: true,
        ..ThemeOptions::default()
    });
    assert!(controller.focus_ring_width() > Theme::default().focus_ring_width());
}

#[test]
fn with_viewport_re_resolves_breakpoints() {
    let theme = Theme::default().with_viewport(size(px(800.0), px(700.0)));
    assert_eq!(theme.length(LengthToken::PagePadding), px(14.0));
}

/// One bit per viewport block: two viewports on the same side of every breakpoint share a
/// signature, and no window (before the first draw) matches a window past every breakpoint.
#[test]
fn breakpoint_signature_changes_only_at_a_breakpoint() {
    let sig = breakpoint_signature;
    assert_eq!(sig(None), sig(Some((2560.0, 1440.0))));
    assert_eq!(sig(Some((1360.0, 900.0))), sig(Some((901.0, 900.0))));
    // Classic's `max-*` blocks are inclusive.
    assert_ne!(sig(Some((1360.0, 900.0))), sig(Some((1361.0, 900.0))));
    assert_ne!(sig(Some((900.0, 900.0))), sig(Some((901.0, 900.0))));
    assert_ne!(sig(Some((900.0, 820.0))), sig(Some((900.0, 821.0))));
    // The same width, one block apart, resolves differently.
    let padding = |viewport| tokens(false, false, Some(viewport)).length(LengthToken::PagePadding);
    assert_eq!(padding((900.0, 900.0)), 16.0);
    assert_eq!(padding((900.0, 820.0)), 14.0);
}

/// Option changes keep the breakpoint window: the shell rebuilds the theme with `with_options`
/// when a setting changes, between renders.
#[test]
fn with_options_keeps_the_viewport() {
    let theme = Theme::default()
        .with_viewport(size(px(800.0), px(700.0)))
        .with_options(ThemeOptions {
            contrast: Contrast::High,
            ..ThemeOptions::default()
        });
    assert_eq!(theme.length(LengthToken::PagePadding), px(14.0));
    assert_eq!(theme.options().contrast, Contrast::High);
    assert_eq!(
        theme.rgba(ColorToken::Bg),
        tokens(true, false, Some((800.0, 700.0))).color(ColorToken::Bg)
    );
}

#[test]
fn only_containers_get_shadows() {
    let theme = Theme::default();
    for kind in SurfaceKind::ALL {
        let has = styles::surface(&theme, kind).shadow.is_some();
        let expected = matches!(
            kind,
            SurfaceKind::Card | SurfaceKind::Elevated | SurfaceKind::Modal
        );
        assert_eq!(has, expected, "{kind:?}");
    }
}

#[test]
fn primary_button_text_is_readable() {
    for contrast in [Contrast::Standard, Contrast::High] {
        let theme = Theme::new(ThemeOptions {
            contrast,
            ..ThemeOptions::default()
        });
        let b = styles::button(&theme, ButtonVariant::Primary, ButtonSize::Regular);
        assert_eq!(b.background, theme.color(ColorToken::AccentFill));
        assert_eq!(b.background_hover, theme.color(ColorToken::AccentFillDeep));
        assert_eq!(b.foreground, theme.color(ColorToken::OnAccentFill));
        assert_eq!(b.foreground_hover, b.foreground);

        // These two fills are also the stops of Classic's active navigation gradient.
        for (state, fill) in [("rest", b.background), ("hover", b.background_hover)] {
            let ratio = styles::contrast_ratio(b.foreground, fill);
            assert!(ratio >= 4.5, "{contrast:?} primary {state}: {ratio:.2}:1");
        }
    }
}

#[test]
fn strong_accent_text_is_readable() {
    for contrast in [Contrast::Standard, Contrast::High] {
        let theme = Theme::new(ThemeOptions {
            contrast,
            ..ThemeOptions::default()
        });
        let text = theme.color(ColorToken::AccentStrong);
        for background in [ColorToken::Bg, ColorToken::BgElevated, ColorToken::Surface] {
            let ratio = styles::contrast_ratio(text, theme.color(background));
            assert!(
                ratio >= 4.5,
                "{contrast:?} accent on {background:?}: {ratio:.2}:1"
            );
        }
    }
}

/// Every token and style output for one variant, one value per line.
fn dump(name: &str, theme: &Theme, out: &mut String) {
    let _ = writeln!(out, "## {name}");
    for token in ColorToken::ALL {
        let _ = writeln!(out, "{} {}", token.css_name(), hex(theme.rgba(token)));
    }
    for token in LengthToken::ALL {
        let _ = writeln!(out, "{} {:?}", token.css_name(), theme.length(token));
    }
    for token in DurationToken::ALL {
        let _ = writeln!(out, "{} {:?}", token.css_name(), theme.duration(token));
    }
    for token in ShadowToken::ALL {
        let s = theme.shadow(token);
        let _ = writeln!(
            out,
            "{} offset {:?} {:?} blur {:?} spread {:?} {}",
            token.css_name(),
            s.offset.x,
            s.offset.y,
            s.blur_radius,
            s.spread_radius,
            hex(s.color.to_rgb())
        );
    }
    for size in TextSize::ALL {
        let _ = writeln!(out, "text-size {size:?} {:?}", theme.text_size(size));
    }
    for variant in ButtonVariant::ALL {
        let b = styles::button(theme, variant, ButtonSize::Regular);
        let _ = writeln!(
            out,
            "button {variant:?} bg {} hover {} border {} fg {} fg-hover {} h {:?}",
            hex(b.background.to_rgb()),
            hex(b.background_hover.to_rgb()),
            hex(b.border.to_rgb()),
            hex(b.foreground.to_rgb()),
            hex(b.foreground_hover.to_rgb()),
            b.min_height
        );
    }
    for kind in SurfaceKind::ALL {
        let s = styles::surface(theme, kind);
        let _ = writeln!(
            out,
            "surface {kind:?} bg {} border {} r {:?} p {:?} shadow {}",
            hex(s.background.to_rgb()),
            s.border.map_or("none".into(), |c| hex(c.to_rgb())),
            s.radius,
            s.padding,
            s.shadow.is_some()
        );
    }
    for t in Tone::ALL {
        let s = styles::tone(theme, t);
        let _ = writeln!(
            out,
            "tone {t:?} fg {} bg {}",
            hex(s.foreground.to_rgb()),
            hex(s.background.to_rgb())
        );
    }
    for role in TextRole::ALL {
        let s = styles::text(theme, role);
        let _ = writeln!(
            out,
            "text {role:?} {} {:?} {:?} {}",
            s.family,
            s.size,
            s.weight,
            hex(s.color.to_rgb())
        );
    }
    let _ = writeln!(out, "focus ring {:?}", theme.focus_ring_width());
}

/// The gallery's variants (default, high contrast and controller mode) at a window past every
/// breakpoint, plus the default theme inside Classic's short-window blocks (`max-width: 900px`,
/// `max-height: 820px`). The snapshot is the resolved theme behind every gallery swatch; pixel
/// snapshots come with the gpui harness (M1-24).
#[test]
fn gallery_snapshot_matches() {
    let mut out = String::new();
    dump("default", &Theme::default(), &mut out);
    dump(
        "default@800x700",
        &Theme::default().with_viewport(size(px(800.0), px(700.0))),
        &mut out,
    );
    dump(
        "high-contrast",
        &Theme::new(ThemeOptions {
            contrast: Contrast::High,
            ..ThemeOptions::default()
        }),
        &mut out,
    );
    dump(
        "controller-mode",
        &Theme::new(ThemeOptions {
            controller_mode: true,
            ..ThemeOptions::default()
        }),
        &mut out,
    );
    if std::env::var_os("UPDATE_THEME_SNAPSHOTS").is_some() {
        std::fs::write(SNAPSHOT, &out).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(SNAPSHOT)
        .expect("missing snapshot; run with UPDATE_THEME_SNAPSHOTS=1 and review it");
    assert!(
        expected == out,
        "theme snapshot changed; review the diff and rerun with UPDATE_THEME_SNAPSHOTS=1"
    );
}

/// The token breakpoints are in UI units, like the shell layout's: a larger UI scale crosses
/// them in a wider window, as Classic's page zoom does.
#[test]
fn the_ui_scale_moves_the_token_breakpoints() {
    let at = |ui_scale| {
        Theme::new(ThemeOptions {
            ui_scale,
            ..ThemeOptions::default()
        })
        .with_viewport(size(px(1125.0), px(1025.0)))
    };
    // 1125x1025 at 1.25 is 900x820 in UI units: the `max-height: 820px` block holds.
    assert_eq!(at(1.25).tokens().length(LengthToken::PagePadding), 14.0);
    assert_ne!(at(1.0).tokens().length(LengthToken::PagePadding), 14.0);
    assert_eq!(
        at(1.25).ui_viewport(size(px(1125.0), px(1025.0))),
        (900.0, 820.0)
    );
    // Rebuilding for another scale re-resolves the breakpoints from the same window.
    let rescaled = at(1.0).with_options(ThemeOptions {
        ui_scale: 1.25,
        ..ThemeOptions::default()
    });
    assert_eq!(rescaled.tokens(), at(1.25).tokens());
}

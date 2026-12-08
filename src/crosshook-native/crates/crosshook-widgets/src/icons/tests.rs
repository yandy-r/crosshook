use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;

use gpui::{size, AssetSource, DevicePixels, SvgRenderer, SvgSize};

use super::{Icon, IconAssets, PadButton, PadGlyph, PadLayout, PATH_PREFIX};

/// The parity map that names every icon (`docs/internal/native-parity/icon-map.md`).
const ICON_MAP: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../../docs/internal/native-parity/icon-map.md"
));

/// Coverage signatures of the gallery, one `<Variant> <signature>` line per icon.
const GALLERY_SNAPSHOT: &str = "tests/snapshots/icon_gallery.txt";

/// The M1-47 budget for embedded icon data.
const MAX_EMBEDDED_BYTES: usize = 300 * 1024;

/// Gallery cell size in device pixels, and the signature grid laid over it.
const CELL: i32 = 32;
const GRID: usize = 8;

fn renderer() -> SvgRenderer {
    SvgRenderer::new(Arc::new(IconAssets::icons_only()))
}

/// Rasterizes `icon` the way gpui's `svg()` does (an alpha mask at the requested size).
fn alpha_mask(renderer: &SvgRenderer, icon: Icon) -> Vec<u8> {
    let parsed = renderer
        .parse_svg(icon.bytes())
        .unwrap_or_else(|e| panic!("{icon:?} does not parse: {e}"));
    let image = renderer
        .render_parsed(
            &parsed,
            // gpui's `svg()` rasterizes with `SvgSize::Size` (aspect ratio kept); every icon is square.
            SvgSize::Size(size(DevicePixels(CELL), DevicePixels(CELL))),
        )
        .unwrap_or_else(|e| panic!("{icon:?} does not rasterize: {e}"));
    let bgra = image.as_bytes(0).expect("one frame");
    assert_eq!(bgra.len(), (CELL * CELL * 4) as usize, "{icon:?} size");
    bgra.as_chunks::<4>().0.iter().map(|px| px[3]).collect()
}

/// An 8×8 grid counting, per 4×4 cell, the pixels with at least 1/16 coverage (0–16, written as
/// one base-17 digit). Faint edge pixels are ignored, so small anti-aliasing differences do not
/// change it, but a changed shape does; the low-opacity route art still registers.
fn signature(mask: &[u8]) -> String {
    let cell = CELL as usize / GRID;
    let mut out = String::with_capacity(GRID * GRID);
    for gy in 0..GRID {
        for gx in 0..GRID {
            let mut inked = 0u32;
            for y in gy * cell..(gy + 1) * cell {
                for x in gx * cell..(gx + 1) * cell {
                    inked += u32::from(mask[y * CELL as usize + x] >= 16);
                }
            }
            out.push(char::from_digit(inked, 17).expect("at most 16 pixels per cell"));
        }
    }
    out
}

#[test]
fn icon_gallery_renders_every_icon() {
    let renderer = renderer();
    let mut lines = String::new();
    for &icon in Icon::ALL {
        let mask = alpha_mask(&renderer, icon);
        let covered = mask.iter().filter(|&&a| a > 0).count();
        assert!(covered > 0, "{icon:?} renders no pixels");
        lines.push_str(&format!("{icon:?} {}\n", signature(&mask)));
    }
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(GALLERY_SNAPSHOT);
    if std::env::var_os("UPDATE_ICON_SNAPSHOTS").is_some() {
        std::fs::write(&path, &lines).expect("write the gallery snapshot");
        return;
    }
    let expected = std::fs::read_to_string(&path).expect("read the gallery snapshot");
    let changed = changed_icons(&lines, &expected);
    assert!(
        changed.is_empty(),
        "the icon gallery changed for {changed:?}; review it with `--example icon_gallery` and \
         rerun with UPDATE_ICON_SNAPSHOTS=1"
    );
}

/// Icons whose signature differs from the snapshot by more than one pixel in any cell (so a
/// rasterizer rounding difference between CPUs does not fail), plus added or removed icons.
fn changed_icons(actual: &str, expected: &str) -> Vec<String> {
    let parse = |text: &str| -> std::collections::BTreeMap<String, String> {
        text.lines()
            .filter_map(|line| line.split_once(' '))
            .map(|(name, sig)| (name.to_owned(), sig.to_owned()))
            .collect()
    };
    let (actual, expected) = (parse(actual), parse(expected));
    let names: BTreeSet<&String> = actual.keys().chain(expected.keys()).collect();
    names
        .into_iter()
        .filter(|name| match (actual.get(*name), expected.get(*name)) {
            (Some(a), Some(e)) => {
                a.len() != e.len()
                    || a.chars().zip(e.chars()).any(|(a, e)| {
                        let (a, e) = (a.to_digit(17), e.to_digit(17));
                        a.is_none() || e.is_none() || a.unwrap().abs_diff(e.unwrap()) > 1
                    })
            }
            _ => true,
        })
        .cloned()
        .collect()
}

#[test]
fn snapshot_comparison_tolerates_one_pixel_per_cell() {
    assert!(changed_icons("X 08g\n", "X 19f\n").is_empty());
    assert_eq!(changed_icons("X 08g\n", "X 0ag\n"), vec!["X"]);
    assert_eq!(changed_icons("X 0\nY 0\n", "X 0\n"), vec!["Y"]);
}

#[test]
fn every_path_round_trips_and_is_unique() {
    let mut seen = HashSet::new();
    for &icon in Icon::ALL {
        assert!(icon.path().starts_with(PATH_PREFIX), "{icon:?}");
        assert!(seen.insert(icon.path()), "duplicate path {}", icon.path());
        assert_eq!(Icon::from_path(icon.path()), Some(icon));
    }
    assert_eq!(Icon::from_path("icons/x.svg"), None);
    assert_eq!(Icon::from_path("crosshook/icons/lucide/missing.svg"), None);
}

#[test]
fn embedded_icons_stay_within_the_size_budget() {
    let total: usize = Icon::ALL.iter().map(|icon| icon.bytes().len()).sum();
    assert!(
        total <= MAX_EMBEDDED_BYTES,
        "{total} bytes of icons embedded"
    );
}

/// Stands in for GPUI Kit's `Assets`.
struct Kit;

impl AssetSource for Kit {
    fn load(&self, path: &str) -> gpui::Result<Option<std::borrow::Cow<'static, [u8]>>> {
        Ok((path == "icons/kit.svg").then_some(std::borrow::Cow::Borrowed(b"<svg/>")))
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<gpui::SharedString>> {
        Ok(if "icons/kit.svg".starts_with(path) {
            vec!["icons/kit.svg".into()]
        } else {
            Vec::new()
        })
    }
}

#[test]
fn assets_serve_icons_and_fall_back() {
    let assets = IconAssets::new(Kit);
    let x = assets.load(Icon::X.path()).unwrap().expect("icon bytes");
    assert_eq!(&*x, Icon::X.bytes());
    assert_eq!(&*assets.load("icons/kit.svg").unwrap().unwrap(), b"<svg/>");
    assert!(assets.load("icons/missing.svg").unwrap().is_none());
    assert!(assets
        .load("crosshook/icons/missing.svg")
        .unwrap()
        .is_none());

    let controller = assets.list("crosshook/icons/controller/").unwrap();
    assert_eq!(
        controller.len(),
        (PadLayout::ALL.len() - 1) * PadButton::ALL.len()
    );
    let all = assets.list("").unwrap();
    assert_eq!(all.len(), Icon::ALL.len() + 1);
    assert!(all.iter().any(|p| p == "icons/kit.svg"));

    let icons_only = IconAssets::icons_only();
    assert!(icons_only.load("icons/kit.svg").unwrap().is_none());
}

#[test]
fn every_controller_glyph_is_reachable_from_the_pad_table() {
    let mut glyphs = BTreeSet::new();
    for layout in PadLayout::ALL {
        for button in PadButton::ALL {
            let icon = match button.glyph(layout) {
                PadGlyph::Asset(icon) => icon,
                PadGlyph::Position(position) => {
                    assert_eq!((layout, position), (PadLayout::Generic, button));
                    continue;
                }
            };
            assert!(
                icon.path().starts_with("crosshook/icons/controller/"),
                "{layout:?} {button:?} -> {icon:?}"
            );
            assert!(glyphs.insert(icon), "{icon:?} is used twice");
        }
    }
    let controller: BTreeSet<Icon> = Icon::ALL
        .iter()
        .copied()
        .filter(|icon| icon.path().starts_with("crosshook/icons/controller/"))
        .collect();
    assert_eq!(glyphs, controller, "a controller glyph no table entry uses");
}

#[test]
fn icon_map_matches_the_enum() {
    // Only backticked `Icon::Name` tokens in table rows count as mappings.
    let named: BTreeSet<&str> = ICON_MAP
        .lines()
        .filter(|line| line.starts_with('|'))
        .flat_map(|line| line.split('`').skip(1).step_by(2))
        .filter_map(|code| code.strip_prefix("Icon::"))
        .inspect(|name| {
            assert!(
                !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric()),
                "malformed icon token `Icon::{name}` in icon-map.md"
            );
        })
        .collect();
    let variants: Vec<String> = Icon::ALL.iter().map(|icon| format!("{icon:?}")).collect();
    let variants: BTreeSet<&str> = variants.iter().map(String::as_str).collect();
    let unmapped: Vec<_> = variants.difference(&named).collect();
    let unknown: Vec<_> = named.difference(&variants).collect();
    assert!(
        unmapped.is_empty(),
        "icons missing from icon-map.md: {unmapped:?}"
    );
    assert!(
        unknown.is_empty(),
        "icon-map.md names unknown icons: {unknown:?}"
    );
}

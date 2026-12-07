//! The native UI's icon set (M1-47): a typed [`Icon`] enum over embedded SVGs, an
//! [`IconAssets`] source that serves them to gpui, and the controller glyph table.
//!
//! - **Lucide** (ISC; MIT for its Feather-derived icons) for UI icons, copied unmodified from
//!   the pinned `gpui-kit-assets` crate and selected in `assets/icons/lucide.txt`.
//! - **Custom** SVGs: the filled heart and star (Lucide paths with a fill), the nine route
//!   banner illustrations and the brand mark (`Art*`, exported from Classic).
//! - **Kenney Input Prompts** (CC0) for Xbox, PlayStation and Steam Deck controller glyphs.
//! - **Neutral positional glyphs** drawn with widget primitives for unknown controllers.
//!
//! Only icons a screen uses are embedded; `docs/internal/native-parity/icon-map.md` maps each
//! one to its Classic origin, and a test keeps the map and the enum in step. Run
//! `scripts/gen-widget-icons.sh` after adding an SVG.
//!
//! gpui draws an `svg()` element as an alpha mask tinted with its text colour, so every icon is
//! single-colour: set the colour with `text_color` and the size with `size`.

use std::borrow::Cow;

use gpui::{svg, AssetSource, SharedString, Styled as _, Svg};

mod generated;
mod pad;
mod pad_positions;

pub use generated::Icon;
pub use pad::{PadButton, PadGlyph, PadLayout};

/// Path prefix of every embedded icon; keeps them apart from GPUI Kit's `icons/…` paths.
pub const PATH_PREFIX: &str = "crosshook/icons/";

impl Icon {
    /// The icon served at `path`, if `path` is one of [`Icon::path`].
    pub fn from_path(path: &str) -> Option<Icon> {
        if !path.starts_with(PATH_PREFIX) {
            return None;
        }
        Icon::ALL.iter().copied().find(|icon| icon.path() == path)
    }

    /// An `svg()` element for this icon. It does not shrink in flex layouts; give it a size and
    /// a `text_color`. The [`IconAssets`] source must be registered with the application.
    pub fn element(self) -> Svg {
        svg().path(self.path()).flex_none()
    }
}

/// A gpui [`AssetSource`] serving every [`Icon`] from the binary and delegating every other path
/// to `fallback` (GPUI Kit's `Assets` in `crosshook-ui`).
///
/// ```ignore
/// application().with_assets(IconAssets::new(gpui_kit_assets::Assets))
/// ```
pub struct IconAssets<F = ()> {
    fallback: F,
}

impl IconAssets<()> {
    /// A source with icons only.
    pub fn icons_only() -> Self {
        IconAssets { fallback: () }
    }
}

impl<F: AssetSource> IconAssets<F> {
    /// A source with icons first, then `fallback`.
    pub fn new(fallback: F) -> Self {
        IconAssets { fallback }
    }
}

impl<F: AssetSource> AssetSource for IconAssets<F> {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        match Icon::from_path(path) {
            Some(icon) => Ok(Some(Cow::Borrowed(icon.bytes()))),
            None => self.fallback.load(path),
        }
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        let mut paths: Vec<SharedString> = Icon::ALL
            .iter()
            .map(|icon| icon.path())
            .filter(|p| p.starts_with(path))
            .map(SharedString::new_static)
            .collect();
        paths.extend(self.fallback.list(path)?);
        Ok(paths)
    }
}

#[cfg(test)]
mod tests;

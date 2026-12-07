//! Controller glyphs for the legend and gamepad navigation (M1-23): which [`PadGlyph`] shows a
//! [`PadButton`] on each [`PadLayout`].

use gpui::{AnyElement, Hsla, IntoElement as _, Pixels, Styled as _};

use super::Icon;

pub use crosshook_view_model::navigation::controller::PadLayout;

/// A controller prompt rendered from a familiar icon or neutral button positions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PadGlyph {
    /// One of the embedded family-specific icons.
    Asset(Icon),
    /// A button highlighted by its position on a generic pad.
    Position(PadButton),
}

impl PadGlyph {
    /// Draws a decorative glyph the same size as the other legend glyphs.
    pub fn element(self, size: Pixels, ink: Hsla) -> AnyElement {
        match self {
            Self::Asset(icon) => icon.element().size(size).text_color(ink).into_any_element(),
            Self::Position(button) => super::pad_positions::glyph(button, size, ink),
        }
    }
}

/// A navigation input, named by its role rather than its label (A on Xbox is Cross on
/// PlayStation).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PadButton {
    /// South face button: A, Cross.
    Confirm,
    /// East face button: B, Circle.
    Back,
    /// North face button: Y, Triangle (the focused control's context menu).
    ContextMenu,
    LeftBumper,
    RightBumper,
    LeftTrigger,
    RightTrigger,
    Dpad,
}

impl PadButton {
    pub const ALL: [PadButton; 8] = [
        PadButton::Confirm,
        PadButton::Back,
        PadButton::ContextMenu,
        PadButton::LeftBumper,
        PadButton::RightBumper,
        PadButton::LeftTrigger,
        PadButton::RightTrigger,
        PadButton::Dpad,
    ];

    /// The glyph for this button on `layout`.
    pub const fn glyph(self, layout: PadLayout) -> PadGlyph {
        use PadButton as B;
        use PadLayout as L;
        let icon = match (layout, self) {
            (L::Xbox, B::Confirm) => Icon::XboxA,
            (L::Xbox, B::Back) => Icon::XboxB,
            (L::Xbox, B::ContextMenu) => Icon::XboxY,
            (L::Xbox, B::LeftBumper) => Icon::XboxLb,
            (L::Xbox, B::RightBumper) => Icon::XboxRb,
            (L::Xbox, B::LeftTrigger) => Icon::XboxLt,
            (L::Xbox, B::RightTrigger) => Icon::XboxRt,
            (L::Xbox, B::Dpad) => Icon::XboxDpad,
            (L::PlayStation, B::Confirm) => Icon::PlaystationCross,
            (L::PlayStation, B::Back) => Icon::PlaystationCircle,
            (L::PlayStation, B::ContextMenu) => Icon::PlaystationTriangle,
            (L::PlayStation, B::LeftBumper) => Icon::PlaystationL1,
            (L::PlayStation, B::RightBumper) => Icon::PlaystationR1,
            (L::PlayStation, B::LeftTrigger) => Icon::PlaystationL2,
            (L::PlayStation, B::RightTrigger) => Icon::PlaystationR2,
            (L::PlayStation, B::Dpad) => Icon::PlaystationDpad,
            (L::SteamDeck, B::Confirm) => Icon::SteamDeckA,
            (L::SteamDeck, B::Back) => Icon::SteamDeckB,
            (L::SteamDeck, B::ContextMenu) => Icon::SteamDeckY,
            (L::SteamDeck, B::LeftBumper) => Icon::SteamDeckL1,
            (L::SteamDeck, B::RightBumper) => Icon::SteamDeckR1,
            (L::SteamDeck, B::LeftTrigger) => Icon::SteamDeckL2,
            (L::SteamDeck, B::RightTrigger) => Icon::SteamDeckR2,
            (L::SteamDeck, B::Dpad) => Icon::SteamDeckDpad,
            (L::Generic, button) => return PadGlyph::Position(button),
        };
        PadGlyph::Asset(icon)
    }
}

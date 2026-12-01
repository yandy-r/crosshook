//! Cheap substitutes for the 22 `backdrop-filter` occurrences in Classic's migration snapshot
//! (`5cbbaaeb`). Classic itself removed them in `aaeddf10`; this table preserves every historical
//! occurrence, including comments and resets, without reintroducing live blur.

mod cache;

pub use cache::{
    BackdropCache, BackdropKey, BackdropLookup, BackdropState, BackdropTexture,
    DEFAULT_BACKDROP_CAPACITY,
};

use crosshook_widgets::theme::{ColorToken, Contrast, Theme};
use gpui::Hsla;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackdropSubstitute {
    OpaquePanel,
    OpaqueCard,
    OpaqueStrong,
    TranslucentAccent,
    ModalScrim,
    DarkScrim,
    ArtBackedScrim,
    NoChrome,
    DocumentationOnly,
    VendorDuplicate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClassicBlurUse {
    pub file: &'static str,
    pub line: u32,
    pub selector: &'static str,
    pub substitute: BackdropSubstitute,
}

use BackdropSubstitute::{
    ArtBackedScrim, DarkScrim, DocumentationOnly, ModalScrim, NoChrome, OpaqueCard, OpaquePanel,
    OpaqueStrong, TranslucentAccent, VendorDuplicate,
};

/// Historical file/line identities, not locations in the current post-remediation Classic tree.
pub const CLASSIC_BLUR_USES: [ClassicBlurUse; 22] = [
    ClassicBlurUse {
        file: "focus.css",
        line: 99,
        selector: ".crosshook-controller-prompts__surface",
        substitute: OpaqueStrong,
    },
    ClassicBlurUse {
        file: "collapsible-section.css",
        line: 85,
        selector: "nested export panel chrome reset",
        substitute: NoChrome,
    },
    ClassicBlurUse {
        file: "hero-detail.css",
        line: 859,
        selector: "comment: launch-tab panel chrome",
        substitute: DocumentationOnly,
    },
    ClassicBlurUse {
        file: "hero-detail.css",
        line: 867,
        selector: "comment: cover-backed subtabs chrome",
        substitute: ArtBackedScrim,
    },
    ClassicBlurUse {
        file: "hero-detail.css",
        line: 873,
        selector: ".crosshook-hero-detail__launch-tab .crosshook-subtabs-shell",
        substitute: NoChrome,
    },
    ClassicBlurUse {
        file: "layout.css",
        line: 230,
        selector: ".crosshook-route-footer",
        substitute: OpaquePanel,
    },
    ClassicBlurUse {
        file: "library.css",
        line: 255,
        selector: ".crosshook-library-card__btn--glass",
        substitute: TranslucentAccent,
    },
    ClassicBlurUse {
        file: "library.css",
        line: 729,
        selector: ".crosshook-inspector-hero.crosshook-panel",
        substitute: ArtBackedScrim,
    },
    ClassicBlurUse {
        file: "sidebar.css",
        line: 38,
        selector: ".crosshook-sidebar__brand",
        substitute: OpaquePanel,
    },
    ClassicBlurUse {
        file: "sidebar.css",
        line: 253,
        selector: ".crosshook-sidebar__brand collapsed reset",
        substitute: NoChrome,
    },
    ClassicBlurUse {
        file: "theme.css",
        line: 225,
        selector: ".crosshook-route-banner.crosshook-panel",
        substitute: OpaquePanel,
    },
    ClassicBlurUse {
        file: "theme.css",
        line: 503,
        selector: ".crosshook-install-page chrome reset",
        substitute: NoChrome,
    },
    ClassicBlurUse {
        file: "theme.css",
        line: 545,
        selector: ".crosshook-card",
        substitute: OpaqueCard,
    },
    ClassicBlurUse {
        file: "theme.css",
        line: 1889,
        selector: ".crosshook-install-shell",
        substitute: OpaquePanel,
    },
    ClassicBlurUse {
        file: "theme.css",
        line: 3113,
        selector: ".crosshook-launch-profile-selector",
        substitute: OpaquePanel,
    },
    ClassicBlurUse {
        file: "theme.css",
        line: 3267,
        selector: ".crosshook-export-panel",
        substitute: OpaquePanel,
    },
    ClassicBlurUse {
        file: "theme.css",
        line: 3534,
        selector: ".crosshook-modal__backdrop",
        substitute: ModalScrim,
    },
    ClassicBlurUse {
        file: "theme.css",
        line: 3567,
        selector: ".crosshook-modal__header",
        substitute: OpaqueStrong,
    },
    ClassicBlurUse {
        file: "theme.css",
        line: 3692,
        selector: ".crosshook-modal__footer",
        substitute: OpaqueStrong,
    },
    ClassicBlurUse {
        file: "theme.css",
        line: 4404,
        selector: ".crosshook-modal-overlay",
        substitute: DarkScrim,
    },
    ClassicBlurUse {
        file: "theme.css",
        line: 4405,
        selector: "-webkit-backdrop-filter duplicate",
        substitute: VendorDuplicate,
    },
    ClassicBlurUse {
        file: "themed-select.css",
        line: 47,
        selector: ".crosshook-themed-select__content",
        substitute: OpaqueStrong,
    },
];

/// Solid token fill for a non-image substitute. Art uses the same scrim over a cached pre-blur.
/// High-contrast scrims are opaque; standard contrast retains Classic's translucent separation.
pub fn substitute_fill(theme: &Theme, substitute: BackdropSubstitute) -> Option<Hsla> {
    let color = match substitute {
        OpaquePanel | OpaqueCard => theme.color(ColorToken::Surface1),
        OpaqueStrong => theme.color(ColorToken::SurfaceStrong),
        TranslucentAccent => theme.color(ColorToken::LibraryCardBtnBg),
        ModalScrim | ArtBackedScrim => scrim(theme, 0.84),
        DarkScrim => scrim(theme, 0.72),
        NoChrome | DocumentationOnly | VendorDuplicate => return None,
    };
    Some(color)
}

fn scrim(theme: &Theme, alpha: f32) -> Hsla {
    let mut color = theme.color(ColorToken::Bg);
    color.a = if theme.options().contrast == Contrast::High {
        1.0
    } else {
        alpha
    };
    color
}

#[cfg(test)]
mod tests {
    use super::*;
    use crosshook_widgets::theme::ThemeOptions;
    use std::collections::HashSet;

    #[test]
    fn all_historical_occurrences_have_one_mapping_row() {
        assert_eq!(CLASSIC_BLUR_USES.len(), 22);
        let locations = CLASSIC_BLUR_USES
            .iter()
            .map(|entry| (entry.file, entry.line))
            .collect::<HashSet<_>>();
        assert_eq!(locations.len(), 22);
        assert!(CLASSIC_BLUR_USES
            .iter()
            .any(|entry| entry.file == "theme.css"
                && entry.line == 4405
                && entry.substitute == VendorDuplicate));
        assert!(CLASSIC_BLUR_USES
            .iter()
            .any(|entry| entry.file == "hero-detail.css" && entry.substitute == ArtBackedScrim));
    }

    #[test]
    fn fills_come_from_tokens_and_high_contrast_scrims_are_opaque() {
        let standard = Theme::default();
        let high = Theme::new(ThemeOptions {
            contrast: Contrast::High,
            ..ThemeOptions::default()
        });
        assert_eq!(
            substitute_fill(&standard, OpaquePanel),
            Some(standard.color(ColorToken::Surface1))
        );
        assert_eq!(
            substitute_fill(&standard, TranslucentAccent),
            Some(standard.color(ColorToken::LibraryCardBtnBg))
        );
        assert_eq!(substitute_fill(&standard, ModalScrim).unwrap().a, 0.84);
        assert_eq!(substitute_fill(&high, ModalScrim).unwrap().a, 1.0);
        assert_eq!(substitute_fill(&standard, NoChrome), None);
    }
}

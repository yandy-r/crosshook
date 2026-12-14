//! Breakpoint buckets and the shell's layout, as pure functions of the window size.
//!
//! The layout has two parts:
//!
//! - **Structure** ([`ShellLayout`]): sidebar variant, console mode, which rails show. It
//!   depends only on the [`LayoutKey`] (the breakpoint bucket plus three height and width
//!   thresholds), the route and the collapse preference, so the shell recomputes it only when
//!   one of those changes. A resize inside a bucket keeps it.
//! - **Geometry** ([`ShellLayout::regions`]): each region's rectangle for a window size, after
//!   the persisted widths are clamped to fit. It is arithmetic on the cached structure.
//!
//! The thresholds match Classic (`useBreakpoint`, `sidebarVariants`, `contextRailVariants` and
//! the compact console rule in `AppShell`), measured in window pixels before UI scale.

use std::fmt;

use super::route::RouteInfo;

/// Classic's bucket thresholds: narrow ≥ 1100, desk ≥ 1440, uw ≥ 2200.
const NARROW_MIN_WIDTH: f32 = 1100.0;
const DESK_MIN_WIDTH: f32 = 1440.0;
const UW_MIN_WIDTH: f32 = 2200.0;
/// At or below this height a narrow window uses the rail sidebar.
const SHORT_MAX_HEIGHT: f32 = 820.0;
/// At or below this height the console is a status bar.
const COMPACT_MAX_HEIGHT: f32 = 720.0;
/// The context rail shows on the Library at this window width and wider.
const CONTEXT_RAIL_MIN_WIDTH: f32 = 3300.0;
/// The stored default for desk windows and Classic’s narrower default below 1440 px.
const DEFAULT_INSPECTOR_WIDTH: u32 = 320;
const NARROW_INSPECTOR_WIDTH: u32 = 280;

/// Fixed sizes in logical pixels (scaled by `ui_scale`).
pub const HEADER_HEIGHT: f32 = 52.0;
pub const STATUS_BAR_HEIGHT: f32 = 36.0;
pub const CONTEXT_RAIL_WIDTH: f32 = 300.0;
/// The content column never gets narrower than this to make room for the inspector.
pub const MIN_CONTENT_WIDTH: f32 = 480.0;
/// The console drawer takes at most this share of the content column's height.
const DRAWER_MAX_SHARE: f32 = 0.6;

/// Classic's window-width bucket.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Bucket {
    /// Below 1100: the Steam Deck and other small windows.
    Deck,
    Narrow,
    /// 1440 and wider.
    Desk,
    /// 2200 and wider.
    Uw,
}

impl Bucket {
    pub fn from_width(width: f32) -> Self {
        if width >= UW_MIN_WIDTH {
            Bucket::Uw
        } else if width >= DESK_MIN_WIDTH {
            Bucket::Desk
        } else if width >= NARROW_MIN_WIDTH {
            Bucket::Narrow
        } else {
            Bucket::Deck
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Bucket::Deck => "deck",
            Bucket::Narrow => "narrow",
            Bucket::Desk => "desk",
            Bucket::Uw => "uw",
        }
    }
}

/// Everything about the window size the layout structure depends on. Two sizes with the same
/// key get the same [`ShellLayout`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LayoutKey {
    pub bucket: Bucket,
    /// Height ≤ 820: a narrow window uses the rail sidebar.
    pub short: bool,
    /// Height ≤ 720: the console is a status bar.
    pub compact: bool,
    /// Width ≥ 3300: room for the context rail.
    pub ultrawide_rail: bool,
}

impl LayoutKey {
    /// The key of a window `width` x `height` window pixels.
    pub fn from_viewport(width: f32, height: f32) -> Self {
        Self {
            bucket: Bucket::from_width(width),
            short: height <= SHORT_MAX_HEIGHT,
            compact: height <= COMPACT_MAX_HEIGHT,
            ultrawide_rail: width >= CONTEXT_RAIL_MIN_WIDTH,
        }
    }
}

/// The sidebar's three widths.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarVariant {
    /// 56px, icons only.
    Rail,
    /// 68px, icons only.
    Mid,
    /// 264px, icons, labels and section headings.
    Full,
}

impl SidebarVariant {
    /// Width in logical pixels.
    pub fn width(self) -> f32 {
        match self {
            SidebarVariant::Rail => 56.0,
            SidebarVariant::Mid => 68.0,
            SidebarVariant::Full => 264.0,
        }
    }

    pub fn shows_labels(self) -> bool {
        self == SidebarVariant::Full
    }
}

/// How the console is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConsoleMode {
    /// A resizable drawer under the content.
    Drawer,
    /// A one-line status bar (deck, narrow and short windows).
    StatusBar,
}

/// The persisted layout preferences (`[ui]` in `settings.toml`), in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LayoutPrefs {
    pub sidebar_collapsed: bool,
    pub inspector_width: u32,
    pub console_drawer_height: u32,
}

/// The ranges the settings store accepts for [`LayoutPrefs`]; the bridge fills them from the
/// settings crate so the shell never drifts from what loads back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LayoutLimits {
    pub inspector_width: (u32, u32),
    pub console_drawer_height: (u32, u32),
}

impl LayoutLimits {
    pub fn clamp(&self, prefs: LayoutPrefs) -> LayoutPrefs {
        LayoutPrefs {
            sidebar_collapsed: prefs.sidebar_collapsed,
            inspector_width: prefs
                .inspector_width
                .clamp(self.inspector_width.0, self.inspector_width.1),
            console_drawer_height: prefs
                .console_drawer_height
                .clamp(self.console_drawer_height.0, self.console_drawer_height.1),
        }
    }
}

/// The shell's structure for one [`LayoutKey`], route and collapse preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShellLayout {
    pub key: LayoutKey,
    pub sidebar: SidebarVariant,
    pub console: ConsoleMode,
    pub inspector: bool,
    pub context_rail: bool,
}

impl ShellLayout {
    /// Classic's rules. A collapsed sidebar is the rail at every width.
    pub fn compute(key: LayoutKey, route: &RouteInfo, sidebar_collapsed: bool) -> Self {
        let sidebar = if sidebar_collapsed {
            SidebarVariant::Rail
        } else {
            match key.bucket {
                Bucket::Deck => SidebarVariant::Rail,
                Bucket::Narrow if key.short => SidebarVariant::Rail,
                Bucket::Narrow => SidebarVariant::Mid,
                Bucket::Desk | Bucket::Uw => SidebarVariant::Full,
            }
        };
        let console = if matches!(key.bucket, Bucket::Deck | Bucket::Narrow) || key.compact {
            ConsoleMode::StatusBar
        } else {
            ConsoleMode::Drawer
        };
        let inspector = route.has_inspector() && key.bucket != Bucket::Deck;
        Self {
            key,
            sidebar,
            console,
            inspector,
            context_rail: inspector && key.ultrawide_rail,
        }
    }

    /// Each region's rectangle in a `viewport` window (window pixels), with `prefs` clamped to
    /// fit and every logical size multiplied by `scale`.
    pub fn regions(&self, viewport: (f32, f32), prefs: LayoutPrefs, scale: f32) -> Regions {
        let (width, height) = viewport;
        let sidebar_w = self.sidebar.width() * scale;
        let rail_w = if self.context_rail {
            CONTEXT_RAIL_WIDTH * scale
        } else {
            0.0
        };
        let inspector_w = if self.inspector {
            let room = width - sidebar_w - rail_w - MIN_CONTENT_WIDTH * scale;
            let width = if self.key.bucket == Bucket::Narrow
                && prefs.inspector_width == DEFAULT_INSPECTOR_WIDTH
            {
                NARROW_INSPECTOR_WIDTH
            } else {
                prefs.inspector_width
            };
            (width as f32 * scale).min(room).max(0.0)
        } else {
            0.0
        };
        let column_x = sidebar_w;
        let column_w = (width - sidebar_w - inspector_w - rail_w).max(0.0);
        let header_h = HEADER_HEIGHT * scale;
        let console_h = match self.console {
            ConsoleMode::StatusBar => STATUS_BAR_HEIGHT * scale,
            ConsoleMode::Drawer => (prefs.console_drawer_height as f32 * scale)
                .min((height - header_h) * DRAWER_MAX_SHARE)
                .max(0.0),
        };
        let body_h = (height - header_h - console_h).max(0.0);
        Regions {
            sidebar: Rect::new(0.0, 0.0, sidebar_w, height),
            header: Rect::new(column_x, 0.0, column_w, header_h),
            body: Rect::new(column_x, header_h, column_w, body_h),
            console: Rect::new(column_x, header_h + body_h, column_w, console_h),
            inspector: self
                .inspector
                .then(|| Rect::new(column_x + column_w, 0.0, inspector_w, height)),
            context_rail: self
                .context_rail
                .then(|| Rect::new(width - rail_w, 0.0, rail_w, height)),
        }
    }
}

/// A rectangle in window pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    #[cfg(test)]
    /// Whether `other` is the same rectangle to within half a pixel (layout rounding).
    pub fn approx_eq(&self, other: &Rect) -> bool {
        [
            (self.x, other.x),
            (self.y, other.y),
            (self.w, other.w),
            (self.h, other.h),
        ]
        .iter()
        .all(|(a, b)| (a - b).abs() <= 0.5)
    }
}

impl fmt::Display for Rect {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}x{}+{}+{}", self.w, self.h, self.x, self.y)
    }
}

/// The shell's regions for one window size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Regions {
    pub sidebar: Rect,
    pub header: Rect,
    /// The page body, between the header and the console.
    pub body: Rect,
    /// The drawer or the status bar.
    pub console: Rect,
    pub inspector: Option<Rect>,
    pub context_rail: Option<Rect>,
}

impl Regions {
    /// `(name, rect)` for every region drawn, in a fixed order.
    pub fn named(&self) -> Vec<(&'static str, Rect)> {
        let mut out = vec![
            ("sidebar", self.sidebar),
            ("header", self.header),
            ("body", self.body),
            ("console", self.console),
        ];
        out.extend(self.inspector.map(|r| ("inspector", r)));
        out.extend(self.context_rail.map(|r| ("context-rail", r)));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::route::Route;

    const PREFS: LayoutPrefs = LayoutPrefs {
        sidebar_collapsed: false,
        inspector_width: 320,
        console_drawer_height: 280,
    };

    fn layout(w: f32, h: f32, route: Route, collapsed: bool) -> ShellLayout {
        ShellLayout::compute(LayoutKey::from_viewport(w, h), route.info(), collapsed)
    }

    #[test]
    fn buckets_match_classic_thresholds() {
        assert_eq!(Bucket::from_width(1099.0), Bucket::Deck);
        assert_eq!(Bucket::from_width(1100.0), Bucket::Narrow);
        assert_eq!(Bucket::from_width(1439.0), Bucket::Narrow);
        assert_eq!(Bucket::from_width(1440.0), Bucket::Desk);
        assert_eq!(Bucket::from_width(2200.0), Bucket::Uw);
    }

    #[test]
    fn sidebar_variant_follows_the_bucket_unless_collapsed() {
        let lib = Route::Library;
        assert_eq!(
            layout(1280.0, 800.0, lib, false).sidebar,
            SidebarVariant::Rail
        );
        assert_eq!(
            layout(1280.0, 900.0, lib, false).sidebar,
            SidebarVariant::Mid
        );
        assert_eq!(
            layout(1440.0, 900.0, lib, false).sidebar,
            SidebarVariant::Full
        );
        assert_eq!(
            layout(1000.0, 900.0, lib, false).sidebar,
            SidebarVariant::Rail
        );
        assert_eq!(
            layout(2560.0, 1440.0, lib, true).sidebar,
            SidebarVariant::Rail
        );
    }

    #[test]
    fn console_is_a_status_bar_on_small_or_short_windows() {
        let lib = Route::Library;
        assert_eq!(
            layout(1280.0, 800.0, lib, false).console,
            ConsoleMode::StatusBar
        );
        assert_eq!(
            layout(1600.0, 700.0, lib, false).console,
            ConsoleMode::StatusBar
        );
        assert_eq!(
            layout(1440.0, 900.0, lib, false).console,
            ConsoleMode::Drawer
        );
    }

    /// Classic: smoke.spec.ts › "console chrome smoke › renders the compact status bar at deck
    /// width (1024×800)".
    #[test]
    fn deck_width_draws_the_compact_status_bar_with_a_rail_and_no_inspector() {
        for route in Route::ALL {
            let deck = layout(1024.0, 800.0, route, false);
            assert_eq!(deck.key.bucket, Bucket::Deck, "{route:?}");
            assert_eq!(deck.console, ConsoleMode::StatusBar, "{route:?}");
            assert_eq!(deck.sidebar, SidebarVariant::Rail, "{route:?}");
            assert!(!deck.inspector && !deck.context_rail, "{route:?}");
            let regions = deck.regions((1024.0, 800.0), PREFS, 1.0);
            assert_eq!(regions.console.h, STATUS_BAR_HEIGHT, "{route:?}");
            assert!(regions.inspector.is_none(), "{route:?}");
        }
    }

    #[test]
    fn inspector_and_context_rail_need_the_route_and_the_width() {
        assert!(layout(1280.0, 800.0, Route::Library, false).inspector);
        assert!(!layout(1000.0, 800.0, Route::Library, false).inspector);
        assert!(!layout(1440.0, 900.0, Route::Settings, false).inspector);
        assert!(!layout(2560.0, 1440.0, Route::Library, false).context_rail);
        assert!(layout(3440.0, 1440.0, Route::Library, false).context_rail);
        assert!(!layout(3440.0, 1440.0, Route::Install, false).context_rail);
    }

    #[test]
    fn regions_tile_the_window() {
        for (w, h) in [
            (1280.0, 800.0),
            (1440.0, 900.0),
            (2560.0, 1440.0),
            (3440.0, 1440.0),
        ] {
            let regions = layout(w, h, Route::Library, false).regions((w, h), PREFS, 1.0);
            let area: f32 = regions.named().iter().map(|(_, r)| r.w * r.h).sum();
            assert!((area - w * h).abs() < 1.0, "{w}x{h}: {area}");
        }
    }

    #[test]
    fn persisted_sizes_shrink_to_keep_the_content_usable() {
        let wide = LayoutPrefs {
            inspector_width: 640,
            console_drawer_height: 800,
            ..PREFS
        };
        let narrow =
            layout(1100.0, 900.0, Route::Library, false).regions((1100.0, 900.0), wide, 1.0);
        let inspector = narrow.inspector.expect("inspector");
        assert_eq!(narrow.body.w, MIN_CONTENT_WIDTH);
        assert_eq!(inspector.w, 1100.0 - 68.0 - MIN_CONTENT_WIDTH);
        let desk = layout(1440.0, 900.0, Route::Library, false).regions((1440.0, 900.0), wide, 1.0);
        assert_eq!(desk.console.h, (900.0 - HEADER_HEIGHT) * DRAWER_MAX_SHARE);
    }

    #[test]
    fn limits_clamp_out_of_range_preferences() {
        let limits = LayoutLimits {
            inspector_width: (240, 640),
            console_drawer_height: (120, 800),
        };
        let clamped = limits.clamp(LayoutPrefs {
            sidebar_collapsed: true,
            inspector_width: 10,
            console_drawer_height: 5000,
        });
        assert_eq!(clamped.inspector_width, 240);
        assert_eq!(clamped.console_drawer_height, 800);
        assert!(clamped.sidebar_collapsed);
    }
}

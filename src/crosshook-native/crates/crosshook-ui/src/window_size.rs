//! The main window's size across launches (`[ui].window_width`/`window_height`): it opens at
//! the size saved last time, and every windowed resize is queued on the settings writer, which
//! writes it once the resize ends and flushes it on quit.

use gpui::{px, size, Context, Pixels, Size, Window, WindowBounds};

use crate::bridge::{PrefsWriter, WindowSize};

/// The size the main window opens at: the saved size, no larger than the display and no
/// smaller than `min`, or `default` when nothing was saved.
pub(crate) fn opening_size(
    saved: Option<WindowSize>,
    display: Option<Size<Pixels>>,
    default: Size<f32>,
    min: Size<f32>,
) -> Size<Pixels> {
    let Some(saved) = saved else {
        return size(px(default.width), px(default.height));
    };
    let fit = |wanted: u32, screen: Option<Pixels>, floor: f32| {
        let wanted = wanted as f32;
        let wanted = screen.map_or(wanted, |screen| wanted.min(f32::from(screen)));
        px(wanted.max(floor))
    };
    size(
        fit(saved.width, display.map(|d| d.width), min.width),
        fit(saved.height, display.map(|d| d.height), min.height),
    )
}

/// The size to remember for `bounds`: only a plain windowed size, so maximising or going
/// fullscreen never replaces the size the window returns to.
pub(crate) fn windowed_size(bounds: WindowBounds) -> Option<WindowSize> {
    let WindowBounds::Windowed(bounds) = bounds else {
        return None;
    };
    let dim = |px: Pixels| f32::from(px).round().max(0.0) as u32;
    Some(WindowSize {
        width: dim(bounds.size.width),
        height: dim(bounds.size.height),
    })
}

/// Saves the window's size through `writer` whenever a resize leaves it at a new windowed
/// size; `opened` is the size it opened at, so opening alone writes nothing.
pub(crate) fn remember<V: 'static>(
    writer: PrefsWriter,
    opened: Size<Pixels>,
    window: &mut Window,
    cx: &mut Context<V>,
) {
    let mut last = windowed_size(WindowBounds::Windowed(gpui::Bounds {
        origin: gpui::Point::default(),
        size: opened,
    }));
    cx.observe_window_bounds(window, move |_, window, _| {
        if let Some(size) = windowed_size(window.window_bounds()) {
            if last != Some(size) {
                last = Some(size);
                writer.save_window_size(size);
            }
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use gpui::{point, Bounds};

    use super::*;

    const DEFAULT: Size<f32> = Size {
        width: 1280.0,
        height: 800.0,
    };
    const MIN: Size<f32> = Size {
        width: 960.0,
        height: 600.0,
    };

    fn saved(width: u32, height: u32) -> Option<WindowSize> {
        Some(WindowSize { width, height })
    }

    #[test]
    fn nothing_saved_opens_at_the_default() {
        let display = Some(size(px(1920.0), px(1080.0)));
        assert_eq!(
            opening_size(None, display, DEFAULT, MIN),
            size(px(1280.0), px(800.0))
        );
    }

    #[test]
    fn a_saved_size_is_restored() {
        let display = Some(size(px(2560.0), px(1440.0)));
        assert_eq!(
            opening_size(saved(1600, 900), display, DEFAULT, MIN),
            size(px(1600.0), px(900.0))
        );
        // Without a known display the saved size is taken as is.
        assert_eq!(
            opening_size(saved(1600, 900), None, DEFAULT, MIN),
            size(px(1600.0), px(900.0))
        );
    }

    #[test]
    fn a_saved_size_fits_a_smaller_display_but_never_below_the_minimum() {
        // Saved on a bigger monitor, opened on a Steam Deck.
        let deck = Some(size(px(1280.0), px(800.0)));
        assert_eq!(
            opening_size(saved(2400, 1300), deck, DEFAULT, MIN),
            size(px(1280.0), px(800.0))
        );
        // The settings minimum (800x600) is below the window's own minimum.
        assert_eq!(
            opening_size(saved(800, 600), deck, DEFAULT, MIN),
            size(px(960.0), px(600.0))
        );
    }

    #[test]
    fn only_a_windowed_size_is_remembered() {
        let bounds = Bounds {
            origin: point(px(10.0), px(20.0)),
            size: size(px(1500.4), px(899.6)),
        };
        assert_eq!(
            windowed_size(WindowBounds::Windowed(bounds)),
            saved(1500, 900)
        );
        assert_eq!(windowed_size(WindowBounds::Maximized(bounds)), None);
        assert_eq!(windowed_size(WindowBounds::Fullscreen(bounds)), None);
    }
}

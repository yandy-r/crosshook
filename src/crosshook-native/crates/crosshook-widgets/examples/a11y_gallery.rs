//! The accessibility gallery on a real display, for a screen-reader walk-through
//! (`docs/internal/native-parity/a11y-orca.md`).
//!
//! ```sh
//! cargo run --manifest-path src/crosshook-native/Cargo.toml -p crosshook-widgets \
//!     --features gallery --example a11y_gallery
//! ```

use crosshook_widgets::a11y::gallery::A11yGallery;
use gpui::{px, size, App, AppContext as _, Bounds, WindowBounds, WindowOptions};

fn main() {
    gpui_platform::application().run(|cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1200.), px(720.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                app_id: Some("crosshook-a11y-gallery".into()),
                titlebar: Some(gpui::TitlebarOptions {
                    title: Some("CrossHook accessibility gallery".into()),
                    ..Default::default()
                }),
                ..WindowOptions::default()
            },
            |window, cx| cx.new(|cx| A11yGallery::new(window, cx)),
        )
        .expect("open the gallery window");
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        cx.activate(true);
    });
}

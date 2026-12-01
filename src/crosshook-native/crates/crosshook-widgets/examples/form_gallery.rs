//! The form gallery: every form primitive bound to one `Form`, for walking the primitives on a
//! real display with the keyboard (or a controller mapped to the arrows).
//!
//! ```sh
//! cargo run --manifest-path src/crosshook-native/Cargo.toml -p crosshook-widgets \
//!     --features gallery --example form_gallery [-- --controller]
//! ```
//!
//! `--controller` turns on controller mode: select lists open full height and number fields
//! step with Left and Right.

use crosshook_widgets::focus;
use crosshook_widgets::form::{self, gallery::FormGallery};
use crosshook_widgets::icons::IconAssets;
use crosshook_widgets::theme::{Theme, ThemeOptions};
use gpui::{px, size, App, AppContext as _, Bounds, WindowBounds, WindowOptions};

fn main() {
    let controller_mode = std::env::args().any(|arg| arg == "--controller");
    gpui_platform::application()
        .with_assets(IconAssets::icons_only())
        .run(move |cx: &mut App| {
            gpui_component::init(cx);
            // As `crosshook-ui` does: GPUI Kit's text fields follow its dark theme.
            gpui_component::Theme::change(gpui_component::ThemeMode::Dark, None, cx);
            Theme::set_global(
                Theme::new(ThemeOptions {
                    controller_mode,
                    ..ThemeOptions::default()
                }),
                cx,
            );
            focus::bind_keys(cx);
            form::bind_keys(cx);
            let bounds = Bounds::centered(None, size(px(900.), px(860.)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    app_id: Some("crosshook-form-gallery".into()),
                    ..WindowOptions::default()
                },
                |window, cx| cx.new(|cx| FormGallery::new(window, cx)),
            )
            .expect("open the form gallery window");
            cx.on_window_closed(|cx, _| cx.quit()).detach();
            cx.activate(true);
        });
}

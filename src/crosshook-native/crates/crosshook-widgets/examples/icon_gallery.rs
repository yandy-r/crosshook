//! Every embedded icon on a real display, at 24 px in the text colour and at 48 px in the accent
//! colour, for checking the M1-47 icon set by eye.
//!
//! ```sh
//! cargo run --manifest-path src/crosshook-native/Cargo.toml -p crosshook-widgets --example icon_gallery
//! ```

use crosshook_widgets::icons::{Icon, IconAssets};
use gpui::{
    div, px, rgb, size, App, AppContext as _, Bounds, Context, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, StatefulInteractiveElement as _, Styled as _, Window,
    WindowBounds, WindowOptions,
};

struct Gallery;

fn cell(icon: Icon) -> impl IntoElement {
    div()
        .w(px(132.))
        .h(px(112.))
        .p(px(6.))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(4.))
        .bg(rgb(0x1f2937))
        .rounded(px(4.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(icon.element().size(px(24.)).text_color(rgb(0xe5e7eb)))
                .child(icon.element().size(px(48.)).text_color(rgb(0x7aa2f7))),
        )
        .child(div().text_size(px(11.)).child(format!("{icon:?}")))
}

impl Render for Gallery {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("icon-gallery")
            .size_full()
            .overflow_y_scroll()
            .p(px(12.))
            .flex()
            .flex_wrap()
            .content_start()
            .gap(px(6.))
            .bg(rgb(0x111827))
            .text_color(rgb(0xe5e7eb))
            .children(Icon::ALL.iter().map(|&icon| cell(icon)))
    }
}

fn main() {
    gpui_platform::application()
        .with_assets(IconAssets::icons_only())
        .run(|cx: &mut App| {
            let bounds = Bounds::centered(None, size(px(1440.), px(900.)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    ..Default::default()
                },
                |_, cx| cx.new(|_| Gallery),
            )
            .expect("open the icon gallery window");
            cx.on_window_closed(|cx, _| cx.quit()).detach();
            cx.activate(true);
        });
}
